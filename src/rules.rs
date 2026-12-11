//! Rule database: explicit rules keyed by target name.

use std::collections::{HashMap, HashSet};

use crate::state::Loc;

#[derive(Clone, Debug)]
pub struct RecipeLine {
    pub loc: Loc,
    /// Raw text (prefix character removed, backslash-newlines kept), not yet expanded.
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Target {
    pub prereqs: Vec<String>,
    pub order_only: Vec<String>,
    pub recipe: Vec<RecipeLine>,
    /// A recipe was given, possibly empty (`x: ;`).
    pub has_recipe: bool,
    /// Id of the rule line that provided the current recipe.
    pub recipe_rule: usize,
    pub recipe_loc: Option<Loc>,
}

#[derive(Default)]
pub struct Rules {
    pub targets: HashMap<String, Target>,
    pub phony: HashSet<String>,
    /// Targets named by `.SILENT` / `.IGNORE`.
    pub silent: HashSet<String>,
    pub ignore: HashSet<String>,
    pub silent_all: bool,
    pub ignore_all: bool,
    pub next_rule_id: usize,
}

impl Rules {
    pub fn get(&self, name: &str) -> Option<&Target> {
        self.targets.get(name)
    }

    pub fn entry(&mut self, name: &str) -> &mut Target {
        self.targets.entry(name.to_string()).or_default()
    }
}
