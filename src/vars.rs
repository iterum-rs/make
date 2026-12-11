//! Variable store: flavors, origins, precedence between sources.

use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    Default,
    Environment,
    EnvironmentOverride,
    File,
    CommandLine,
    Override,
    Automatic,
}

impl Origin {
    /// The word `$(origin)` returns.
    pub fn name(self) -> &'static str {
        match self {
            Origin::Default => "default",
            Origin::Environment => "environment",
            Origin::EnvironmentOverride => "environment override",
            Origin::File => "file",
            Origin::CommandLine => "command line",
            Origin::Override => "override",
            Origin::Automatic => "automatic",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavor {
    Recursive,
    Simple,
}

impl Flavor {
    pub fn name(self) -> &'static str {
        match self {
            Flavor::Recursive => "recursive",
            Flavor::Simple => "simple",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Var {
    pub value: String,
    pub flavor: Flavor,
    pub origin: Origin,
    /// `Some(true)` exported, `Some(false)` explicitly unexported, `None` unspecified.
    pub export: Option<bool>,
    /// Where the variable was defined (reported while its value is expanded).
    pub loc: Option<crate::state::Loc>,
    /// `private`: not inherited by prerequisites (target-specific) or visible in recipes (global).
    pub private: bool,
}

#[derive(Default)]
pub struct VarStore {
    map: HashMap<String, Var>,
    /// Bare `export` seen: everything not explicitly unexported is exported.
    pub export_all: bool,
    /// `-e`: environment variables win over makefile assignments.
    pub env_override: bool,
    /// Count of stored definitions (tells whether an assignment took effect).
    pub stores: u64,
}

impl VarStore {
    pub fn get(&self, name: &str) -> Option<&Var> {
        self.map.get(name)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Var> {
        self.map.get_mut(name)
    }

    pub fn remove(&mut self, name: &str) -> Option<Var> {
        self.map.remove(name)
    }

    /// Store a variable as is (no precedence check): used to restore a saved definition.
    pub fn put(&mut self, name: &str, v: Var) {
        self.map.insert(name.to_string(), v);
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Var)> {
        self.map.iter()
    }

    /// Whether an assignment coming from `origin` may replace the current definition of `name`.
    pub fn may_set(&self, name: &str, origin: Origin) -> bool {
        match self.map.get(name) {
            None => true,
            Some(old) => match origin {
                Origin::Override | Origin::CommandLine | Origin::Automatic => true,
                Origin::File => {
                    !matches!(old.origin, Origin::CommandLine | Origin::Override | Origin::EnvironmentOverride)
                        && !(self.env_override && old.origin == Origin::Environment)
                }
                // Defaults and environment are loaded before anything else.
                _ => true,
            },
        }
    }

    /// Store a variable, honouring precedence. Returns whether it was stored.
    pub fn set(&mut self, name: &str, value: String, flavor: Flavor, origin: Origin) -> bool {
        if !self.may_set(name, origin) {
            self.note_blocked(name, origin);
            return false;
        }
        let export = self.map.get(name).and_then(|v| v.export);
        self.stores += 1;
        self.map.insert(name.to_string(), Var { value, flavor, origin, export, loc: None, private: false });
        true
    }

    /// A makefile assignment lost against `-e`: the variable now reports `environment override`.
    pub fn note_blocked(&mut self, name: &str, origin: Origin) {
        if origin == Origin::File && self.env_override {
            if let Some(v) = self.map.get_mut(name) {
                if v.origin == Origin::Environment {
                    v.origin = Origin::EnvironmentOverride;
                }
            }
        }
    }

    pub fn is_exported(&self, name: &str) -> bool {
        match self.map.get(name) {
            Some(v) => v.export.unwrap_or(self.export_all),
            None => false,
        }
    }

    pub fn set_export(&mut self, name: &str, on: bool) {
        if let Some(v) = self.map.get_mut(name) {
            v.export = Some(on);
        } else {
            self.map.insert(
                name.to_string(),
                Var {
                    value: String::new(),
                    flavor: Flavor::Recursive,
                    origin: Origin::File,
                    export: Some(on),
                    loc: None,
                    private: false,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence() {
        let mut s = VarStore::default();
        assert!(s.set("X", "env".into(), Flavor::Recursive, Origin::Environment));
        assert!(s.set("X", "file".into(), Flavor::Recursive, Origin::File));
        assert!(s.set("X", "cli".into(), Flavor::Recursive, Origin::CommandLine));
        assert!(!s.set("X", "file2".into(), Flavor::Recursive, Origin::File));
        assert!(s.set("X", "ov".into(), Flavor::Recursive, Origin::Override));
        assert_eq!(s.get("X").unwrap().value, "ov");
    }
}
