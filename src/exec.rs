//! Phase 2: the update walk (out-of-date test) and recipe execution.

use std::collections::{HashMap, HashSet};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use crate::expand::words;
use crate::messages::{self, Fatal, R};
use crate::rules::RecipeLine;
use crate::state::{Loc, Make};
use crate::vars::{Flavor, Origin};

/// Shell built-ins and keywords that have no external program: these always go through the shell.
const SHELL_ONLY: &[&str] = &[
    ".", ":", "break", "cd", "continue", "eval", "exec", "exit", "export", "readonly", "return", "set", "shift",
    "times", "trap", "unset", "alias", "bg", "command", "fc", "fg", "getopts", "hash", "jobs", "read", "type",
    "ulimit", "umask", "unalias", "wait", "local", "declare", "source", "if", "for", "while", "until", "case",
    "{", "!",
];

/// Characters that force the use of the shell (otherwise the command is run directly).
const SHELL_META: &str = "\"'`$|&;<>(){}[]*?~#=%\\\n";

/// `$*` of an explicit rule: the target minus a recognised suffix, else empty.
fn explicit_stem(suffixes: &[String], target: &str) -> String {
    suffixes
        .iter()
        .filter(|s| target.len() > s.len() && target.ends_with(s.as_str()))
        .max_by_key(|s| s.len())
        .map(|s| target[..target.len() - s.len()].to_string())
        .unwrap_or_default()
}

/// An implicit rule chosen for a target.
struct Chosen {
    rule: usize,
    stem: String,
    prereqs: Vec<String>,
    order: Vec<String>,
}

/// How a command ended.
enum Ended {
    Code(i32),
    Signal(i32),
}

fn signal_name(sig: i32) -> String {
    match sig {
        1 => "Hangup",
        2 => "Interrupt",
        3 => "Quit",
        4 => "Illegal instruction",
        6 => "Aborted",
        7 => "Bus error",
        8 => "Floating point exception",
        9 => "Killed",
        11 => "Segmentation fault",
        13 => "Broken pipe",
        14 => "Alarm clock",
        15 => "Terminated",
        n => return format!("Signal {n}"),
    }
    .to_string()
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Outcome {
    /// Commands ran (or would run), or the target counts as freshly made.
    pub remade: bool,
    pub failed: bool,
    /// The failure is this target's own (its recipe failed, or no rule): no "not remade" report.
    pub own_failure: bool,
    /// A circular dependency was dropped: the caller ignores this prerequisite.
    pub dropped: bool,
}

#[derive(Default)]
pub struct Walk {
    done: HashMap<String, Outcome>,
    stack: Vec<String>,
    /// Names appearing in the makefile as targets or prerequisites.
    mentioned: HashSet<String>,
    /// Targets whose recipe came from an implicit rule.
    implicit: HashSet<String>,
    /// Intermediate files that were made, in order.
    intermediates: Vec<String>,
}

fn mtime(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn dedup(v: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    v.iter().filter(|x| seen.insert(x.as_str().to_string())).cloned().collect()
}

impl Make {
    /// Environment for child processes: exported variables, expanded.
    pub fn build_env(&mut self) -> R<Vec<(String, String)>> {
        let all = self.vars.export_all;
        let names: Vec<String> = self
            .vars
            .iter()
            .filter(|(n, v)| {
                let on = v.export.unwrap_or(all);
                let valid = n.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                    && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                on && (valid || v.export == Some(true)) && !matches!(n.as_str(), "MAKEFLAGS" | "MFLAGS" | "MAKELEVEL")
            })
            .map(|(n, _)| n.clone())
            .collect();
        let mut env = Vec::new();
        for n in names {
            let v = self.lookup(&n)?;
            env.push((n, v));
        }
        let flags = self.vars.get("MAKEFLAGS").map(|v| v.value.clone()).unwrap_or_default();
        env.push(("MAKEFLAGS".into(), flags));
        let mflags = self.vars.get("MFLAGS").map(|v| v.value.clone()).unwrap_or_default();
        env.push(("MFLAGS".into(), mflags));
        env.push(("MAKELEVEL".into(), (self.level + 1).to_string()));
        Ok(env)
    }

    fn shell_and_flags(&mut self) -> R<(String, String)> {
        let shell = self.lookup("SHELL")?;
        let flags = self.lookup(".SHELLFLAGS")?;
        Ok((if shell.is_empty() { "/bin/sh".into() } else { shell }, flags))
    }

    /// `$(shell cmd)` and `!=`: run, capture stdout, newlines become spaces, trailing newlines dropped.
    pub fn run_shell(&mut self, cmd: &str) -> R<String> {
        self.flush();
        let env = self.build_env()?;
        let (shell, flags) = self.shell_and_flags()?;
        let out = Command::new(&shell)
            .arg(&flags)
            .arg(cmd)
            .env_clear()
            .envs(env)
            .stdin(Stdio::inherit())
            .stderr(Stdio::inherit())
            .stdout(Stdio::piped())
            .output();
        match out {
            Ok(o) => {
                let code = o.status.code().unwrap_or(128 + 9);
                self.vars.set(".SHELLSTATUS", code.to_string(), Flavor::Simple, Origin::Default);
                let text = String::from_utf8_lossy(&o.stdout).into_owned();
                Ok(text.trim_end_matches('\n').replace('\n', " "))
            }
            Err(e) => {
                self.err(&messages::exec_failed(&self.label(), &shell, &io_message(&e)));
                self.vars.set(".SHELLSTATUS", "127".into(), Flavor::Simple, Origin::Default);
                Ok(String::new())
            }
        }
    }

    fn rule_enabled(&self, i: usize) -> bool {
        let r = &self.rules.patterns[i];
        if r.recipe.is_empty() {
            return false;
        }
        match &r.suffix {
            Some((a, b)) => {
                let has = |x: &String| self.rules.suffixes.contains(x);
                has(a) && (b.is_empty() || has(b))
            }
            None => true,
        }
    }

    /// Implicit rule search (manual 10.8): the matching rule with the shortest stem whose prerequisites
    /// exist or can be made.
    fn find_implicit(&mut self, walk: &Walk, name: &str, depth: usize, seen: &mut Vec<String>) -> Option<Chosen> {
        // Rules whose prerequisites exist (or are mentioned) win over rules needing a chain of intermediates.
        match self.search_implicit(walk, name, depth, seen, false) {
            Some(c) => Some(c),
            None => self.search_implicit(walk, name, depth, seen, true),
        }
    }

    fn search_implicit(&mut self, walk: &Walk, name: &str, depth: usize, seen: &mut Vec<String>, chain: bool) -> Option<Chosen> {
        if depth > 6 || seen.iter().any(|s| s == name) {
            return None;
        }
        seen.push(name.to_string());
        let (dir, base) = match name.rfind('/') {
            Some(p) => (&name[..=p], &name[p + 1..]),
            None => ("", name),
        };
        let mut best: Option<Chosen> = None;
        for i in 0..self.rules.patterns.len() {
            if !self.rule_enabled(i) {
                continue;
            }
            let rule = self.rules.patterns[i].clone();
            for tp in &rule.targets {
                let slash = tp.contains('/');
                let subject = if slash { name } else { base };
                let Some(stem) = crate::expand::pat_stem(tp, subject).map(String::from) else { continue };
                let stem = if slash { stem } else { format!("{dir}{stem}") };
                if tp == "%" && depth > 0 {
                    continue;
                }
                if best.as_ref().is_some_and(|b| b.stem.len() <= stem.len()) {
                    continue;
                }
                let sub = |w: &String| w.replacen('%', &stem, 1);
                let prereqs: Vec<String> = rule.prereqs.iter().map(sub).collect();
                let order: Vec<String> = rule.order_only.iter().map(sub).collect();
                if prereqs.iter().any(|p| p == name) {
                    continue;
                }
                let mut ok = true;
                for p in &prereqs {
                    let reachable = mtime(p).is_some()
                        || walk.mentioned.contains(p)
                        || (chain && self.find_implicit(walk, p, depth + 1, seen).is_some());
                    if !reachable {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    best = Some(Chosen { rule: i, stem, prereqs, order });
                }
            }
        }
        seen.pop();
        best
    }

    /// Bring a makefile up to date (manual 3.5); true when its recipe ran.
    pub fn remake_makefile(&mut self, name: &str) -> R<Outcome> {
        let mut walk = Walk::default();
        self.fill_mentioned(&mut walk);
        self.update(&mut walk, name, None)
    }

    fn fill_mentioned(&self, walk: &mut Walk) {
        for (n, t) in &self.rules.targets {
            walk.mentioned.insert(n.clone());
            walk.mentioned.extend(t.prereqs.iter().cloned());
            walk.mentioned.extend(t.order_only.iter().cloned());
        }
    }

    /// Update every goal in turn. Returns the exit status.
    pub fn update_goals(&mut self, goals: &[String]) -> R<i32> {
        let mut walk = Walk::default();
        self.fill_mentioned(&mut walk);
        let mut status = 0;
        for g in goals {
            let before = self.ran;
            let o = self.update(&mut walk, g, None)?;
            if o.failed {
                status = 2;
                if !o.own_failure {
                    self.err(&messages::not_remade(&self.label(), g));
                }
            } else if self.ran == before {
                let t = self.rules.get(g);
                let has_cmds = t.is_some_and(|t| t.has_recipe || t.dc.iter().any(|d| !d.recipe.is_empty())) || walk.implicit.contains(g);
                let msg = if has_cmds && !self.rules.phony.contains(g) {
                    messages::up_to_date(&self.label(), g)
                } else {
                    messages::nothing_to_be_done(&self.label(), g)
                };
                if !self.opts.silent && !self.opts.question {
                    self.out(&msg);
                }
            }
        }
        let made = if self.opts.question { Vec::new() } else { std::mem::take(&mut walk.intermediates) };
        let gone: Vec<String> = made
            .into_iter()
            .filter(|f| {
                !self.rules.precious_all
                    && !self.rules.precious.contains(f)
                    && (self.opts.dry_run || std::path::Path::new(f).exists())
            })
            .collect();
        if !gone.is_empty() {
            self.out(&format!("rm {}", gone.join(" ")));
            if !self.opts.dry_run {
                for f in &gone {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
                if self.opts.question && status == 0 && self.ran > 0 {
            status = 1;
        }
        Ok(status)
    }

    fn update(&mut self, walk: &mut Walk, name: &str, needed_by: Option<&str>) -> R<Outcome> {
        let mark = self.scope.len();
        let mut add: Vec<crate::rules::TVar> = Vec::new();
        for (pat, tv) in &self.rules.pattern_vars {
            if crate::expand::pat_stem(pat, name).is_some() {
                add.push(tv.clone());
            }
        }
        if let Some(t) = self.rules.get(name) {
            add.extend(t.vars.iter().cloned());
        }
        self.scope.extend(add);
        let r = self.update_inner(walk, name, needed_by);
        self.scope.truncate(mark);
        r
    }

    fn update_inner(&mut self, walk: &mut Walk, name: &str, needed_by: Option<&str>) -> R<Outcome> {
        if let Some(o) = walk.done.get(name) {
            return Ok(*o);
        }
        if let Some(parent) = walk.stack.last() {
            if walk.stack.iter().any(|s| s == name) {
                self.err(&messages::circular(&self.label(), parent, name));
                return Ok(Outcome { dropped: true, ..Outcome::default() });
            }
        }
        let own_mtime = mtime(name);
        let phony = self.rules.phony.contains(name);
        if self.rules.get(name).is_some_and(|t| !t.dc.is_empty()) {
            let o = self.update_double(walk, name)?;
            walk.done.insert(name.to_string(), o);
            return Ok(o);
        }
        let explicit = self.rules.get(name).cloned();
        let has_recipe = explicit.as_ref().is_some_and(|r| r.has_recipe);
        let mut chosen = None;
        if !has_recipe && !phony {
            chosen = self.find_implicit(walk, name, 0, &mut Vec::new());
        }
        let mut n_impl = 0usize;
        let rule = match (explicit, chosen) {
            (None, None) => {
                let o = self.update_without_rule(name, needed_by, own_mtime)?;
                walk.done.insert(name.to_string(), o);
                return Ok(o);
            }
            (e, None) => e.unwrap_or_default(),
            (e, Some(c)) => {
                let mut t = e.unwrap_or_default();
                let pr = &self.rules.patterns[c.rule];
                n_impl = c.prereqs.len();
                let mut prereqs = c.prereqs.clone();
                prereqs.extend(t.prereqs.iter().cloned());
                let mut order = c.order.clone();
                order.extend(t.order_only.iter().cloned());
                t.prereqs = prereqs;
                t.order_only = order;
                t.recipe = pr.recipe.clone();
                t.has_recipe = true;
                t.stem = Some(c.stem.clone());
                walk.implicit.insert(name.to_string());
                let secondary = self.rules.secondary_all || self.rules.secondary.contains(name);
                let intermediate = self.rules.intermediate.contains(name)
                    || (!walk.mentioned.contains(name) && needed_by.is_some() && !secondary);
                if intermediate && !self.rules.precious.contains(name) {
                    // A missing intermediate is not remade when its target is newer than its sources.
                    if let (None, Some(pm)) = (own_mtime, needed_by.and_then(mtime)) {
                        let mut stale = false;
                        walk.stack.push(name.to_string());
                        for p in &t.prereqs {
                            let o = self.update(walk, p, Some(name))?;
                            stale |= o.remade || o.failed || mtime(p).is_some_and(|m| m > pm);
                        }
                        walk.stack.pop();
                        if !stale {
                            let o = Outcome::default();
                            walk.done.insert(name.to_string(), o);
                            return Ok(o);
                        }
                    }
                    walk.intermediates.push(name.to_string());
                }
                t
            }
        };
        let mut rule = rule;
        if self.rules.second_expansion {
            self.second_expand(name, &mut rule, n_impl)?;
        }
        walk.stack.push(name.to_string());
        let mut failed = false;
        let mut any_remade = false;
        let exists_before = own_mtime.is_some();
        // Explicit prerequisites are brought up to date before the implicit rule's, but the lists
        // `$^` and `$?` keep the implicit ones first.
        let idxs: Vec<usize> = (n_impl..rule.prereqs.len()).chain(0..n_impl).collect();
        let (mut normal_i, mut newer_i): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        for i in idxs {
            let p = &rule.prereqs[i];
            let o = self.update(walk, p, Some(name))?;
            if o.dropped {
                continue;
            }
            normal_i.push(i);
            failed |= o.failed;
            any_remade |= o.remade;
            let newer_file = match (mtime(p), own_mtime) {
                (Some(pm), Some(tm)) => pm > tm,
                _ => false,
            };
            if o.remade || !exists_before || newer_file {
                newer_i.push(i);
            }
        }
        normal_i.sort_unstable();
        newer_i.sort_unstable();
        let normal: Vec<String> = normal_i.iter().map(|&i| rule.prereqs[i].clone()).collect();
        let newer: Vec<String> = newer_i.iter().map(|&i| rule.prereqs[i].clone()).collect();
        let mut order = Vec::new();
        for p in &rule.order_only {
            let o = self.update(walk, p, Some(name))?;
            if !o.dropped {
                order.push(p.clone());
                failed |= o.failed;
            }
        }
        walk.stack.pop();
        let mut outcome = Outcome { failed, ..Outcome::default() };
        if !failed {
            let needs = phony || !exists_before || any_remade || !newer.is_empty() || self.opts.always_make;
            if needs {
                outcome.remade = true;
                if let Err(e) = self.run_recipe(name, &rule.recipe, &normal, &newer, &order, rule.stem.as_deref()) {
                    let deleted = if matches!(e, RecipeError::Failed(_)) { self.delete_on_error(name, own_mtime) } else { None };
                    if self.opts.keep_going && matches!(e, RecipeError::Failed(_)) {
                        if let RecipeError::Failed(line) = e {
                            self.err(&line);
                        }
                        if let Some(d) = deleted {
                            self.err(&d);
                        }
                        outcome.failed = true;
                        outcome.own_failure = true;
                    } else {
                        let mut f = e.into_fatal();
                        if let Some(d) = deleted {
                            f.0.push('\n');
                            f.0.push_str(&d);
                        }
                        return Err(f);
                    }
                }
            }
        }
        walk.done.insert(name.to_string(), outcome);
        Ok(outcome)
    }

    /// Second expansion of prerequisite lists (manual 3.9), within the automatic variables `$@` and `$*`.
    /// The first `skip` normal prerequisites (from an implicit rule) were already expanded.
    fn second_expand(&mut self, name: &str, rule: &mut crate::rules::Target, skip: usize) -> R<()> {
        let has = |v: &[String]| v.iter().any(|w| w.contains('$'));
        if !has(&rule.prereqs[skip.min(rule.prereqs.len())..]) && !has(&rule.order_only) {
            return Ok(());
        }
        let stem = rule.stem.clone().unwrap_or_else(|| explicit_stem(&self.rules.suffixes, name));
        for k in ["<", "^", "+", "?", "|", "%"] {
            self.auto.insert(k.into(), String::new());
        }
        self.auto.insert("@".into(), name.to_string());
        self.auto.insert("*".into(), stem);
        let mut result = Ok(());
        let pass = |this: &mut Self, list: &[String], from: usize| -> R<Vec<String>> {
            let mut out: Vec<String> = list[..from.min(list.len())].to_vec();
            for w in &list[from.min(list.len())..] {
                if w.contains('$') {
                    let e = this.expand(w)?;
                    out.extend(crate::expand::words(&e).into_iter().map(crate::reader::norm_name));
                } else {
                    out.push(w.clone());
                }
            }
            Ok(out)
        };
        match pass(self, &rule.prereqs, skip) {
            Ok(v) => rule.prereqs = v,
            Err(e) => result = Err(e),
        }
        if result.is_ok() {
            match pass(self, &rule.order_only, 0) {
                Ok(v) => rule.order_only = v,
                Err(e) => result = Err(e),
            }
        }
        self.auto.clear();
        result
    }

    /// `.DELETE_ON_ERROR`: remove a target a failed recipe left modified; returns the message to print.
    fn delete_on_error(&mut self, name: &str, before: Option<SystemTime>) -> Option<String> {
        if !self.rules.delete_on_error || self.rules.phony.contains(name) || self.rules.precious_all || self.rules.precious.contains(name) {
            return None;
        }
        let now = mtime(name)?;
        if before == Some(now) || self.opts.dry_run {
            return None;
        }
        std::fs::remove_file(name).ok()?;
        Some(format!("{}: *** Deleting file '{name}'", self.label()))
    }

    /// Double-colon target: every rule is considered on its own (manual 4.13).
    fn update_double(&mut self, walk: &mut Walk, name: &str) -> R<Outcome> {
        let phony = self.rules.phony.contains(name);
        let rules = self.rules.get(name).map(|t| t.dc.clone()).unwrap_or_default();
        let mut outcome = Outcome::default();
        walk.stack.push(name.to_string());
        let own = mtime(name);
        for r in rules {
            let (mut failed, mut any_remade) = (false, false);
            let (mut normal, mut newer, mut order) = (Vec::new(), Vec::new(), Vec::new());
            for p in &r.prereqs {
                let o = self.update(walk, p, Some(name))?;
                if o.dropped {
                    continue;
                }
                normal.push(p.clone());
                failed |= o.failed;
                any_remade |= o.remade;
                let newer_file = matches!((mtime(p), own), (Some(pm), Some(tm)) if pm > tm);
                if o.remade || own.is_none() || newer_file {
                    newer.push(p.clone());
                }
            }
            for p in &r.order_only {
                let o = self.update(walk, p, Some(name))?;
                if !o.dropped {
                    order.push(p.clone());
                    failed |= o.failed;
                }
            }
            if failed {
                outcome.failed = true;
                continue;
            }
            let needs = phony || own.is_none() || r.prereqs.is_empty() || any_remade || !newer.is_empty() || self.opts.always_make;
            if needs && !r.recipe.is_empty() {
                outcome.remade = true;
                if let Err(e) = self.run_recipe(name, &r.recipe, &normal, &newer, &order, None) {
                    if self.opts.keep_going && matches!(e, RecipeError::Failed(_)) {
                        if let RecipeError::Failed(line) = e {
                            self.err(&line);
                        }
                        outcome.failed = true;
                        outcome.own_failure = true;
                    } else {
                        walk.stack.pop();
                        return Err(e.into_fatal());
                    }
                }
            }
        }
        walk.stack.pop();
        Ok(outcome)
    }

    fn update_without_rule(&mut self, name: &str, needed_by: Option<&str>, own_mtime: Option<SystemTime>) -> R<Outcome> {
        if self.rules.get(".DEFAULT").is_some_and(|t| t.has_recipe) && own_mtime.is_none() {
            // TODO(milestone 2): `.DEFAULT` belongs to the implicit-rule search; this is the plain case.
            let recipe = self.rules.get(".DEFAULT").map(|t| t.recipe.clone()).unwrap_or_default();
            return match self.run_recipe(name, &recipe, &[], &[], &[], None) {
                Ok(()) => Ok(Outcome { remade: true, ..Outcome::default() }),
                Err(e) => Err(e.into_fatal()),
            };
        }
        if own_mtime.is_some() {
            return Ok(Outcome::default());
        }
        if self.opts.keep_going {
            self.err(&messages::no_rule(&self.label(), name, needed_by, false));
            return Ok(Outcome { failed: true, own_failure: true, ..Outcome::default() });
        }
        Err(Fatal(messages::no_rule(&self.label(), name, needed_by, true)))
    }

    fn run_recipe(
        &mut self,
        target: &str,
        recipe: &[RecipeLine],
        prereqs: &[String],
        newer: &[String],
        order: &[String],
        stem: Option<&str>,
    ) -> Result<(), RecipeError> {
        self.auto.clear();
        self.auto.insert("@".into(), target.to_string());
        self.auto.insert("<".into(), prereqs.first().cloned().unwrap_or_default());
        self.auto.insert("^".into(), dedup(prereqs).join(" "));
        self.auto.insert("+".into(), prereqs.join(" "));
        self.auto.insert("?".into(), dedup(newer).join(" "));
        self.auto.insert("|".into(), dedup(order).join(" "));
        let stem = stem.map(String::from).unwrap_or_else(|| explicit_stem(&self.rules.suffixes, target));
        self.auto.insert("*".into(), stem);
        self.auto.insert("%".into(), String::new());
        let saved = match self.apply_scope() {
            Ok(s) => s,
            Err(f) => {
                self.auto.clear();
                return Err(RecipeError::Fatal(f));
            }
        };
        let result = self.run_lines(target, recipe);
        for (n, v) in saved.into_iter().rev() {
            self.restore(&n, v);
        }
        self.auto.clear();
        result
    }

    /// Apply the target-specific variables in force; returns what to restore afterwards.
    fn apply_scope(&mut self) -> R<Vec<(String, Option<crate::vars::Var>)>> {
        let mut saved = Vec::new();
        for tv in self.scope.clone() {
            let name = self.expand(&tv.name)?.trim().to_string();
            saved.push((name, None));
            let last = saved.len() - 1;
            saved[last].1 = self.vars.get(&saved[last].0).cloned();
            let origin = if tv.overriding { Origin::Override } else { Origin::File };
            self.assign(&tv.name, tv.op, &tv.rhs, origin)?;
        }
        Ok(saved)
    }

    fn run_lines(&mut self, target: &str, recipe: &[RecipeLine]) -> Result<(), RecipeError> {
        // GNU make expands every line of a recipe before running the first one.
        let mut expanded_lines = Vec::with_capacity(recipe.len());
        for line in recipe {
            self.loc = Some(line.loc.clone());
            expanded_lines.push(self.expand(&line.text).map_err(RecipeError::Fatal)?);
        }
        for (line, expanded) in recipe.iter().zip(&expanded_lines) {
            self.loc = Some(line.loc.clone());
            let mut s = expanded.trim_start();
            let (mut silent, mut ignore, mut force) = (false, false, false);
            while let Some(c) = s.chars().next() {
                match c {
                    '@' => silent = true,
                    '-' => ignore = true,
                    '+' => force = true,
                    c if c.is_whitespace() => {}
                    _ => break,
                }
                s = &s[c.len_utf8()..];
            }
            if s.trim().is_empty() {
                continue;
            }
            silent |= self.opts.silent || self.rules.silent_all || self.rules.silent.contains(target);
            ignore |= self.opts.ignore_errors || self.rules.ignore_all || self.rules.ignore.contains(target);
            let recursive = line.text.contains("$(MAKE)") || line.text.contains("${MAKE}");
            self.ran += 1;
            if self.opts.question && !(force || recursive) {
                continue;
            }
            if !silent || self.opts.dry_run {
                self.out(s);
            }
            if self.opts.dry_run && !(force || recursive) {
                continue;
            }
            let ended = self.run_command(s).map_err(RecipeError::Fatal)?;
            if !matches!(ended, Ended::Code(0)) {
                let loc = line.loc.clone();
                let msg = match ended {
                    Ended::Code(c) => messages::recipe_failed(&self.label(), &loc, target, &format!("Error {c}"), ignore),
                    Ended::Signal(n) => messages::recipe_failed(&self.label(), &loc, target, &signal_name(n), ignore),
                };
                if ignore {
                    // GNU make hides the "(ignored)" notice under -s.
                    if !self.opts.silent {
                        self.err(&msg);
                    }
                } else {
                    return Err(RecipeError::Failed(msg));
                }
            }
        }
        Ok(())
    }

    /// Run one recipe line; returns the exit status (127 when the program cannot be found).
    fn run_command(&mut self, cmd: &str) -> R<Ended> {
        self.flush();
        let env = self.build_env()?;
        let (shell, flags) = self.shell_and_flags()?;
        let first = cmd.split_whitespace().next().unwrap_or("");
        let direct = shell == "/bin/sh" && !cmd.contains(|c| SHELL_META.contains(c)) && !SHELL_ONLY.contains(&first);
        let mut c;
        if direct {
            let ws = words(cmd);
            c = Command::new(ws[0]);
            c.args(&ws[1..]);
        } else {
            c = Command::new(&shell);
            c.arg(&flags).arg(cmd);
        }
        c.env_clear().envs(env);
        match c.status() {
            Ok(st) => {
                use std::os::unix::process::ExitStatusExt;
                Ok(match st.code() {
                    Some(c) => Ended::Code(c),
                    None => Ended::Signal(st.signal().unwrap_or(0)),
                })
            }
            Err(e) => {
                let prog = if direct { first.to_string() } else { shell };
                self.err(&messages::exec_failed(&self.label(), &prog, &io_message(&e)));
                Ok(Ended::Code(127))
            }
        }
    }
}

enum RecipeError {
    /// A command failed; carries the printed error line (printed by the caller).
    Failed(String),
    Fatal(Fatal),
}

impl RecipeError {
    fn into_fatal(self) -> Fatal {
        match self {
            RecipeError::Failed(m) => Fatal(m),
            RecipeError::Fatal(f) => f,
        }
    }
}

/// `No such file or directory` rather than Rust's `... (os error 2)`.
fn io_message(e: &std::io::Error) -> String {
    let s = e.to_string();
    match s.find(" (os error") {
        Some(p) => s[..p].to_string(),
        None => s,
    }
}

pub fn loc_of(file: &str, line: usize) -> Loc {
    Loc { file: file.to_string(), line }
}
