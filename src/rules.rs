//! Rule database: explicit rules keyed by target name.

use std::collections::{HashMap, HashSet};

use crate::reader::AssignOp;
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
    /// For each order-only prerequisite, how many normal ones precede it in the declared list.
    pub oo_at: Vec<usize>,
    pub recipe: Vec<RecipeLine>,
    /// A recipe was given, possibly empty (`x: ;`).
    pub has_recipe: bool,
    /// Id of the rule line that provided the current recipe.
    pub recipe_rule: usize,
    pub recipe_loc: Option<Loc>,
    /// Stem of a static pattern rule.
    pub stem: Option<String>,
    /// Double-colon rules, each independent.
    pub dc: Vec<DcRule>,
    /// A single-colon rule line named this target.
    pub single: bool,
    /// Target-specific variables, in definition order.
    pub vars: Vec<TVar>,
    /// Index into `Rules::groups` when the recipe is shared with other targets (`&:`).
    pub group: Option<usize>,
    /// A prerequisite list of this target holds `.WAIT`: it is never shuffled.
    pub wait: bool,
    /// The prerequisite lists of the single-colon rule lines naming this target, in makefile order.
    pub lines: Vec<DepLine>,
}

/// One rule line's prerequisites, kept apart for the second expansion (each line sees the earlier ones).
#[derive(Clone, Debug, Default)]
pub struct DepLine {
    /// Id of the rule line (matches `Target::recipe_rule` for the line that has the recipe).
    pub id: usize,
    pub normal: Vec<String>,
    pub order: Vec<String>,
    /// The line was read after `.SECONDEXPANSION`: its words are expanded again when used.
    pub deferred: bool,
    /// Stem of a static pattern rule line.
    pub stem: Option<String>,
}

/// A target-specific or pattern-specific variable assignment (name and value unexpanded).
#[derive(Clone, Debug)]
pub struct TVar {
    pub name: String,
    pub op: AssignOp,
    pub rhs: String,
    pub overriding: bool,
    /// `private`: only the target the assignment names sees it, not its prerequisites.
    pub private: bool,
    /// `export`/`unexport` keyword on the assignment.
    pub export: Option<bool>,
    /// Where the assignment was read (reported when its value is expanded).
    pub loc: Option<crate::state::Loc>,
}

#[derive(Clone, Debug, Default)]
pub struct DcRule {
    /// Read after `.SECONDEXPANSION`: the prerequisites are expanded again when used.
    pub deferred: bool,
    pub prereqs: Vec<String>,
    pub order_only: Vec<String>,
    pub recipe: Vec<RecipeLine>,
    /// `&::` rule: its id and all its targets (the recipe runs once for the whole group).
    pub group: Option<(usize, Vec<String>)>,
}

/// An implicit (pattern) rule.
#[derive(Clone, Debug, Default)]
pub struct PatRule {
    pub targets: Vec<String>,
    pub prereqs: Vec<String>,
    pub order_only: Vec<String>,
    pub recipe: Vec<RecipeLine>,
    /// Derived from a suffix pair (`%.o: %.c`): dropped when `.SUFFIXES` no longer lists both.
    pub suffix: Option<(String, String)>,
    /// Made from a single-suffix rule (`.c`), which has no pair of suffixes.
    pub from_suffix: bool,
    /// Built into the program (dropped when `-r` is turned on from a makefile).
    pub builtin: bool,
    /// Defined with `::`: prerequisites must exist or be mentioned, never chained through other rules.
    pub terminal: bool,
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
    pub patterns: Vec<PatRule>,
    pub suffixes: Vec<String>,
    pub precious: HashSet<String>,
    pub precious_all: bool,
    pub intermediate: HashSet<String>,
    /// `.INTERMEDIATE` and `.SECONDARY` names in the order they were given.
    pub intermediate_order: Vec<String>,
    pub secondary_order: Vec<String>,
    pub secondary: HashSet<String>,
    pub secondary_all: bool,
    /// Files and target patterns named by `.NOTINTERMEDIATE` (all files when `notintermediate_all`).
    pub notintermediate: HashSet<String>,
    pub notintermediate_all: bool,
    /// Files named as prerequisites of special targets (`.PRECIOUS`, `.SILENT`, ...).
    pub special_mentions: HashSet<String>,
    pub delete_on_error: bool,
    /// `.ONESHELL` was seen: a recipe runs as one script.
    pub oneshell: bool,
    /// `.NOTPARALLEL` without prerequisites.
    pub notparallel_all: bool,
    /// Targets named by `.NOTPARALLEL`: their prerequisites are not shuffled.
    pub notparallel: HashSet<String>,
    /// Members of each `&:` group.
    pub groups: Vec<Vec<String>>,
    /// `&:` rules waiting for a recipe: where they were written and their rule id.
    pub group_pending: Vec<(Loc, usize)>,
    /// Ids of rules that got a recipe (possibly empty).
    pub recipe_seen: HashSet<usize>,
    /// `.SECONDEXPANSION` was seen: later prerequisite lists are expanded again when used.
    pub second_expansion: bool,
    /// `vpath` directives in order: raw pattern and its directories.
    pub vpaths: Vec<(String, Vec<String>)>,
    pub pattern_vars: Vec<(String, TVar)>,
}

impl Target {
    /// Add the prerequisites of one rule line, in declared order.
    pub fn add_deps(&mut self, line: DepLine) {
        let (normal, order) = (line.normal.clone(), line.order.clone());
        self.lines.push(line);
        self.prereqs.extend(normal);
        let at = self.prereqs.len();
        self.oo_at.extend(std::iter::repeat_n(at, order.len()));
        self.order_only.extend(order);
    }

    /// The rule line that supplies the recipe moves its last `n` normal and `m` order-only
    /// prerequisites in front of the ones from other lines.
    pub fn promote_last(&mut self, n: usize, m: usize) {
        if self.oo_at.len() != self.order_only.len() || n > self.prereqs.len() || m > self.order_only.len() {
            return;
        }
        let old = self.order_only.len() - m;
        for a in &mut self.oo_at[..old] {
            *a += n;
        }
        for a in &mut self.oo_at[old..] {
            *a = n;
        }
        self.prereqs.rotate_right(n);
        self.order_only.rotate_right(m);
        self.oo_at.rotate_right(m);
    }
}

impl Rules {
    pub fn get(&self, name: &str) -> Option<&Target> {
        self.targets.get(name)
    }

    pub fn entry(&mut self, name: &str) -> &mut Target {
        self.targets.entry(name.to_string()).or_default()
    }
}
