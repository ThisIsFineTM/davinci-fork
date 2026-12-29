//! Scopes and symbol tables.
//!
//! To port from: `c/scope.c`, `c/symbol.c`, `c/reserved.c`.
//!
//! A scope is the names of one call, or of the top level. C reads a name only in the scope that is
//! running (`get_sym` looks at `scope_tos`), so a call does not see its caller's names. A parameter
//! that no keyword set is unset, as C's `NULL` entry is, so it is not stored here.
//!
//! C's reserved names (`verbose`, `SCALE`, `debug`, `DEPTH`) change interpreter state when assigned,
//! so they are refused until that is ported.

use std::collections::{BTreeMap, BTreeSet};

use crate::eval::Value;

/// Names whose assignment changes interpreter state in C (`c/pp.c`, `pp_set_var`).
pub const RESERVED: [&str; 4] = ["verbose", "SCALE", "debug", "DEPTH"];

/// The names of one scope.
#[derive(Debug, Default)]
pub struct Scope {
    vars: BTreeMap<String, Value>,
    /// Names bound by a keyword argument. C binds the caller's own value to such a name, so a write
    /// through it reaches the caller. The port binds a copy until that is ported.
    keyword_args: BTreeSet<String>,
}

impl Scope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.vars.get(name)
    }

    /// The value bound to `name`, to change in place. A write through it copies nothing.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        self.vars.get_mut(name)
    }

    /// Binds `name` to `value`, replacing any earlier value.
    pub fn put(&mut self, name: &str, value: Value) {
        self.vars.insert(name.to_owned(), value);
    }

    /// Binds the parameter `name` to a keyword argument's value (C `dd_put` of the caller's value).
    pub fn put_keyword(&mut self, name: &str, value: Value) {
        self.put(name, value);
        self.keyword_args.insert(name.to_owned());
    }

    /// Whether `name` was bound by a keyword argument, so a write through it would reach the caller in C.
    pub fn is_keyword_arg(&self, name: &str) -> bool {
        self.keyword_args.contains(name)
    }

    /// Unbinds `name`: a keyword whose value failed leaves its parameter unset (C `dd_put` of `NULL`).
    pub fn remove(&mut self, name: &str) {
        self.vars.remove(name);
    }
}
