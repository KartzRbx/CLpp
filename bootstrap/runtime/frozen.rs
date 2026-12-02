//! `freeze(t)`, `unfreeze(t)` and `isfreeze(t)` for arrays, dictionaries and
//! objects, shared by both runtimes.
//!
//! Frozen values are remembered by address. Each entry keeps a weak
//! reference, which keeps the allocation itself reserved: while a value is in
//! the set, no other value can be created at its address, so an address in
//! the set always means that same value. Entries of values that were freed
//! are dropped from time to time.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

struct Entry {
    alive: Box<dyn Fn() -> bool>,
}

thread_local! {
    static FROZEN: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
    /// Fast path: no write needs to look anything up until something is frozen.
    static ANY: Cell<bool> = const { Cell::new(false) };
}

fn address<T: ?Sized>(rc: &Rc<T>) -> usize {
    Rc::as_ptr(rc) as *const () as usize
}

pub fn freeze<T: 'static>(rc: &Rc<T>) {
    let weak: Weak<T> = Rc::downgrade(rc);
    FROZEN.with(|f| {
        let mut f = f.borrow_mut();
        if f.len() >= 64 && f.len().is_power_of_two() {
            f.retain(|_, e| (e.alive)());
        }
        f.insert(address(rc), Entry { alive: Box::new(move || weak.strong_count() > 0) });
    });
    ANY.with(|a| a.set(true));
}

pub fn unfreeze<T>(rc: &Rc<T>) {
    if ANY.with(|a| a.get()) {
        FROZEN.with(|f| f.borrow_mut().remove(&address(rc)));
    }
}

pub fn is_frozen<T>(rc: &Rc<T>) -> bool {
    ANY.with(|a| a.get()) && FROZEN.with(|f| f.borrow().contains_key(&address(rc)))
}

/// The error for a write to a frozen value.
pub fn error(what: &str) -> String {
    format!("cannot change a frozen {} (it was frozen with freeze(); call unfreeze() first)", what)
}
