//! Cycle collector for the reference-counted heap of both runtimes.
//!
//! Values are freed as soon as nothing uses them (reference counting). That
//! misses objects that only point to each other: `a.Next = b` and
//! `b.Next = a` keep both alive forever. This collector finds them the way
//! CPython does:
//!
//! 1. For every tracked container, start from its reference count and
//!    subtract the references that come from other tracked containers. What
//!    is left are references from outside: variables, registers, globals.
//! 2. Containers with outside references are alive, and so is everything
//!    reachable from them.
//! 3. The rest is garbage that only keeps itself alive: its contents are
//!    cleared, which breaks the cycles, and reference counting frees it.
//!
//! A container that is in use while the collector runs (borrowed) counts as
//! alive, so collecting at any point is safe.

use std::rc::{Rc, Weak};

/// A heap value that holds other values: an array, a dictionary, an object,
/// or the variables a lambda captured.
pub trait Node {
    /// Adds the address of every container this one refers to. Returns false
    /// when the contents cannot be read right now (in use).
    fn edges(&self, out: &mut Vec<usize>) -> bool;
    /// Drops the contents (only called on garbage).
    fn clear(&self);
}

/// Address of a container, as `edges` reports it.
pub fn address<T: ?Sized>(rc: &Rc<T>) -> usize {
    Rc::as_ptr(rc) as *const () as usize
}

pub struct Collector {
    nodes: Vec<Weak<dyn Node>>,
    since: usize,
    threshold: usize,
}

const MIN_THRESHOLD: usize = 10_000;

impl Default for Collector {
    fn default() -> Self {
        Collector { nodes: Vec::new(), since: 0, threshold: MIN_THRESHOLD }
    }
}

impl Collector {
    pub fn track(&mut self, node: Weak<dyn Node>) {
        self.nodes.push(node);
        self.since += 1;
    }

    /// Enough containers were made since the last run to collect again.
    pub fn due(&self) -> bool {
        self.since >= self.threshold
    }

    /// Frees containers that only keep each other alive; returns how many.
    pub fn collect(&mut self) -> usize {
        self.since = 0;
        let live: Vec<Rc<dyn Node>> = self.nodes.iter().filter_map(Weak::upgrade).collect();
        self.nodes = live.iter().map(Rc::downgrade).collect();
        let index: std::collections::HashMap<usize, usize> = live.iter().enumerate().map(|(i, n)| (address(n), i)).collect();

        // 1. References from outside the tracked containers.
        let mut outside: Vec<isize> = live.iter().map(|n| Rc::strong_count(n) as isize - 1).collect();
        let mut children: Vec<Vec<usize>> = Vec::with_capacity(live.len());
        let mut busy = vec![false; live.len()];
        for (i, node) in live.iter().enumerate() {
            let mut edges = Vec::new();
            busy[i] = !node.edges(&mut edges);
            let targets: Vec<usize> = edges.iter().filter_map(|a| index.get(a).copied()).collect();
            for &t in &targets {
                outside[t] -= 1;
            }
            children.push(targets);
        }

        // 2. Everything reachable from a container used from outside.
        let mut alive = vec![false; live.len()];
        let mut stack: Vec<usize> = (0..live.len()).filter(|&i| outside[i] > 0 || busy[i]).collect();
        while let Some(i) = stack.pop() {
            if alive[i] {
                continue;
            }
            alive[i] = true;
            stack.extend(children[i].iter().copied().filter(|&c| !alive[c]));
        }

        // 3. Break the cycles of the rest.
        let mut freed = 0;
        for (i, node) in live.iter().enumerate() {
            if !alive[i] {
                node.clear();
                freed += 1;
            }
        }
        drop(live);
        self.nodes.retain(|w| w.strong_count() > 0);
        self.threshold = (self.nodes.len() * 2).max(MIN_THRESHOLD);
        freed
    }

    /// Tracked containers still alive.
    pub fn len(&self) -> usize {
        self.nodes.iter().filter(|w| w.strong_count() > 0).count()
    }
}
