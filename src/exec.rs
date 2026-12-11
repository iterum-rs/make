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

/// Default suffix list (manual 10.7); TODO(milestone 2): honour `.SUFFIXES` changes.
const SUFFIXES: &[&str] = &[
    ".out", ".a", ".ln", ".o", ".c", ".cc", ".C", ".cpp", ".p", ".f", ".F", ".m", ".r", ".y", ".l", ".ym", ".lm",
    ".s", ".S", ".mod", ".sym", ".def", ".h", ".info", ".dvi", ".tex", ".texinfo", ".texi", ".txinfo", ".w",
    ".ch", ".web", ".sh", ".elc", ".el",
];

/// `$*` of an explicit rule: the target minus a recognised suffix, else empty.
fn explicit_stem(target: &str) -> String {
    SUFFIXES
        .iter()
        .filter(|s| target.len() > s.len() && target.ends_with(*s))
        .max_by_key(|s| s.len())
        .map(|s| target[..target.len() - s.len()].to_string())
        .unwrap_or_default()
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

    /// Bring a makefile up to date (manual 3.5); true when its recipe ran.
    pub fn remake_makefile(&mut self, name: &str) -> R<Outcome> {
        let mut walk = Walk::default();
        self.update(&mut walk, name, None)
    }

    /// Update every goal in turn. Returns the exit status.
    pub fn update_goals(&mut self, goals: &[String]) -> R<i32> {
        let mut walk = Walk::default();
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
                let has_cmds = t.is_some_and(|t| t.has_recipe);
                let msg = if has_cmds && !self.rules.phony.contains(g) {
                    messages::up_to_date(&self.label(), g)
                } else {
                    messages::nothing_to_be_done(&self.label(), g)
                };
                self.out(&msg);
            }
        }
        Ok(status)
    }

    fn update(&mut self, walk: &mut Walk, name: &str, needed_by: Option<&str>) -> R<Outcome> {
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
        let rule = self.rules.get(name).cloned();
        let Some(rule) = rule else {
            let o = self.update_without_rule(name, needed_by, own_mtime)?;
            walk.done.insert(name.to_string(), o);
            return Ok(o);
        };
        walk.stack.push(name.to_string());
        let mut failed = false;
        let mut normal: Vec<String> = Vec::new();
        let mut newer: Vec<String> = Vec::new();
        let mut any_remade = false;
        let exists_before = own_mtime.is_some();
        for p in &rule.prereqs {
            let o = self.update(walk, p, Some(name))?;
            if o.dropped {
                continue;
            }
            normal.push(p.clone());
            failed |= o.failed;
            any_remade |= o.remade;
            let newer_file = match (mtime(p), own_mtime) {
                (Some(pm), Some(tm)) => pm > tm,
                _ => false,
            };
            if o.remade || !exists_before || newer_file {
                newer.push(p.clone());
            }
        }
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
                if let Err(e) = self.run_recipe(name, &rule.recipe, &normal, &newer, &order) {
                    if self.opts.keep_going && matches!(e, RecipeError::Failed(_)) {
                        if let RecipeError::Failed(line) = e {
                            self.err(&line);
                        }
                        outcome.failed = true;
                        outcome.own_failure = true;
                    } else {
                        return Err(e.into_fatal());
                    }
                }
            }
        }
        walk.done.insert(name.to_string(), outcome);
        Ok(outcome)
    }

    fn update_without_rule(&mut self, name: &str, needed_by: Option<&str>, own_mtime: Option<SystemTime>) -> R<Outcome> {
        if self.rules.get(".DEFAULT").is_some_and(|t| t.has_recipe) && own_mtime.is_none() {
            // TODO(milestone 2): `.DEFAULT` belongs to the implicit-rule search; this is the plain case.
            let recipe = self.rules.get(".DEFAULT").map(|t| t.recipe.clone()).unwrap_or_default();
            return match self.run_recipe(name, &recipe, &[], &[], &[]) {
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
    ) -> Result<(), RecipeError> {
        self.auto.clear();
        self.auto.insert("@".into(), target.to_string());
        self.auto.insert("<".into(), prereqs.first().cloned().unwrap_or_default());
        self.auto.insert("^".into(), dedup(prereqs).join(" "));
        self.auto.insert("+".into(), prereqs.join(" "));
        self.auto.insert("?".into(), dedup(newer).join(" "));
        self.auto.insert("|".into(), dedup(order).join(" "));
        self.auto.insert("*".into(), explicit_stem(target));
        self.auto.insert("%".into(), String::new());
        let result = self.run_lines(target, recipe);
        self.auto.clear();
        result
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
