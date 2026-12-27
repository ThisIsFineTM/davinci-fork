//! Scopes and symbol tables.
//!
//! To port from: `c/scope.c`, `c/symbol.c`, `c/reserved.c`.
//!
//! The slice has one global scope. Names map to values; assigning replaces the value, as
//! `put_sym` does. C's reserved names (`verbose`, `SCALE`, `debug`, `DEPTH`) change interpreter
//! state when assigned, so they are refused until that is ported.

use std::collections::BTreeMap;

use davinci_core::Var;

/// Names whose assignment changes interpreter state in C (`c/pp.c`, `pp_set_var`).
pub const RESERVED: [&str; 4] = ["verbose", "SCALE", "debug", "DEPTH"];

/// The global symbol table.
#[derive(Debug, Default)]
pub struct Scope {
    vars: BTreeMap<String, Var>,
}

impl Scope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, name: &str) -> Option<&Var> {
        self.vars.get(name)
    }

    /// Binds `name` to `value`, replacing any earlier value.
    pub fn put(&mut self, name: &str, value: Var) {
        self.vars.insert(name.to_owned(), value);
    }
}
