//! Scopes and symbol tables.
//!
//! To port from: `c/scope.c`, `c/symbol.c`, `c/reserved.c`.
//!
//! A scope is the names of one call, or of the top level. C reads a name only in the scope that is
//! running (`get_sym` looks at `scope_tos`), so a call does not see its caller's names. A parameter
//! that no keyword set is unset, as C's `NULL` entry is, so it is not stored here.
//!
//! C binds a keyword argument to the caller's own value (`dispatch_ufunc`, `c/ufunc.c`), so a write
//! through the parameter reaches the caller. Such a parameter is stored as a [`Place`] in a calling
//! scope; `eval/place.rs` follows it.
//!
//! C's reserved names (`verbose`, `SCALE`, `debug`, `DEPTH`) change interpreter state when assigned,
//! so they are refused until that is ported.

use std::collections::BTreeMap;

use crate::eval::Value;

/// Names whose assignment changes interpreter state in C (`c/pp.c`, `pp_set_var`).
pub const RESERVED: [&str; 4] = ["verbose", "SCALE", "debug", "DEPTH"];

/// A value that a calling scope owns: the variable `root` of the scope at `depth` (0 is the top
/// level), or the element of it that `path` leads to. The variable is never itself a reference.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub depth: usize,
    pub root: String,
    pub path: Vec<String>,
}

/// What one name is bound to.
#[derive(Debug, Clone, PartialEq)]
pub enum Slot {
    /// A value this scope owns. C's `V_NAME` of a keyword argument made by an operation, a literal or
    /// a call is NULL, and stays so when the parameter is assigned; `nameless` marks that.
    Own { value: Value, nameless: bool },
    /// The caller's value.
    Ref(Place),
}

/// The names of one scope.
#[derive(Debug, Default)]
pub struct Scope {
    vars: BTreeMap<String, Slot>,
}

impl Scope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn slot(&self, name: &str) -> Option<&Slot> {
        self.vars.get(name)
    }

    /// The names bound to a caller's value, and where each value is.
    pub fn refs(&self) -> impl Iterator<Item = (&str, &Place)> {
        self.vars.iter().filter_map(|(name, slot)| match slot {
            Slot::Ref(place) => Some((name.as_str(), place)),
            Slot::Own { .. } => None,
        })
    }

    /// The value this scope owns under `name`. A reference gives `None`.
    pub fn get(&self, name: &str) -> Option<&Value> {
        match self.vars.get(name)? {
            Slot::Own { value, .. } => Some(value),
            Slot::Ref(_) => None,
        }
    }

    /// The value this scope owns under `name`, to change in place. A write through it copies nothing.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        match self.vars.get_mut(name)? {
            Slot::Own { value, .. } => Some(value),
            Slot::Ref(_) => None,
        }
    }

    /// Sets the value `name` owns. A value that was nameless stays nameless.
    pub fn put(&mut self, name: &str, value: Value) {
        match self.vars.get_mut(name) {
            Some(Slot::Own { value: old, .. }) => *old = value,
            _ => self.bind(
                name,
                Slot::Own {
                    value,
                    nameless: false,
                },
            ),
        }
    }

    /// Binds `name` to `slot`, replacing any earlier binding.
    pub fn bind(&mut self, name: &str, slot: Slot) {
        self.vars.insert(name.to_owned(), slot);
    }

    /// Unbinds `name`: a keyword whose value failed leaves its parameter unset (C `dd_put` of `NULL`).
    pub fn remove(&mut self, name: &str) {
        self.vars.remove(name);
    }
}
