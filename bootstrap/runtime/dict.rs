//! Dictionary storage shared by the interpreter and the VM: the entries in
//! insertion order (what `post` and `for` show) plus a hash index, so a lookup
//! does not walk every entry. Keys that cannot be hashed (objects, enum values)
//! are still found by walking the entries.

use std::cell::RefCell;
use std::collections::HashMap;

/// What a runtime value needs to be a fast dictionary key.
pub trait Key {
    /// Equal values must give the same hash (`1` and `1.0` included);
    /// None for values only found by comparing (objects, enum values).
    fn key_hash(&self) -> Option<u64>;
}

pub struct Dict<V> {
    entries: Vec<(V, V)>,
    /// hash -> positions in `entries`; None until a lookup needs it, and again
    /// after a change that moved entries.
    index: RefCell<Option<HashMap<u64, Vec<u32>>>>,
}

/// Dictionaries smaller than this are walked: building an index costs more.
const INDEX_MIN: usize = 16;

impl<V: Key> Dict<V> {
    pub fn new(entries: Vec<(V, V)>) -> Dict<V> {
        Dict { entries, index: RefCell::new(None) }
    }

    /// Where `key` is, using `equal` (the runtime's `==`).
    pub fn position(&self, key: &V, equal: impl Fn(&V, &V) -> bool) -> Option<usize> {
        let hash = match key.key_hash() {
            Some(h) if self.entries.len() >= INDEX_MIN => h,
            _ => return self.entries.iter().position(|(k, _)| equal(k, key)),
        };
        let mut index = self.index.borrow_mut();
        let map = index.get_or_insert_with(|| {
            let mut map: HashMap<u64, Vec<u32>> = HashMap::with_capacity(self.entries.len());
            for (i, (k, _)) in self.entries.iter().enumerate() {
                if let Some(h) = k.key_hash() {
                    map.entry(h).or_default().push(i as u32);
                }
            }
            map
        });
        map.get(&hash)?.iter().map(|&i| i as usize).find(|&i| equal(&self.entries[i].0, key))
    }

    pub fn get(&self, key: &V, equal: impl Fn(&V, &V) -> bool) -> Option<&V> {
        self.position(key, equal).map(|i| &self.entries[i].1)
    }

    /// `dict[key] = value`: replaces the value, or adds the entry at the end.
    pub fn set(&mut self, key: V, value: V, equal: impl Fn(&V, &V) -> bool) {
        match self.position(&key, equal) {
            Some(i) => self.entries[i].1 = value,
            None => self.push(key, value),
        }
    }

    /// Adds an entry at the end (the caller knows the key is not there).
    pub fn push(&mut self, key: V, value: V) {
        let i = self.entries.len() as u32;
        if let (Some(map), Some(h)) = (self.index.get_mut().as_mut(), key.key_hash()) {
            map.entry(h).or_default().push(i);
        }
        self.entries.push((key, value));
    }

    /// Removes the entry at `i`, keeping the order of the others.
    pub fn remove_at(&mut self, i: usize) -> (V, V) {
        *self.index.get_mut() = None;
        self.entries.remove(i)
    }
}

impl<V> Default for Dict<V> {
    fn default() -> Dict<V> {
        Dict { entries: Vec::new(), index: RefCell::new(None) }
    }
}

impl<V> std::ops::Deref for Dict<V> {
    type Target = Vec<(V, V)>;
    fn deref(&self) -> &Vec<(V, V)> {
        &self.entries
    }
}

/// FxHash of a word, for `Key::key_hash`.
pub fn mix(seed: u64, word: u64) -> u64 {
    (seed.rotate_left(5) ^ word).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95)
}

pub fn hash_text(text: &str) -> u64 {
    let mut h = mix(0, 3);
    let mut chunks = text.as_bytes().chunks_exact(8);
    for chunk in &mut chunks {
        h = mix(h, u64::from_le_bytes(chunk.try_into().unwrap()));
    }
    for &b in chunks.remainder() {
        h = mix(h, b as u64);
    }
    mix(h, text.len() as u64)
}

/// Whole floats hash like the integer they equal (`1 == 1.0`).
pub fn hash_number(int: Option<i64>, float: Option<f64>) -> u64 {
    match (int, float) {
        (Some(i), _) => mix(mix(0, 1), i as u64),
        (None, Some(f)) if f.fract() == 0.0 && f.abs() < 9.0e18 => mix(mix(0, 1), f as i64 as u64),
        (None, Some(f)) => mix(mix(0, 2), f.to_bits()),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum K {
        I(i64),
        F(f64),
        S(String),
        O(u32),
    }

    impl Key for K {
        fn key_hash(&self) -> Option<u64> {
            match self {
                K::I(i) => Some(hash_number(Some(*i), None)),
                K::F(f) => Some(hash_number(None, Some(*f))),
                K::S(s) => Some(hash_text(s)),
                K::O(_) => None,
            }
        }
    }

    fn eq(a: &K, b: &K) -> bool {
        match (a, b) {
            (K::I(x), K::F(y)) | (K::F(y), K::I(x)) => *x as f64 == *y,
            _ => a == b,
        }
    }

    #[test]
    fn finds_keys_with_and_without_the_index() {
        let mut d: Dict<K> = Dict::new(Vec::new());
        for i in 0..100 {
            d.set(K::S(format!("k{}", i)), K::I(i), eq);
        }
        d.set(K::O(7), K::I(-1), eq);
        d.set(K::S("k5".into()), K::I(500), eq);
        assert_eq!(d.len(), 101);
        assert_eq!(d.get(&K::S("k5".into()), eq), Some(&K::I(500)));
        assert_eq!(d.get(&K::O(7), eq), Some(&K::I(-1)));
        assert_eq!(d.get(&K::S("nope".into()), eq), None);
        // Order is kept and removal reindexes.
        let at = d.position(&K::S("k3".into()), eq).unwrap();
        d.remove_at(at);
        assert_eq!(d.get(&K::S("k3".into()), eq), None);
        assert_eq!(d.get(&K::S("k99".into()), eq), Some(&K::I(99)));
        assert_eq!(d[0].0, K::S("k0".into()));
    }

    #[test]
    fn whole_floats_find_integer_keys() {
        let mut d: Dict<K> = Dict::new(Vec::new());
        for i in 0..40 {
            d.set(K::I(i), K::I(i * 2), eq);
        }
        assert_eq!(d.get(&K::F(3.0), eq), Some(&K::I(6)));
        assert_eq!(d.get(&K::F(3.5), eq), None);
    }
}
