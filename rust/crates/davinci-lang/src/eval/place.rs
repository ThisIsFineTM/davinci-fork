//! Where a name's value is, and how it is read and written: C's `eval` and `get_sym`
//! (`c/symbol.c`), `sym_put` through a parameter, and the binding of a keyword argument in
//! `dispatch_ufunc` (`c/ufunc.c`).
//!
//! C binds a keyword argument to the caller's own value: the variable it names, or the element of
//! one. A write through the parameter (`x = 1`, `x += 1`, `x[2] = 3`, `x.a = 4`) reaches the caller,
//! and two parameters bound to one variable see each other's writes. A value made by an operation,
//! a literal or a call belongs to the parameter alone, and has no name.
//!
//! When a structure or an element is replaced, a parameter bound to something inside it keeps the
//! value it had (C `free_member`, `c/scope.c`), and every parameter bound at or below it shares
//! that value. A parameter bound to the replaced element itself reads the new one.

use davinci_core::Var;

use super::{Interp, Value};
use crate::ast::Expr;
use crate::scope::{Place, Scope, Slot};

/// What a name holds: a value, or the name it is still waiting on.
enum Held<'a> {
    Var(&'a Var),
    Name(&'a str),
}

impl Interp<'_> {
    /// The scope at `depth`: a caller's, or the running one.
    fn scope_at(&self, depth: usize) -> &Scope {
        self.outer.get(depth).unwrap_or(&self.scope)
    }

    fn scope_at_mut(&mut self, depth: usize) -> &mut Scope {
        match self.outer.get_mut(depth) {
            Some(scope) => scope,
            None => &mut self.scope,
        }
    }

    /// Runs `body` with `scope` as the running scope, and the present one as its caller's.
    pub(super) fn in_scope<T>(&mut self, scope: Scope, body: impl FnOnce(&mut Self) -> T) -> T {
        let caller = std::mem::replace(&mut self.scope, scope);
        self.outer.push(caller);
        let result = body(self);
        if let Some(caller) = self.outer.pop() {
            self.scope = caller;
        }
        result
    }

    fn held(&self, name: &str) -> Option<Held<'_>> {
        let value = match self.scope.slot(name)? {
            Slot::Own { value, .. } => value,
            Slot::Ref(place) => {
                let value = self.scope_at(place.depth).get(&place.root)?;
                if !place.path.is_empty() {
                    let Value::Set(var) = value else {
                        return None;
                    };
                    return element(var, &place.path).map(Held::Var);
                }
                value
            }
        };
        match value {
            Value::Set(var) => Some(Held::Var(var)),
            Value::Name(next) => Some(Held::Name(next)),
            Value::Failed => None,
        }
    }

    /// The unset name that the parameter `name` was bound to where the call was made. C reads such
    /// a parameter once and gets that unset value, even where the name is now set.
    pub(super) fn placeholder(&self, name: &str) -> Option<String> {
        match self.held(name)? {
            Held::Name(next) => Some(next.to_owned()),
            Held::Var(_) => None,
        }
    }

    /// The value of `name`, without copying it. A parameter bound to a name that was unset where the
    /// call was made keeps that name (C does), and it is looked up here, once.
    pub(super) fn lookup(&self, name: &str) -> Option<&Var> {
        match self.held(name)? {
            Held::Var(var) => Some(var),
            Held::Name(next) => match self.held(next)? {
                Held::Var(var) => Some(var),
                Held::Name(_) => None,
            },
        }
    }

    /// The value of `name`, to change in place. A write through it reaches the caller when `name`
    /// is a parameter bound to a value of the caller's.
    pub(super) fn lookup_mut(&mut self, name: &str) -> Option<&mut Var> {
        let (depth, root, path) = match self.scope.slot(name)? {
            Slot::Own {
                value: Value::Set(_),
                ..
            } => (self.outer.len(), name.to_owned(), Vec::new()),
            Slot::Own {
                value: Value::Name(next),
                ..
            } => {
                let next = next.clone();
                match self.scope.slot(&next)? {
                    Slot::Own { .. } => (self.outer.len(), next, Vec::new()),
                    Slot::Ref(place) => (place.depth, place.root.clone(), place.path.clone()),
                }
            }
            Slot::Own {
                value: Value::Failed,
                ..
            } => return None,
            Slot::Ref(place) => (place.depth, place.root.clone(), place.path.clone()),
        };
        let Some(Value::Set(var)) = self.scope_at_mut(depth).get_mut(&root) else {
            return None;
        };
        element_mut(var, &path)
    }

    /// The value of the element at `path` below the variable `name`; the variable for an empty path.
    pub(super) fn lookup_path(&self, name: &str, path: &[&str]) -> Option<&Var> {
        element(self.lookup(name)?, path)
    }

    pub(super) fn lookup_path_mut(&mut self, name: &str, path: &[&str]) -> Option<&mut Var> {
        element_mut(self.lookup_mut(name)?, path)
    }

    /// The variable `resolve` would read, without copying it. `None` where the value is unset or NULL.
    pub(super) fn borrow<'a>(&'a self, value: &'a Value) -> Option<&'a Var> {
        match value {
            Value::Set(var) => Some(var),
            Value::Name(name) => self.lookup(name),
            Value::Failed => None,
        }
    }

    /// C's `eval` on a pushed value: a name that is set becomes its value. An unset name stays a
    /// name, and the caller decides what that means.
    pub(super) fn resolve(&self, value: Value) -> Value {
        let Value::Name(name) = value else {
            return value;
        };
        match self.held(&name) {
            Some(Held::Var(var)) => Value::Set(var.clone()),
            Some(Held::Name(next)) => match self.held(next) {
                Some(Held::Var(var)) => Value::Set(var.clone()),
                _ => Value::Name(next.to_owned()),
            },
            None => Value::Name(name),
        }
    }

    /// `name = var` (C `sym_put`): a parameter bound to the caller's value writes that value, and any
    /// other name is bound in the running scope. An element that is gone is not written.
    pub(super) fn write(&mut self, name: &str, var: Var) {
        self.detach(name, &[]);
        match self.scope.slot(name) {
            Some(Slot::Ref(place)) => {
                let place = place.clone();
                let owner = self.scope_at_mut(place.depth);
                if place.path.is_empty() {
                    owner.put(&place.root, Value::Set(var));
                } else if let Some(Value::Set(root)) = owner.get_mut(&place.root)
                    && let Some(target) = element_mut(root, &place.path)
                {
                    *target = var;
                }
            }
            _ => self.scope.put(name, Value::Set(var)),
        }
    }

    /// Called before the value at `below` in `name` is replaced. The parameters of the functions
    /// called since that are bound to something strictly inside it keep that value as their own.
    pub(super) fn detach(&mut self, name: &str, below: &[&str]) {
        let (depth, root, mut path) = match self.scope.slot(name) {
            Some(Slot::Ref(place)) => (place.depth, place.root.clone(), place.path.clone()),
            Some(Slot::Own { .. }) => (self.outer.len(), name.to_owned(), Vec::new()),
            None => return,
        };
        path.extend(below.iter().map(|&name| name.to_owned()));
        let mut inside: Vec<(Vec<String>, usize, String)> = (depth + 1..=self.outer.len())
            .flat_map(|at| {
                self.scope_at(at)
                    .refs()
                    .filter(|(_, place)| {
                        place.depth == depth
                            && place.root == root
                            && place.path.len() > path.len()
                            && place.path.starts_with(&path)
                    })
                    .map(move |(name, place)| (place.path.clone(), at, name.to_owned()))
            })
            .collect();
        // Outer elements first, so that a parameter bound further in can point into one.
        inside.sort_by_key(|(path, at, _)| (path.len(), *at));
        let mut kept: Vec<(Vec<String>, usize, String)> = Vec::new();
        for (path, at, name) in inside {
            let holder = kept
                .iter()
                .find(|(held, owner, _)| *owner <= at && path.starts_with(held));
            let slot = if let Some((held, owner, root)) = holder {
                Slot::Ref(Place {
                    depth: *owner,
                    root: root.clone(),
                    path: path.iter().skip(held.len()).cloned().collect(),
                })
            } else {
                let Some(Value::Set(var)) = self.scope_at(depth).get(&root) else {
                    continue;
                };
                let Some(var) = element(var, &path) else {
                    continue;
                };
                let value = Value::Set(var.clone());
                kept.push((path, at, name.clone()));
                Slot::Own {
                    value,
                    nameless: true,
                }
            };
            self.scope_at_mut(at).bind(&name, slot);
        }
    }

    /// The caller's value that the argument `expr` is, which a keyword parameter is bound to: a
    /// variable, or an element of one. An assignment gives the variable or element it assigned. Any
    /// other expression gives a value of its own.
    pub(super) fn place_of(&self, expr: &Expr) -> Option<Place> {
        match expr {
            Expr::Name(name) | Expr::Assign { name, .. } | Expr::Update { name, .. } => {
                match self.scope.slot(name)? {
                    Slot::Own { .. } => Some(Place {
                        depth: self.outer.len(),
                        root: name.clone(),
                        path: Vec::new(),
                    }),
                    Slot::Ref(place) => Some(place.clone()),
                }
            }
            Expr::Member { base, name }
            | Expr::AssignMember { base, name, .. }
            | Expr::UpdateMember { base, name, .. } => {
                let mut place = self.place_of(base)?;
                place.path.push(name.clone());
                let Some(Value::Set(var)) = self.scope_at(place.depth).get(&place.root) else {
                    return None;
                };
                element(var, &place.path)?;
                Some(place)
            }
            _ => None,
        }
    }

    /// The name C's `V_NAME` gives the value of the variable `base`, which error messages print: the
    /// variable's own, the caller's for a parameter bound to a variable, and none for an element or
    /// for a value made by an expression. `None` also for any other expression.
    pub(super) fn variable_name(&self, base: &Expr) -> Option<String> {
        let Expr::Name(name) = base else {
            return None;
        };
        match self.scope.slot(name) {
            Some(Slot::Ref(place)) if place.path.is_empty() => {
                match self.scope_at(place.depth).slot(&place.root) {
                    Some(slot) => own_name(&place.root, slot),
                    None => Some(place.root.clone()),
                }
            }
            Some(Slot::Ref(_)) => None,
            Some(slot) => own_name(name, slot),
            None => Some(name.clone()),
        }
    }
}

fn own_name(name: &str, slot: &Slot) -> Option<String> {
    match slot {
        Slot::Own {
            value: Value::Name(caller),
            ..
        } => Some(caller.clone()),
        Slot::Own {
            nameless: false, ..
        } => Some(name.to_owned()),
        _ => None,
    }
}

/// The value at `path` below `var`: each name is an element of the structure before it.
fn element<'a, S: AsRef<str>>(mut var: &'a Var, path: &[S]) -> Option<&'a Var> {
    for name in path {
        let Var::Struct(structure) = var else {
            return None;
        };
        var = structure.get(name.as_ref().as_bytes())?;
    }
    Some(var)
}

fn element_mut<'a, S: AsRef<str>>(mut var: &'a mut Var, path: &[S]) -> Option<&'a mut Var> {
    for name in path {
        let Var::Struct(structure) = var else {
            return None;
        };
        var = structure.get_mut(name.as_ref().as_bytes())?;
    }
    Some(var)
}
