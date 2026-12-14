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

/// Unquoted, unescaped characters that force the use of the shell (otherwise the command is run directly).
const SHELL_META: &str = "\"`$|&;<>(){}[]*?~!^#\n";

/// Splits a command into the words the shell would give a program, handling single quotes and backslash
/// escapes itself. `None` when the shell is needed: an unquoted metacharacter, an unterminated quote, an
/// assignment or a shell builtin as the first word.
fn direct_words(cmd: &str, newline_in_word: bool) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    let mut eq_unquoted = false;
    let mut chars = cmd.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            '\'' => {
                have = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        q => cur.push(q),
                    }
                }
            }
            '\\' => {
                match chars.next() {
                    // A backslash-newline is a continuation: both vanish.
                    Some('\n') => {}
                    Some(n) => {
                        have = true;
                        cur.push(n);
                    }
                    None => have = true,
                }
            }
            c if SHELL_META.contains(c) && !(newline_in_word && c == '\n') => return None,
            c => {
                if c == '=' && out.is_empty() {
                    eq_unquoted = true;
                }
                have = true;
                cur.push(c);
            }
        }
    }
    if have {
        out.push(cur);
    }
    let first = out.first()?;
    if eq_unquoted || SHELL_ONLY.contains(&first.as_str()) {
        return None;
    }
    Some(out)
}

/// A command with nothing but blanks and backslash-newlines (after its prefixes) runs nothing.
fn blank_command(s: &str) -> bool {
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some('\n') | None) {
            continue;
        }
        if !c.is_whitespace() {
            return false;
        }
    }
    true
}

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
    /// Prerequisites equal to the target itself, dropped from the lists.
    dropped: usize,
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
    /// Prerequisites an `::` pattern rule took as they are: a recipe-less explicit rule gets no implicit search.
    no_implicit: HashSet<String>,
    /// Intermediate files that were made, in order.
    intermediates: Vec<String>,
    /// Targets found through directory search whose path was kept: name -> path (manual 4.5.3).
    found: HashMap<String, String>,
    /// Found paths of the targets being processed: messages name them by that path.
    disp: HashMap<String, String>,
    /// Found paths of every target seen by directory search (kept or not), for modification times.
    cur: HashMap<String, String>,
    /// Ids of `&::` rules whose recipe already ran.
    dc_ran: HashSet<usize>,
    /// A missing intermediate being checked passes on the modification time of the file that needs it.
    inherit: HashMap<String, SystemTime>,
}

impl Walk {
    /// The name to give a prerequisite once it is up to date: the path directory search found, if kept.
    fn path_of(&self, name: &str) -> String {
        self.found.get(name).cloned().unwrap_or_else(|| name.to_string())
    }
}

/// A `vpath` pattern matched against a file name: `%` matches any sequence, `\%` is a literal percent and
/// backslashes that quote a `%` or another such backslash are halved (manual 4.5.2).
fn vpath_match(pat: &str, name: &str) -> bool {
    // The directive's text is first unquoted like a rule's (an odd run of backslashes before a percent
    // loses its quoting backslash and half of the rest, an even run is left alone), then the pattern is
    // read again with the rules of the manual (observed on GNU make 4.4.1).
    let mut first = String::new();
    let cs: Vec<char> = pat.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '\\' {
            let start = i;
            while i < cs.len() && cs[i] == '\\' {
                i += 1;
            }
            let run = i - start;
            let keep = if i < cs.len() && cs[i] == '%' && run % 2 == 1 { (run - 1) / 2 } else { run };
            first.extend(std::iter::repeat_n('\\', keep));
        } else {
            first.push(cs[i]);
            i += 1;
        }
    }
    let pat = first.as_str();
    let (mut pre, mut suf) = (String::new(), String::new());
    let mut wild = false;
    let cs: Vec<char> = pat.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '\\' {
            let start = i;
            while i < cs.len() && cs[i] == '\\' {
                i += 1;
            }
            let run = i - start;
            let target = if wild { &mut suf } else { &mut pre };
            if i < cs.len() && cs[i] == '%' {
                target.extend(std::iter::repeat_n('\\', run / 2));
                if run % 2 == 1 {
                    target.push('%');
                    i += 1;
                }
            } else {
                target.extend(std::iter::repeat_n('\\', run));
            }
        } else if cs[i] == '%' && !wild {
            wild = true;
            i += 1;
        } else {
            if wild { suf.push(cs[i]) } else { pre.push(cs[i]) }
            i += 1;
        }
    }
    if wild {
        name.len() >= pre.len() + suf.len() && name.starts_with(&pre) && name.ends_with(&suf)
    } else {
        pre == name
    }
}

fn join_dir(dir: &str, file: &str) -> String {
    format!("{}/{file}", dir.trim_end_matches('/'))
}

fn mtime(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// C `%.{prec}g` for a non-negative number.
fn fmt_g(v: f64, prec: usize) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    let sci = format!("{:.*e}", prec - 1, v);
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if exp < -4 || exp >= prec as i32 {
        let mant = if mant.contains('.') { mant.trim_end_matches('0').trim_end_matches('.') } else { mant };
        return format!("{mant}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let fixed = format!("{:.*}", (prec as i32 - 1 - exp).max(0) as usize, v);
    if fixed.contains('.') { fixed.trim_end_matches('0').trim_end_matches('.').to_string() } else { fixed }
}

/// `--shuffle` permutation: `reverse` or a seeded Fisher-Yates driven by a small generator.
fn shuffle_slice<T>(v: &mut [T], mode: &str, salt: &str) {
    if mode == "identity" {
        return;
    }
    if mode == "reverse" {
        v.reverse();
        return;
    }
    let mut x: u64 = mode.parse::<i64>().unwrap_or(0) as u64 ^ 0x9E37_79B9_7F4A_7C15;
    for b in salt.bytes() {
        x = (x ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3);
    }
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

fn dedup(v: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    v.iter().filter(|x| seen.insert(x.as_str().to_string())).cloned().collect()
}

impl Make {
    /// Modification time as the walk sees it: `-W` files are far in the future, `-o` files far in the past.
    pub fn mt_public(&self, name: &str) -> Option<SystemTime> {
        self.mt(name)
    }

    fn is_new(&self, name: &str) -> bool {
        self.new_files.contains(&crate::reader::norm_name(name))
    }

    fn is_old(&self, name: &str) -> bool {
        self.old_files.contains(&crate::reader::norm_name(name))
    }

    fn mt(&self, name: &str) -> Option<SystemTime> {
        if self.is_new(name) {
            return Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1 << 33));
        }
        if self.is_old(name) {
            return Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1));
        }
        let t = mtime(name)?;
        if !self.skew.get() {
            if let Ok(ahead) = t.duration_since(SystemTime::now()) {
                if !ahead.is_zero() {
                    self.skew.set(true);
                    let secs = ahead.as_secs_f64();
                    // Two significant digits below 100 s, whole seconds (truncated) from there (observed on GNU make).
                    let shown = if secs < 100.0 { fmt_g(secs, 2) } else { (secs.floor() as u64).to_string() };
                    let text = format!("Warning: File '{name}' has modification time {shown} s in the future");
                    self.err(&format!("{}: {text}", self.label()));
                }
            }
        }
        Some(t)
    }

    /// The closing notice after a file with a future modification time was reported.
    pub fn skew_final(&self) {
        if self.skew.get() {
            self.err(&format!("{}: warning:  Clock skew detected.  Your build may be incomplete.", self.label()));
        }
    }

    /// `--trace`: remember why the recipe about to run is needed.
    fn set_trace_reason(&mut self, phony: bool, exists: bool, newer: &[String]) {
        if self.opts.trace {
            self.trace_reason = Some(if phony {
                "target is .PHONY".to_string()
            } else if !exists {
                "target does not exist".to_string()
            } else if !newer.is_empty() {
                newer.join(" ")
            } else {
                "unknown reasons".to_string()
            });
        }
    }

    /// `-q` is ignored when `-t` is given.
    fn questioning(&self) -> bool {
        self.opts.question && !self.opts.touch
    }

    /// `-t`: announce and perform the touch of a target instead of running its recipe.
    fn touch_file(&mut self, name: &str) {
        self.ran += 1;
        let silent = self.opts.silent || self.rules.silent_all || self.rules.silent.contains(name);
        if !silent {
            self.out(&format!("touch {name}"));
        }
        if !self.opts.dry_run {
            if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(name) {
                let _ = f.set_modified(SystemTime::now());
            }
        }
    }

    /// Order in which the prerequisites of a target are visited: `(order_only, index)`. Normal ones first
    /// (explicit before implicit), then order-only ones; `--shuffle` permutes the whole list.
    fn visit_order(&self, name: &str, normal: usize, n_impl: usize, order_only: usize, oo_at: &[usize], shuffled: bool) -> Vec<(bool, usize)> {
        let mut v: Vec<(bool, usize)> = Vec::new();
        if n_impl == 0 && oo_at.len() == order_only {
            // Order-only prerequisites keep their place among the normal ones.
            let mut next = 0;
            for p in 0..normal {
                while next < order_only && oo_at[next] <= p {
                    v.push((true, next));
                    next += 1;
                }
                v.push((false, p));
            }
            v.extend((next..order_only).map(|i| (true, i)));
        } else {
            v.extend((n_impl..normal).chain(0..n_impl).map(|i| (false, i)));
            v.extend((0..order_only).map(|i| (true, i)));
        }
        let serial = self.rules.notparallel_all || self.rules.notparallel.contains(name) || self.rules.get(name).is_some_and(|t| t.wait);
        if let (Some(mode), false, true) = (self.opts.shuffle.clone(), serial, shuffled) {
            shuffle_slice(&mut v, &mode, name);
        }
        v
    }

    /// Environment for child processes: exported variables, expanded.
    pub fn build_env(&mut self) -> R<Vec<(String, String)>> {
        let all = self.vars.export_all;
        let names: Vec<String> = self
            .vars
            .iter()
            .filter(|(n, v)| {
                // Without an `export` of its own, a built-in or automatic variable is not passed on.
                let on = v.export.unwrap_or(all && ((n.as_str() == "GNUMAKEFLAGS" && self.read_done) || !matches!(v.origin, Origin::Default | Origin::Automatic)));
                let valid = n.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                    && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                on && (valid || v.export == Some(true)) && !matches!(n.as_str(), "MAKEFLAGS" | "MFLAGS" | "MAKELEVEL" | "MAKE_RESTARTS")
            })
            .map(|(n, _)| n.clone())
            .collect();
        let mut env = Vec::new();
        // Computing a value may run `$(shell)`, which needs an environment too: that nested one leaves out
        // the variables being computed and any that cannot be expanded in that state.
        let nested = !self.env_stack.is_empty() || !self.expanding.is_empty();
        for n in names {
            if self.env_stack.contains(&n) || self.expanding.contains(&n) {
                continue;
            }
            self.env_stack.push(n.clone());
            let r = self.lookup(&n);
            self.env_stack.pop();
            match r {
                Ok(v) => env.push((n, v)),
                Err(_) if nested => {}
                Err(e) => return Err(e),
            }
        }
        // `SHELL` is not exported unless asked for: children keep the `SHELL` they inherited.
        let shell_exported = self.vars.get("SHELL").is_some_and(|v| v.export == Some(true));
        if !shell_exported {
            env.retain(|(n, _)| n != "SHELL");
            if let Ok(orig) = std::env::var("SHELL") {
                env.push(("SHELL".into(), orig));
            }
        }
        let flags = self.lookup("MAKEFLAGS")?;
        env.push(("MAKEFLAGS".into(), flags));
        let mflags = self.vars.get("MFLAGS").map(|v| v.value.clone()).unwrap_or_default();
        env.push(("MFLAGS".into(), mflags));
        env.push(("MAKELEVEL".into(), (self.level + 1).to_string()));
        Ok(env)
    }

    /// The shell command line before the command text: the words of `SHELL`, then those of `.SHELLFLAGS`.
    fn shell_and_flags(&mut self) -> R<Vec<String>> {
        let shell = self.lookup("SHELL")?;
        let flags = self.lookup(".SHELLFLAGS")?;
        // An empty `SHELL` is not replaced: the first word of `.SHELLFLAGS` becomes the program.
        // Once `.ONESHELL` has been read, `SHELL` is the program name as a whole: no splitting at blanks.
        let mut argv: Vec<String> = if self.rules.oneshell && !shell.is_empty() {
            vec![shell.clone()]
        } else {
            words(&shell).into_iter().map(String::from).collect()
        };
        argv.extend(quoted_words(&flags));
        Ok(argv)
    }

    /// The command to run for `cmd`: the program executed directly when the shell is the default one and the
    /// text has nothing the shell would interpret, otherwise `SHELL .SHELLFLAGS cmd`. Also returns the program name
    /// used in "cannot execute" messages.
    fn shell_command(&mut self, cmd: &str, newline_in_word: bool) -> R<(Command, String)> {
        let mut argv = self.shell_and_flags()?;
        if self.dash_prefix && argv.get(1).is_some_and(|f| f == "-ec") {
            argv[1] = "-c".into();
        }
        let direct = if argv == ["/bin/sh", "-c"] { direct_words(cmd, newline_in_word) } else { None };
        let (mut c, prog);
        if let Some(ws) = direct {
            c = Command::new(&ws[0]);
            c.args(&ws[1..]);
            prog = ws[0].clone();
        } else if argv.is_empty() {
            // No shell and no flags: the command text itself is the program name.
            c = Command::new(cmd);
            prog = cmd.to_string();
        } else {
            c = Command::new(&argv[0]);
            c.args(&argv[1..]).arg(cmd);
            prog = argv[0].clone();
        }
        Ok((c, prog))
    }

    /// `$(shell cmd)` and `!=`: run, capture stdout, newlines become spaces, trailing newlines dropped.
    pub fn run_shell(&mut self, cmd: &str, strip_all: bool) -> R<String> {
        if cmd.trim().is_empty() {
            return Ok(String::new());
        }
        // Without shell metacharacters the text is run directly and a newline stays inside its word; with
        // some, the shell gets the text with its newlines removed.
        let meta = direct_words(cmd, true).is_none();
        let cmd = &if meta { remove_newlines(cmd) } else { cmd.to_string() };
        self.flush();
        let env = self.build_env()?;
        let (mut c, prog) = self.shell_command(cmd, !meta)?;
        let out = c
            .env_clear()
            .envs(env)
            .stdin(Stdio::inherit())
            .stderr(Stdio::inherit())
            .stdout(Stdio::piped())
            .output();
        let out = match out {
            Err(e) if e.raw_os_error() == Some(8) => {
                let env = self.build_env()?;
                Command::new("/bin/sh").arg("-c").arg(cmd).env_clear().envs(env).stdin(Stdio::inherit()).stderr(Stdio::inherit()).stdout(Stdio::piped()).output()
            }
            other => other,
        };
        match out {
            Ok(o) => {
                use std::os::unix::process::ExitStatusExt;
                let code = o.status.code().unwrap_or_else(|| 128 + o.status.signal().unwrap_or(9));
                self.vars.set(".SHELLSTATUS", code.to_string(), Flavor::Simple, Origin::Override);
                let text = String::from_utf8_lossy(&o.stdout).into_owned();
                let text = text.replace("\r\n", "\n");
                // `$(shell)` drops every trailing newline, `!=` only the last one.
                let kept = if strip_all { text.trim_end_matches('\n') } else { text.strip_suffix('\n').unwrap_or(&text) };
                Ok(kept.replace('\n', " "))
            }
            Err(e) => {
                self.err(&messages::exec_failed(&self.label(), &prog, &io_message(&e)));
                self.vars.set(".SHELLSTATUS", "127".into(), Flavor::Simple, Origin::Override);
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
        // Last resort: a prerequisite only named as a prerequisite elsewhere still makes a rule applicable.
        for mode in 0..3 {
            if let Some(c) = self.search_implicit(walk, name, depth, seen, mode) {
                return Some(c);
            }
        }
        None
    }

    fn search_implicit(&mut self, walk: &Walk, name: &str, depth: usize, seen: &mut Vec<String>, mode: u8) -> Option<Chosen> {
        let chain = mode >= 1;
        if depth > 6 || seen.iter().any(|s| s == name) {
            return None;
        }
        seen.push(name.to_string());
        let (dir, base) = match name.rfind('/') {
            Some(p) => (&name[..=p], &name[p + 1..]),
            None => ("", name),
        };
        let mut best: Option<Chosen> = None;
        let se_acc = if self.rules.second_expansion { self.explicit_expanded(name) } else { (Vec::new(), Vec::new()) };
        // A name some ordinary implicit target matches never falls back to a non-terminal match-anything rule.
        // Every known suffix is such a type too, even when no rule has it as a target.
        let typed = self.rules.suffixes.iter().any(|s| s.len() > 1 && base.len() > s.len() && base.ends_with(s.as_str())) || (0..self.rules.patterns.len()).any(|i| {
            self.rule_enabled(i)
                && self.rules.patterns[i].targets.iter().any(|tp| {
                    tp != "%" && crate::expand::pat_stem(tp, if tp.contains('/') { name } else { base }).is_some()
                })
        });
        for i in 0..self.rules.patterns.len() {
            if !self.rule_enabled(i) {
                continue;
            }
            let rule = self.rules.patterns[i].clone();
            if typed && !rule.terminal && rule.targets.iter().all(|t| t == "%") {
                continue;
            }
            for tp in &rule.targets {
                let slash = tp.contains('/');
                let subject = if slash { name } else { base };
                let Some(stem) = crate::expand::pat_stem(tp, subject).map(String::from) else { continue };
                let stem = if slash { stem } else { format!("{dir}{stem}") };
                if tp == "%" && depth > 0 {
                    continue;
                }
                // On equal stems the first rule wins, but a rule of the makefile beats a built-in one.
                let displaces = |b: &Chosen| b.stem.len() == stem.len() && self.rules.patterns[b.rule].builtin && !rule.builtin;
                if best.as_ref().is_some_and(|b| b.stem.len() <= stem.len() && !displaces(b)) {
                    continue;
                }
                let deferred = self.rules.second_expansion && rule.prereqs.iter().chain(rule.order_only.iter()).any(|w| w.contains('$'));
                let plain = if slash { stem.as_str() } else { &stem[dir.len()..] };
                let prefix = if slash { "" } else { dir };
                let (prereqs, order) = if deferred {
                    match self.expand_pattern_deps(name, &stem, plain, prefix, &rule, &se_acc) {
                        Some(v) => v,
                        None => continue,
                    }
                } else {
                    // The directory of the target goes in front of each word that has a `%`.
                    let sub = |w: &String| if w.contains('%') { format!("{prefix}{}", w.replacen('%', plain, 1)) } else { w.clone() };
                    // A stem holding wildcard characters makes prerequisites that name the files that match.
                    let glob = |l: Vec<String>| if stem.contains(['*', '?', '[']) { crate::glob::expand_names(l, false) } else { l };
                    (glob(rule.prereqs.iter().map(sub).collect::<Vec<String>>()), glob(rule.order_only.iter().map(sub).collect::<Vec<String>>()))
                };
                let dropped = prereqs.iter().chain(order.iter()).filter(|p| *p == name).count();
                let (prereqs, order) = if dropped > 0 {
                    (prereqs.into_iter().filter(|p| p != name).collect::<Vec<_>>(), order.into_iter().filter(|p| p != name).collect::<Vec<_>>())
                } else {
                    (prereqs, order)
                };
                let mut ok = true;
                for p in &prereqs {
                    let reachable = self.exists_or_found(p)
                        || self.rules.get(p).is_some()
                        || (mode == 2 && walk.mentioned.contains(p))
                        || self.rules.phony.contains(p)
                        || (chain && !rule.terminal && self.find_implicit(walk, p, depth + 1, seen).is_some());
                    if !reachable {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    best = Some(Chosen { rule: i, stem, prereqs, order, dropped });
                }
            }
        }
        seen.pop();
        best
    }

    /// Whether the implicit rule search finds a rule for `name`.
    pub fn has_implicit_rule(&mut self, name: &str) -> bool {
        let mut walk = Walk::default();
        self.fill_mentioned(&mut walk);
        self.find_implicit(&walk, name, 0, &mut Vec::new()).is_some()
    }

    /// Bring a makefile up to date (manual 3.5); true when its recipe ran.
    pub fn remake_makefile(&mut self, name: &str) -> R<Outcome> {
        let mut walk = Walk::default();
        self.fill_mentioned(&mut walk);
        // Makefiles are remade for real even under -n, -q and -t (manual 3.5), unless one is also a goal:
        // then the options apply to it.
        let is_goal = self.opts.goals.iter().any(|g| crate::reader::norm_name(g) == name);
        let (dry, question, touch) = (self.opts.dry_run, self.opts.question, self.opts.touch);
        if !is_goal {
            self.opts.dry_run = false;
            self.opts.question = false;
            self.opts.touch = false;
        }
        let ran = self.ran;
        let r = self.update(&mut walk, name, None);
        self.opts.dry_run = dry;
        self.opts.question = question;
        self.opts.touch = touch;
        self.ran = ran;
        if let Ok(o) = &r {
            self.makefiles_done.push((name.to_string(), *o));
        }
        r
    }

    fn fill_mentioned(&self, walk: &mut Walk) {
        walk.mentioned.extend(self.rules.special_mentions.iter().cloned());
        for (n, t) in &self.rules.targets {
            walk.mentioned.insert(n.clone());
            walk.mentioned.extend(t.prereqs.iter().cloned());
            walk.mentioned.extend(t.order_only.iter().cloned());
            for d in &t.dc {
                walk.mentioned.extend(d.prereqs.iter().chain(d.order_only.iter()).cloned());
            }
        }
    }

    /// `.NOTINTERMEDIATE` clashes, reported once the makefiles are read.
    pub fn check_not_intermediate(&mut self) -> R<()> {
        // A bare `.SECONDARY` / `.NOTINTERMEDIATE` means "all files" only when no other line of that
        // special target names files.
        if !self.rules.secondary.is_empty() {
            self.rules.secondary_all = false;
        }
        if !self.rules.notintermediate.is_empty() {
            self.rules.notintermediate_all = false;
        }
        if self.rules.notintermediate_all && self.rules.secondary_all {
            return Err(messages::not_intermediate_secondary(&self.label()));
        }
        for (list, what) in [(&self.rules.intermediate_order, ".INTERMEDIATE"), (&self.rules.secondary_order, ".SECONDARY")] {
            if let Some(f) = list.iter().find(|f| self.rules.notintermediate.contains(*f)) {
                return Err(messages::both_not_intermediate(&self.label(), f, what));
            }
        }
        Ok(())
    }

    /// Update every goal in turn. Returns the exit status.
    pub fn update_goals(&mut self, goals: &[String]) -> R<i32> {
        let mut walk = Walk::default();
        self.fill_mentioned(&mut walk);
        let mut status = 0;
        let mut question_hit = false;
        for (n, o) in &self.makefiles_done {
            if !o.failed {
                walk.done.insert(n.clone(), *o);
            }
        }
        let mut goals: Vec<String> = goals.to_vec();
        if let (Some(mode), false) = (self.opts.shuffle.clone(), self.rules.notparallel_all) {
            shuffle_slice(&mut goals, &mode, "");
        }
        for g in &goals {
            let before = self.ran;
            let seen = walk.done.contains_key(g);
            let o = match self.update(&mut walk, g, None) {
                Ok(o) => o,
                // `-q` found a recipe that would run: the remaining goals are still examined.
                Err(f) if f.0.is_empty() && self.questioning() => {
                    for n in std::mem::take(&mut walk.stack) {
                        walk.done.insert(n, Outcome { remade: true, ..Outcome::default() });
                    }
                    question_hit = true;
                    continue;
                }
                Err(f) => {
                    // A failed build still removes the intermediate files it made, after the error message.
                    self.flush();
                    self.err(&f.0);
                    self.remove_intermediates(&mut walk);
                    return Ok(2);
                }
            };
            let shown = walk.path_of(g);
            if o.failed {
                status = 2;
                // Already reported when an earlier goal reached it; never said under -n and -q.
                if !o.own_failure && !seen && !self.opts.dry_run && !self.opts.question {
                    self.err(&messages::not_remade(&self.label(), g));
                }
            } else if self.ran == before {
                let t = self.rules.get(g);
                let has_cmds = t.is_some_and(|t| t.has_recipe || t.dc.iter().any(|d| !d.recipe.is_empty())) || walk.implicit.contains(g)
                    || (t.is_none() && self.rules.get(".DEFAULT").is_some_and(|d| d.has_recipe));
                let msg = if has_cmds && !self.rules.phony.contains(g) {
                    messages::up_to_date(&self.label(), &shown)
                } else {
                    messages::nothing_to_be_done(&self.label(), &shown)
                };
                if !self.opts.silent && !self.rules.silent_all && !self.opts.question {
                    self.out(&msg);
                }
            }
        }
        self.remove_intermediates(&mut walk);
        if self.questioning() && status == 0 && (self.ran > 0 || question_hit) {
            status = 1;
        }
        self.skew_final();
        Ok(status)
    }

    fn remove_intermediates(&mut self, walk: &mut Walk) {
        let made = if self.questioning() || self.opts.touch { Vec::new() } else { std::mem::take(&mut walk.intermediates) };
        let gone: Vec<String> = made
            .into_iter()
            .filter(|f| {
                !self.rules.precious.contains(f)
                    && (self.opts.dry_run || std::path::Path::new(f).exists())
            })
            .collect();
        if !gone.is_empty() {
            if !self.opts.silent {
                self.out(&format!("rm {}", gone.join(" ")));
            }
            if !self.opts.dry_run {
                for f in &gone {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
    }

    fn update(&mut self, walk: &mut Walk, name: &str, needed_by: Option<&str>) -> R<Outcome> {
        let mark = self.scope.len();
        self.scope_depth += 1;
        let depth = self.scope_depth;
        let mut add: Vec<(crate::rules::TVar, usize)> = Vec::new();
        for (pat, tv) in &self.rules.pattern_vars {
            if crate::expand::pat_stem(pat, name).is_some() {
                add.push((tv.clone(), depth));
            }
        }
        if let Some(t) = self.rules.get(name) {
            add.extend(t.vars.iter().cloned().map(|v| (v, depth)));
        }
        self.scope.extend(add);
        let r = self.update_inner(walk, name, needed_by);
        self.scope.truncate(mark);
        self.scope_depth -= 1;
        r
    }

    fn update_inner(&mut self, walk: &mut Walk, name: &str, needed_by: Option<&str>) -> R<Outcome> {
        if let Some(o) = walk.done.get(name) {
            return Ok(*o);
        }
        if let Some(parent) = walk.stack.last() {
            if walk.stack.iter().any(|s| s == name) {
                let show = |n: &str| walk.disp.get(n).cloned().unwrap_or_else(|| n.to_string());
                self.err(&messages::circular(&self.label(), &show(parent), &show(name)));
                return Ok(Outcome { dropped: true, ..Outcome::default() });
            }
        }
        if self.is_old(name) && !self.is_new(name) {
            let o = Outcome::default();
            walk.done.insert(name.to_string(), o);
            return Ok(o);
        }
        let orig_name = name;
        let mut own_mtime = self.mt(name);
        let mut real_before = mtime(name);
        let phony = self.rules.phony.contains(name);
        // Directory search: a target missing here may live in a `VPATH` / `vpath` directory.
        let mut found: Option<String> = None;
        let mut in_place = false;
        if own_mtime.is_none() && !phony {
            found = self.vpath_search(name)?;
            if let Some(p) = &found {
                // A found path that `GPATH` or the makefile names is the file's name from now on.
                walk.cur.insert(name.to_string(), p.clone());
                in_place = walk.mentioned.contains(&crate::reader::norm_name(p)) || self.is_new(p.as_str()) || self.in_gpath(p)?;
                if in_place {
                    walk.disp.insert(name.to_string(), p.clone());
                }
                // Its own time is the real one: `-W` and `-o` only change how others see the file.
                own_mtime = mtime(p);
                if self.is_old(p.as_str()) && !self.is_new(p.as_str()) {
                    let o = Outcome::default();
                    walk.found.insert(name.to_string(), p.clone());
                    walk.done.insert(name.to_string(), o);
                    return Ok(o);
                }
            }
        }
        let shown_name = found.clone().filter(|_| in_place).unwrap_or_else(|| name.to_string());
        if self.rules.get(name).is_some_and(|t| !t.dc.is_empty()) {
            let o = self.update_double(walk, name, found.as_deref())?;
            walk.done.insert(name.to_string(), o);
            return Ok(o);
        }
        let mut explicit = self.rules.get(name).cloned();
        // A found path the makefile also names as a target is the same file: the rules merge, the recipe
        // of the found path wins, its prerequisites come first.
        if let Some(p) = found.as_deref().filter(|p| walk.mentioned.contains(&crate::reader::norm_name(p))) {
            if let Some(r2) = self.rules.get(&crate::reader::norm_name(p)).cloned() {
                let mut m = r2.clone();
                if let Some(t) = explicit.take() {
                    if t.has_recipe && r2.has_recipe {
                        let loc = t.recipe.first().map(|l| l.loc.clone()).or(t.recipe_loc.clone());
                        if let Some(loc) = loc {
                            self.err(&format!("{loc}: Recipe was specified for file '{name}' at {loc},"));
                            self.err(&format!("{loc}: but '{name}' is now considered the same file as '{p}'."));
                            self.err(&format!("{loc}: Recipe for '{name}' will be ignored in favor of the one for '{p}'."));
                        }
                    }
                    m.prereqs.extend(t.prereqs.iter().cloned());
                    m.order_only.extend(t.order_only.iter().cloned());
                    m.lines.extend(t.lines.iter().cloned());
                    if !r2.has_recipe {
                        m.recipe = t.recipe.clone();
                        m.has_recipe = t.has_recipe;
                        m.recipe_loc = t.recipe_loc.clone();
                    }
                    m.vars.extend(t.vars.iter().cloned());
                }
                explicit = Some(m);
            }
        }
        if self.rules.second_expansion {
            if let Some(t) = explicit.as_mut() {
                self.second_expand(name, t, 0)?;
            }
        }
        let has_recipe = explicit.as_ref().is_some_and(|r| r.has_recipe);
        let mut chosen = None;
        if !has_recipe && !phony && !((explicit.is_some() || own_mtime.is_none()) && walk.no_implicit.contains(name)) {
            chosen = self.find_implicit(walk, &shown_name, 0, &mut Vec::new());
            if let Some(c) = &chosen {
                for _ in 0..c.dropped {
                    let m = messages::circular(&self.label(), &shown_name, &shown_name);
                    self.err(&m);
                }
            }
        }
        let mut n_impl = 0usize;
        // Other targets of the chosen pattern rule: its recipe makes them too.
        let mut pat_sibs: Vec<String> = Vec::new();
        let mut impl_targets: Vec<String> = Vec::new();
        if let Some(c) = &chosen {
            let pr = &self.rules.patterns[c.rule];
            impl_targets = pr.targets.clone();
            if pr.targets.len() > 1 && pr.suffix.is_none() {
                for tp in &pr.targets {
                    let n = tp.replacen('%', &c.stem, 1);
                    let own = self.rules.get(&n).is_some_and(|t| t.has_recipe);
                    if n != name && !own {
                        pat_sibs.push(n);
                    }
                }
            }
        }
        let rule = match (explicit, chosen) {
            (None, None) if !phony => {
                // A missing file named in `.INTERMEDIATE` or `.SECONDARY` needs no rule while its target exists.
                let named = self.rules.intermediate.contains(name) || self.rules.secondary.contains(name) || self.rules.secondary_all;
                let parent_exists = needed_by.is_some_and(|n| self.mt(walk.cur.get(n).map_or(n, |p| p.as_str())).is_some());
                if named && own_mtime.is_none() && parent_exists && !self.opts.always_make {
                    let o = Outcome::default();
                    walk.done.insert(name.to_string(), o);
                    return Ok(o);
                }
                let o = self.update_without_rule(name, needed_by, own_mtime)?;
                if let (Some(p), false) = (&found, o.failed) {
                    walk.found.insert(name.to_string(), p.clone());
                }
                walk.done.insert(name.to_string(), o);
                return Ok(o);
            }
            (e, None) => e.unwrap_or_default(),
            (e, Some(c)) => {
                let mut t = e.unwrap_or_default();
                let pr = &self.rules.patterns[c.rule];
                n_impl = c.prereqs.len();
                if pr.terminal {
                    walk.no_implicit.extend(c.prereqs.iter().chain(c.order.iter()).cloned());
                }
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
                t
            }
        };
        let mut rule = rule;
        // A group counts as being as old as its oldest member, and as missing when one member is.
        let mut group_mt = own_mtime;
        if rule.has_recipe && !phony {
            if let Some(g) = self.rules.get(orig_name).and_then(|t| t.group) {
                for m in self.rules.groups[g].clone() {
                    if m == orig_name {
                        continue;
                    }
                    group_mt = match (group_mt, self.mt(&m)) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        _ => None,
                    };
                }
            }
        }
        // A missing intermediate (named in `.INTERMEDIATE` or `.SECONDARY`, or made by an implicit rule without
        // being mentioned) is not remade when its target is newer than its sources.
        // `.NOTINTERMEDIATE` (for everything, the file, or the pattern of the rule that makes it) wins.
        let not_inter = self.rules.notintermediate_all
            || self.rules.notintermediate.contains(name)
            || impl_targets.iter().any(|t| self.rules.notintermediate.contains(t));
        let secondary = (self.rules.secondary_all && !self.rules.notintermediate.contains(name)) || self.rules.secondary.contains(name);
        let named = self.rules.intermediate.contains(name);
        let implicit_inter = !not_inter && walk.implicit.contains(name) && !walk.mentioned.contains(name) && needed_by.is_some();
        let precious = self.rules.precious.contains(name);
        // Kept after the run: `.PRECIOUS` (also through the pattern of its rule) and `.NOTINTERMEDIATE`.
        let keep = not_inter || precious || impl_targets.iter().any(|t| self.rules.precious.contains(t));
        if named || secondary || (implicit_inter && !precious) {
            let top = needed_by.is_none() && self.default_goal_run && walk.stack.is_empty();
            let listed = own_mtime.is_none() && ((needed_by.is_some() && (named || implicit_inter)) || (top && named)) && !secondary && !keep;
            if listed {
                walk.intermediates.push(name.to_string());
            }
            let real_parent = needed_by.and_then(|n| self.mt(walk.cur.get(n).map_or(n, |p| p.as_str())));
            let parent_mt = real_parent.or_else(|| needed_by.and_then(|n| walk.inherit.get(n).copied()));
            // Below a missing intermediate the file that needs it all the way up is what counts, even for a file that exists.
            let judged = own_mtime.is_none() || ((named || self.rules.secondary.contains(name)) && real_parent.is_none() && parent_mt.is_some());
            if let (true, Some(pm), false) = (judged, parent_mt, self.opts.always_make) {
                let mut stale = false;
                walk.stack.push(name.to_string());
                walk.inherit.insert(name.to_string(), pm);
                let prereqs = rule.prereqs.clone();
                for p in &prereqs {
                    // A prerequisite that is missing and cannot be made does not make the intermediate stale.
                    if self.mt(p).is_none()
                        && self.rules.get(p).is_none()
                        && !self.rules.phony.contains(p)
                        && !self.exists_or_found(p)
                        && self.find_implicit(walk, p, 0, &mut Vec::new()).is_none()
                    {
                        continue;
                    }
                    let o = self.update(walk, p, Some(&shown_name))?;
                    stale |= o.remade || o.failed || self.mt(&walk.path_of(p)).is_some_and(|m| m > pm);
                }
                walk.stack.pop();
                walk.inherit.remove(name);
                if !stale {
                    if listed {
                        walk.intermediates.retain(|f| f != name);
                    }
                    let o = Outcome::default();
                    walk.done.insert(name.to_string(), o);
                    return Ok(o);
                }
            }
        }
        let extra_from = rule.prereqs.len();
        let (early, late) = self.extra_prereqs(name)?;
        rule.prereqs.extend(early);
        walk.stack.push(name.to_string());
        let mut failed = false;
        let mut any_remade = false;
        let mut extra_newer = false;
        let exists_before = group_mt.is_some();
        // Explicit prerequisites are brought up to date before the implicit rule's, but the lists
        // `$^` and `$?` keep the implicit ones first.
        let mut visit = self.visit_order(name, rule.prereqs.len(), n_impl, rule.order_only.len(), &rule.oo_at, true);
        // Prerequisites named by .INTERMEDIATE or .SECONDARY are brought up to date after all the others.
        if self.opts.shuffle.is_none() {
            let late = |me: &Self, p: &String| me.rules.intermediate.contains(p) || me.rules.secondary.contains(p);
            let (early, later): (Vec<_>, Vec<_>) = visit.into_iter().partition(|&(o, i)| o || !late(self, &rule.prereqs[i]));
            visit = early;
            visit.extend(later);
        }
        let (mut normal_i, mut newer_i): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut order_i: Vec<usize> = Vec::new();
        for (is_order, i) in visit {
            if is_order {
                let resolved = self.resolve_lib(&rule.order_only[i])?;
                rule.order_only[i] = resolved;
                let p = &rule.order_only[i];
                let o = self.update(walk, p, Some(&shown_name))?;
                if !o.dropped {
                    rule.order_only[i] = walk.path_of(&rule.order_only[i]);
                    order_i.push(i);
                    failed |= o.failed;
                }
                continue;
            }
            let resolved = self.resolve_lib(&rule.prereqs[i])?;
            rule.prereqs[i] = resolved;
            let p = &rule.prereqs[i];
            let o = self.update(walk, p, Some(&shown_name))?;
            if o.dropped {
                continue;
            }
            rule.prereqs[i] = walk.path_of(&rule.prereqs[i]);
            let p = &rule.prereqs[i];
            failed |= o.failed;
            any_remade |= o.remade;
            let newer_file = match (self.mt(p), group_mt) {
                (Some(pm), Some(tm)) => pm > tm,
                _ => false,
            };
            if i >= extra_from {
                // `.EXTRA_PREREQS`: they trigger a rebuild but stay out of the automatic variables.
                extra_newer |= newer_file;
                continue;
            }
            normal_i.push(i);
            if (o.remade && !self.is_new(orig_name)) || !exists_before || newer_file || phony || self.opts.always_make {
                newer_i.push(i);
            }
        }
        normal_i.sort_unstable();
        newer_i.sort_unstable();
        order_i.sort_unstable();
        let normal: Vec<String> = normal_i.iter().map(|&i| rule.prereqs[i].clone()).collect();
        let newer: Vec<String> = newer_i.iter().map(|&i| rule.prereqs[i].clone()).collect();
        let mut order: Vec<String> = order_i.iter().map(|&i| rule.order_only[i].clone()).collect();
        for p in &late {
            let o = self.update(walk, p, Some(&shown_name))?;
            if o.dropped {
                continue;
            }
            let p = &walk.path_of(p);
            failed |= o.failed;
            any_remade |= o.remade;
            extra_newer |= matches!((self.mt(p), group_mt), (Some(pm), Some(tm)) if pm > tm);
        }
        walk.stack.pop();
        // An order-only prerequisite that is also a normal one counts as normal.
        order.retain(|p| !normal.contains(p));
        // `&:` group: the other members are checked as well, and their prerequisites brought up to date.
        let mut group_needs = false;
        let mut siblings: Vec<String> = Vec::new();
        if rule.has_recipe && !phony {
            if let Some(g) = self.rules.get(orig_name).and_then(|t| t.group) {
                for m in self.rules.groups[g].clone() {
                    if m == orig_name {
                        continue;
                    }
                    siblings.push(m.clone());
                    if let Some(o) = walk.done.get(&m) {
                        // Made through another group in this run: that counts as a prerequisite remade.
                        group_needs |= o.remade && !o.failed;
                        continue;
                    }
                    let mt_m = self.mt(&m);
                    group_needs |= mt_m.is_none();
                    let t = self.rules.get(&m).cloned().unwrap_or_default();
                    walk.stack.push(m.clone());
                    for (is_order, p) in t.prereqs.iter().map(|p| (false, p)).chain(t.order_only.iter().map(|p| (true, p))) {
                        let o = self.update(walk, p, Some(&shown_name))?;
                        if o.dropped {
                            continue;
                        }
                        failed |= o.failed;
                        if !is_order {
                            let newer_file = matches!((self.mt(&walk.path_of(p)), mt_m), (Some(pm), Some(tm)) if pm > tm);
                            group_needs |= newer_file || (o.remade && !self.is_new(&m));
                        }
                    }
                    walk.stack.pop();
                }
            }
        }
        let mut outcome = Outcome { failed, ..Outcome::default() };
        if !failed {
            let needs = (phony && !self.is_new(orig_name)) || !exists_before || (any_remade && !self.is_new(orig_name)) || extra_newer || !newer.is_empty() || self.opts.always_make || group_needs;
            // An out-of-date target found by directory search is rebuilt where the makefile names it,
            // unless the directory is in `GPATH`.
            let mut target = name.to_string();
            if needs {
                if let Some(p) = &found {
                    if in_place {
                        target = p.clone();
                        real_before = mtime(p);
                    } else {
                        found = None;
                    }
                }
            }
            let name = target.as_str();
            if needs {
                // `-t` only touches: each member is then handled (and touched) on its own.
                if self.opts.touch {
                    siblings.clear();
                } else {
                    siblings.extend(pat_sibs.iter().cloned());
                }
                outcome.remade = true;
                let parent_missing = needed_by.is_some_and(|n| {
                    walk.stack.first().map(String::as_str) != Some(n)
                        && (walk.inherit.contains_key(n)
                        || walk.intermediates.iter().any(|f| f == n)
                        || ((self.rules.secondary.contains(n) || self.rules.intermediate.contains(n)) && self.mt(walk.cur.get(n).map_or(n, |p| p.as_str())).is_none()))
                });
                if named && own_mtime.is_some() && parent_missing && walk.implicit.contains(name) && !secondary && !keep && !phony {
                    walk.intermediates.push(name.to_string());
                }
                self.touch_skipped = 0;
                self.set_trace_reason(phony, exists_before, &newer);
                let sib_before: Vec<Option<SystemTime>> = siblings.iter().map(|m| mtime(m)).collect();
                let ran = self.run_recipe(name, &rule.recipe, &normal, &newer, &order, rule.stem.as_deref());
                if ran.is_ok() {
                    // A grouped pattern recipe that left a peer missing is reported (last peer first).
                    if !self.opts.dry_run && !self.opts.touch && !self.questioning() && mtime(name).is_some() {
                        if let Some(first) = rule.recipe.first() {
                            for m in pat_sibs.iter().rev() {
                                if mtime(m).is_none() {
                                    self.err(&format!("{}: warning: pattern recipe did not update peer target '{m}'.", first.loc));
                                }
                            }
                        }
                    }
                    if self.opts.touch && !phony && rule.has_recipe && (rule.recipe.is_empty() || self.touch_skipped > 0) {
                        self.touch_file(name);
                    }
                    // A member of the group named by .INTERMEDIATE that this recipe created goes away with the others.
                    for (m, before) in siblings.iter().zip(&sib_before) {
                        let (inter, kept) = (self.rules.intermediate.contains(m), self.rules.secondary.contains(m) || self.rules.precious.contains(m) || self.rules.notintermediate_all || self.rules.notintermediate.contains(m));
                        if inter && !kept && mtime(m).is_some() && mtime(m) != *before && !walk.intermediates.contains(m) {
                            walk.intermediates.push(m.clone());
                        }
                    }
                    // Like GNU make, a target counts as changed only when its modification time moved.
                    self.new_files.remove(name);
                    let after = mtime(name);
                    outcome.remade = phony || after.is_none() || after != real_before || (self.opts.dry_run && rule.has_recipe);
                }
                if let Err(e) = ran {
                    let mut deleted = if matches!(e, RecipeError::Failed(_)) { self.delete_on_error(name, own_mtime) } else { None };
                    if matches!(e, RecipeError::Failed(_)) {
                        for (m, before) in siblings.iter().zip(&sib_before) {
                            if let Some(d) = self.delete_on_error(m, *before) {
                                let d = d.replacen("*** ", &format!("*** [{name}] "), 1);
                                deleted = Some(match deleted {
                                    Some(prev) => format!("{prev}\n{d}"),
                                    None => d,
                                });
                            }
                        }
                    }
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
                        if matches!(e, RecipeError::Question) {
                            walk.done.insert(orig_name.to_string(), Outcome { remade: true, ..Outcome::default() });
                        }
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
        if let (Some(p), false) = (found, outcome.failed) {
            walk.found.insert(orig_name.to_string(), p);
        }
        for m in siblings {
            walk.done.entry(m).or_insert(outcome);
        }
        walk.done.insert(orig_name.to_string(), outcome);
        Ok(outcome)
    }

    /// Directories listed in the variable `var` (colons or blanks), as written.
    fn path_var(&mut self, var: &str) -> R<Vec<String>> {
        let v = self.lookup(var)?;
        Ok(v.split(|c: char| c == ':' || c.is_ascii_whitespace()).filter(|d| !d.is_empty()).map(String::from).collect())
    }

    /// Directory search (manual 4.5): the path of `name` in the directories of the matching `vpath`
    /// directives, then `VPATH`, when the file is not in the current directory.
    fn vpath_search(&mut self, name: &str) -> R<Option<String>> {
        let mut n = name;
        while let Some(r) = n.strip_prefix("./") {
            n = r.trim_start_matches('/');
        }
        if n.is_empty() || n.starts_with('/') || n.ends_with('/') {
            return Ok(None);
        }
        let mut dirs: Vec<String> = Vec::new();
        for (pat, ds) in &self.rules.vpaths {
            if vpath_match(pat, n) {
                dirs.extend(ds.iter().cloned());
            }
        }
        dirs.extend(self.path_var("VPATH")?);
        for d in dirs.into_iter().filter(|d| !d.ends_with("//")) {
            let p = join_dir(&d, n);
            if mtime(&p).is_some() {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }

    /// The file `name` exists, here or through directory search.
    fn exists_or_found(&mut self, name: &str) -> bool {
        mtime(name).is_some() || self.is_new(name) || self.is_old(name) || self.vpath_search(name).ok().flatten().is_some()
    }

    /// An out-of-date target found in a directory listed in `GPATH` is rebuilt there (manual 4.5.3).
    fn in_gpath(&mut self, path: &str) -> R<bool> {
        let Some(p) = path.rfind('/') else { return Ok(false) };
        let dir = path[..p].trim_end_matches('/');
        Ok(self.path_var("GPATH")?.iter().any(|g| g.trim_end_matches('/') == dir))
    }

    /// A `-lNAME` prerequisite names the library file found through `.LIBPATTERNS` (manual 4.5.6): the current
    /// directory, the matching `vpath` directories, the `VPATH` directories, then `/lib`, `/usr/lib` and
    /// `/usr/local/lib`; the first directory holding a match wins. Without a match the word is left alone.
    fn resolve_lib(&mut self, word: &str) -> R<String> {
        let Some(lib) = word.strip_prefix("-l").filter(|l| !l.is_empty()) else { return Ok(word.to_string()) };
        let patterns = self.lookup(".LIBPATTERNS")?;
        let mut files: Vec<String> = Vec::new();
        for p in words(&patterns) {
            if p.contains('%') {
                files.push(p.replacen('%', lib, 1));
            } else {
                self.err(&format!("{}: .LIBPATTERNS element '{p}' is not a pattern", self.label()));
            }
        }
        let exists = |p: &str| std::path::Path::new(p).exists();
        // The current directory first, then each `vpath` directive that matches a candidate, then `VPATH`.
        if let Some(f) = files.iter().find(|f| exists(f)) {
            return Ok(f.clone());
        }
        let mut places: Vec<(String, Vec<String>)> = Vec::new();
        for (pat, ds) in &self.rules.vpaths {
            let fs: Vec<String> = files.iter().filter(|f| vpath_match(pat, f)).cloned().collect();
            if !fs.is_empty() {
                places.extend(ds.iter().map(|d| (d.clone(), fs.clone())));
            }
        }
        for d in self.path_var("VPATH")? {
            places.push((d, files.clone()));
        }
        for d in ["/lib", "/usr/lib", "/usr/local/lib"] {
            places.push((d.to_string(), files.clone()));
        }
        for (d, fs) in places {
            for f in fs {
                let p = join_dir(&d, &f);
                if exists(&p) {
                    return Ok(p);
                }
            }
        }
        Ok(word.to_string())
    }

    /// The words of `.EXTRA_PREREQS` for `name`, minus `name` itself: (global ones, which join the explicit
    /// prerequisites; target-specific ones, which come last). Inherited and pattern-specific values do not count.
    fn extra_prereqs(&mut self, name: &str) -> R<(Vec<String>, Vec<String>)> {
        let own: Vec<crate::rules::TVar> = self
            .rules
            .get(name)
            .map(|t| t.vars.iter().filter(|v| v.name.trim() == ".EXTRA_PREREQS").cloned().collect())
            .unwrap_or_default();
        // A target named in the list gets no extra prerequisites at all (observed: avoids cycles).
        let clean = |v: String| -> Vec<String> {
            let ws = words(&v);
            if ws.contains(&name) { Vec::new() } else { ws.into_iter().map(String::from).collect() }
        };
        if own.is_empty() {
            if self.vars.get(".EXTRA_PREREQS").is_none_or(|v| v.value.trim().is_empty()) {
                return Ok((Vec::new(), Vec::new()));
            }
            let v = self.lookup(".EXTRA_PREREQS")?;
            return Ok((clean(v), Vec::new()));
        }
        let saved = self.vars.get(".EXTRA_PREREQS").cloned();
        let mut result = Ok(String::new());
        for tv in own {
            let origin = if tv.overriding { Origin::Override } else { Origin::File };
            if let Err(e) = self.assign(&tv.name, tv.op, &tv.rhs, origin) {
                result = Err(e);
                break;
            }
            result = self.lookup(".EXTRA_PREREQS");
        }
        self.restore(".EXTRA_PREREQS", saved);
        Ok((Vec::new(), clean(result?)))
    }

    /// Second expansion of prerequisite lists (manual 3.9), within the automatic variables `$@` and `$*`.
    /// The first `skip` normal prerequisites (from an implicit rule) were already expanded.
    /// Second expansion sees the target-specific variables of the target being updated.
    fn second_expand(&mut self, name: &str, rule: &mut crate::rules::Target, skip: usize) -> R<()> {
        if self.scope.is_empty() {
            return self.second_expand_scoped(name, rule, skip);
        }
        let saved = self.apply_scope()?;
        let r = self.second_expand_scoped(name, rule, skip);
        for (n, v) in saved.into_iter().rev() {
            self.restore(&n, v);
        }
        r
    }

    fn second_expand_scoped(&mut self, name: &str, rule: &mut crate::rules::Target, skip: usize) -> R<()> {
        let n_norm: usize = rule.lines.iter().map(|l| l.normal.len()).sum();
        let n_ord: usize = rule.lines.iter().map(|l| l.order.len()).sum();
        let consistent = !rule.lines.is_empty()
            && skip + n_norm == rule.prereqs.len()
            && n_ord <= rule.order_only.len()
            && rule.oo_at.len() == rule.order_only.len();
        if consistent {
            self.second_expand_lines(name, rule, skip, rule.order_only.len() - n_ord)
        } else {
            self.second_expand_flat(name, rule, skip)
        }
    }

    /// The prerequisites of the explicit rules of `name`, second-expanded (what `$<`, `$^`, `$+` and `$|` hold
    /// for the implicit rule that expands next).
    fn explicit_expanded(&mut self, name: &str) -> (Vec<String>, Vec<String>) {
        let Some(mut t) = self.rules.get(name).cloned() else { return (Vec::new(), Vec::new()) };
        if self.second_expand(name, &mut t, 0).is_err() {
            return (Vec::new(), Vec::new());
        }
        (t.prereqs, t.order_only)
    }

    /// Second expansion of the prerequisites of an implicit rule for `name` (manual 3.9): within the stem and the
    /// prerequisites of the explicit rules, then `%` becomes the stem and the directory is put in front of the
    /// words that had one.
    fn expand_pattern_deps(
        &mut self,
        name: &str,
        stem: &str,
        plain: &str,
        prefix: &str,
        rule: &crate::rules::PatRule,
        acc: &(Vec<String>, Vec<String>),
    ) -> Option<(Vec<String>, Vec<String>)> {
        let uniq = |v: &[String]| {
            let mut seen: Vec<&String> = Vec::new();
            for w in v {
                if !seen.contains(&w) {
                    seen.push(w);
                }
            }
            seen.into_iter().cloned().collect::<Vec<_>>().join(" ")
        };
        for k in ["?", "%"] {
            self.auto.insert(k.into(), String::new());
        }
        self.auto.insert("@".into(), name.to_string());
        self.auto.insert("*".into(), stem.to_string());
        self.auto.insert("<".into(), acc.0.first().cloned().unwrap_or_default());
        self.auto.insert("^".into(), uniq(&acc.0));
        self.auto.insert("+".into(), acc.0.join(" "));
        self.auto.insert("|".into(), uniq(&acc.1));
        let r = self.expand_list(&rule.prereqs, rule.order_only.is_empty()).and_then(|(n, mut spill)| {
            let (o, _) = self.expand_list(&rule.order_only, false)?;
            spill.extend(o);
            Ok((n, spill))
        });
        self.auto.clear();
        let sub = |w: String| if w.contains('%') { format!("{prefix}{}", w.replacen('%', plain, 1)) } else { w };
        let (n, o) = r.ok()?;
        Some((n.into_iter().map(sub).collect(), o.into_iter().map(sub).collect()))
    }

    /// Expand a list word by word; `$|` is the "order-only" split point only when `split` is set.
    fn expand_list(&mut self, list: &[String], split: bool) -> R<(Vec<String>, Vec<String>)> {
        let (mut normal, mut spill) = (Vec::new(), Vec::new());
        let mut after_bar = false;
        for w in list {
            let words: Vec<String> = if w.contains('$') {
                let e = self.expand(w)?;
                crate::expand::words(&e).into_iter().map(crate::reader::norm_name).collect()
            } else {
                vec![w.clone()]
            };
            for x in words {
                if split && x == "|" && w.contains('$') {
                    after_bar = true;
                } else if after_bar {
                    spill.push(x);
                } else {
                    normal.push(x);
                }
            }
        }
        Ok((normal, spill))
    }

    /// Second expansion rule line by line (manual 3.9): the line with the recipe goes first, then the others in
    /// makefile order, and `$<`, `$^`, `$+`, `$|` hold what the lines already expanded produced.
    fn second_expand_lines(&mut self, name: &str, rule: &mut crate::rules::Target, skip: usize, skip_o: usize) -> R<()> {
        let default_stem = rule.stem.clone().unwrap_or_else(|| explicit_stem(&self.rules.suffixes, name));
        let rid = rule.recipe_rule;
        let lines = std::mem::take(&mut rule.lines);
        let first = lines.iter().filter(|l| rid != 0 && l.id == rid);
        let ordered: Vec<&crate::rules::DepLine> = first.chain(lines.iter().filter(|l| rid == 0 || l.id != rid)).collect();
        let mut new_n: Vec<String> = rule.prereqs[..skip].to_vec();
        let mut new_o: Vec<String> = rule.order_only[..skip_o].to_vec();
        let mut new_at: Vec<usize> = rule.oo_at[..skip_o].to_vec();
        let (mut acc_n, mut acc_o): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        let mut result = Ok(());
        for l in ordered {
            let has = |v: &[String]| v.iter().any(|w| w.contains('$'));
            let (ln, lo) = if l.deferred && (has(&l.normal) || has(&l.order)) {
                let uniq = |v: &[String]| {
                    let mut seen: Vec<&String> = Vec::new();
                    for w in v {
                        if !seen.contains(&w) {
                            seen.push(w);
                        }
                    }
                    seen.into_iter().cloned().collect::<Vec<_>>().join(" ")
                };
                for k in ["?", "%"] {
                    self.auto.insert(k.into(), String::new());
                }
                self.auto.insert("@".into(), name.to_string());
                self.auto.insert("*".into(), l.stem.clone().unwrap_or_else(|| default_stem.clone()));
                self.auto.insert("<".into(), acc_n.first().cloned().unwrap_or_default());
                self.auto.insert("^".into(), uniq(&acc_n));
                self.auto.insert("+".into(), acc_n.join(" "));
                self.auto.insert("|".into(), uniq(&acc_o));
                let r = self.expand_list(&l.normal, l.order.is_empty()).and_then(|(n, mut spill)| {
                    let (o, _) = self.expand_list(&l.order, false)?;
                    spill.extend(o);
                    Ok((n, spill))
                });
                match r {
                    Ok(v) => v,
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            } else {
                (l.normal.clone(), l.order.clone())
            };
            new_n.extend(ln.iter().cloned());
            acc_n.extend(ln);
            for o in lo {
                new_o.push(o.clone());
                new_at.push(new_n.len());
                acc_o.push(o);
            }
        }
        self.auto.clear();
        rule.lines = lines;
        if result.is_ok() {
            rule.prereqs = new_n;
            rule.order_only = new_o;
            rule.oo_at = new_at;
        }
        result
    }

    fn second_expand_flat(&mut self, name: &str, rule: &mut crate::rules::Target, skip: usize) -> R<()> {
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
        // Expand each word of a list; `starts[k]` is where the output of word `k` begins, and the words after
        // a `|` of an expanded prerequisite are returned apart: they are order-only.
        let pass = |this: &mut Self, list: &[String], from: usize, split: bool| -> R<(Vec<String>, Vec<usize>, Vec<String>)> {
            let from = from.min(list.len());
            let mut out: Vec<String> = list[..from].to_vec();
            let mut starts: Vec<usize> = (0..from).collect();
            let mut spill: Vec<String> = Vec::new();
            let mut after_bar = false;
            for w in &list[from..] {
                starts.push(out.len());
                let words = if w.contains('$') {
                    let e = this.expand(w)?;
                    crate::expand::words(&e).into_iter().map(crate::reader::norm_name).collect()
                } else {
                    vec![w.clone()]
                };
                for x in words {
                    if split && x == "|" && w.contains('$') {
                        after_bar = true;
                    } else if after_bar {
                        spill.push(x);
                    } else {
                        out.push(x);
                    }
                }
            }
            starts.push(out.len());
            Ok((out, starts, spill))
        };
        let valid = rule.oo_at.len() == rule.order_only.len();
        let old_at = if valid { rule.oo_at.clone() } else { vec![rule.prereqs.len(); rule.order_only.len()] };
        match pass(self, &rule.prereqs, skip, true) {
            Ok((v, starts, spill)) => {
                rule.oo_at = old_at.iter().map(|&a| starts[a.min(starts.len() - 1)]).collect();
                rule.prereqs = v;
                rule.order_only.extend(spill.iter().cloned());
                rule.oo_at.extend(std::iter::repeat_n(rule.prereqs.len(), spill.len()));
            }
            Err(e) => result = Err(e),
        }
        if result.is_ok() {
            match pass(self, &rule.order_only, 0, false) {
                Ok((v, starts, _)) => {
                    let at = rule.oo_at.clone();
                    let mut new_at = Vec::with_capacity(v.len());
                    for (k, a) in at.iter().enumerate() {
                        new_at.extend(std::iter::repeat_n(*a, starts[k + 1] - starts[k]));
                    }
                    rule.order_only = v;
                    rule.oo_at = new_at;
                }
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
    fn update_double(&mut self, walk: &mut Walk, name: &str, found: Option<&str>) -> R<Outcome> {
        let phony = self.rules.phony.contains(name);
        let rules = self.rules.get(name).map(|t| t.dc.clone()).unwrap_or_default();
        let mut outcome = Outcome::default();
        walk.stack.push(name.to_string());
        let in_place = match found {
            Some(p) => walk.mentioned.contains(&crate::reader::norm_name(p)) || self.is_new(p) || self.in_gpath(p)?,
            None => false,
        };
        let shown = found.filter(|_| in_place).unwrap_or(name);
        if let Some(p) = found.filter(|_| in_place) {
            walk.disp.insert(name.to_string(), p.to_string());
        }
        let own = found.map_or_else(|| self.mt(name), |p| self.mt(p));
        let (early, late) = self.extra_prereqs(name)?;
        let mut extra_failed = false;
        for p in early.iter().chain(late.iter()) {
            let o = self.update(walk, p, Some(shown))?;
            extra_failed |= o.failed;
        }
        let mut member_mt: HashMap<String, Option<SystemTime>> = HashMap::new();
        // Under `--shuffle` only the prerequisites of the first of several `::` rules are reordered.
        for (rule_no, mut r) in rules.into_iter().enumerate() {
            // A rule without a recipe searches the implicit rules on its own.
            let mut stem: Option<String> = None;
            if r.recipe.is_empty() && !phony && !walk.no_implicit.contains(name) {
                let shown_name = name.to_string();
                if let Some(c) = self.find_implicit(walk, &shown_name, 0, &mut Vec::new()) {
                    let pr = &self.rules.patterns[c.rule];
                    if pr.terminal {
                        walk.no_implicit.extend(c.prereqs.iter().chain(c.order.iter()).cloned());
                    }
                    r.recipe = pr.recipe.clone();
                    r.prereqs.extend(c.prereqs.iter().cloned());
                    r.order_only.extend(c.order.iter().cloned());
                    stem = Some(c.stem.clone());
                    walk.implicit.insert(name.to_string());
                }
            }
            if r.deferred {
                let at = r.prereqs.len();
                let line = crate::rules::DepLine { normal: r.prereqs.clone(), order: r.order_only.clone(), deferred: true, ..Default::default() };
                let mut t = crate::rules::Target {
                    prereqs: r.prereqs.clone(),
                    order_only: r.order_only.clone(),
                    oo_at: vec![at; r.order_only.len()],
                    lines: vec![line],
                    ..Default::default()
                };
                self.second_expand(name, &mut t, 0)?;
                r.prereqs = t.prereqs;
                r.order_only = t.order_only;
            }
            let (mut failed, mut any_remade) = (extra_failed, false);
            let mut group_needs = false;
            let (mut normal, mut newer, mut order) = (Vec::new(), Vec::new(), Vec::new());
            // Prerequisites are visited in `--shuffle` order but listed in declared order.
            let mut normal_i: Vec<(usize, String, bool)> = Vec::new();
            let mut order_i: Vec<(usize, String)> = Vec::new();
            for (is_order, i) in self.visit_order(name, r.prereqs.len(), 0, r.order_only.len(), &[], rule_no == 0) {
                if is_order {
                    let p = &r.order_only[i];
                    let o = self.update(walk, p, Some(shown))?;
                    if !o.dropped {
                        order_i.push((i, walk.path_of(p)));
                        failed |= o.failed;
                    }
                    continue;
                }
                let p = &r.prereqs[i];
                let o = self.update(walk, p, Some(shown))?;
                if o.dropped {
                    continue;
                }
                let p = &walk.path_of(p);
                failed |= o.failed;
                any_remade |= o.remade;
                let newer_file = matches!((self.mt(p), own), (Some(pm), Some(tm)) if pm > tm);
                normal_i.push((i, p.clone(), o.remade || own.is_none() || newer_file || phony || self.opts.always_make));
            }
            normal_i.sort_by_key(|e| e.0);
            order_i.sort_by_key(|e| e.0);
            for (_, p, is_newer) in normal_i {
                normal.push(p.clone());
                if is_newer {
                    newer.push(p);
                }
            }
            order.extend(order_i.into_iter().map(|e| e.1));
            if failed {
                outcome.failed = true;
                continue;
            }
            // `&::` group: one run of the recipe serves every target of the rule.
            if let Some((gid, members)) = &r.group {
                if walk.dc_ran.contains(gid) && !self.opts.touch {
                    outcome.remade = true;
                    continue;
                }
                for m in members.iter().filter(|m| m.as_str() != name) {
                    let mt_m = *member_mt.entry(m.clone()).or_insert_with(|| self.mt(m));
                    group_needs |= mt_m.is_none() || normal.iter().any(|p| matches!((self.mt(p), mt_m), (Some(pm), Some(tm)) if pm > tm));
                }
            }
            let needs = phony || own.is_none() || (r.prereqs.is_empty() && r.order_only.is_empty()) || any_remade || !newer.is_empty() || self.opts.always_make || group_needs;
            if needs && !r.recipe.is_empty() {
                if let Some((gid, _)) = &r.group {
                    walk.dc_ran.insert(*gid);
                }
                outcome.remade = true;
                self.touch_skipped = 0;
                self.set_trace_reason(phony, own.is_some(), &newer);
                let ran = self.run_recipe(name, &r.recipe, &normal, &newer, &order, stem.as_deref());
                if ran.is_ok() && self.opts.touch && !phony && self.touch_skipped > 0 {
                    self.touch_file(name);
                }
                if let Err(e) = ran {
                    if self.opts.keep_going && matches!(e, RecipeError::Failed(_)) {
                        if let RecipeError::Failed(line) = e {
                            self.err(&line);
                        }
                        outcome.failed = true;
                        outcome.own_failure = true;
                    } else {
                        walk.stack.pop();
                        if matches!(e, RecipeError::Question) {
                            walk.done.insert(name.to_string(), Outcome { remade: true, ..Outcome::default() });
                        }
                        return Err(e.into_fatal());
                    }
                }
            }
        }
        walk.stack.pop();
        if let (Some(p), false, false) = (found, outcome.failed, outcome.remade) {
            walk.found.insert(name.to_string(), p.to_string());
        }
        Ok(outcome)
    }

    fn update_without_rule(&mut self, name: &str, needed_by: Option<&str>, own_mtime: Option<SystemTime>) -> R<Outcome> {
        if self.rules.get(".DEFAULT").is_some_and(|t| t.has_recipe) && own_mtime.is_none() {
            // TODO(milestone 2): `.DEFAULT` belongs to the implicit-rule search; this is the plain case.
            if self.opts.touch {
                self.touch_file(name);
                return Ok(Outcome { remade: true, ..Outcome::default() });
            }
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
        // Global `private` variables are not visible inside recipes.
        let hidden: Vec<(String, crate::vars::Var)> = self
            .vars
            .iter()
            .filter(|(_, v)| v.private)
            .map(|(n, v)| (n.clone(), v.clone()))
            .collect();
        for (n, _) in &hidden {
            self.vars.remove(n);
        }
        let saved = match self.apply_scope() {
            Ok(s) => s,
            Err(f) => {
                self.auto.clear();
                self.unhide(hidden);
                return Err(RecipeError::Fatal(f));
            }
        };
        self.shadow = saved.clone();
        let result = self.run_lines(target, recipe);
        let saved = std::mem::take(&mut self.shadow);
        for (n, v) in saved.into_iter().rev() {
            self.restore(&n, v);
        }
        self.unhide(hidden);
        self.auto.clear();
        result
    }

    fn unhide(&mut self, hidden: Vec<(String, crate::vars::Var)>) {
        for (n, v) in hidden {
            if self.vars.get(&n).is_none() {
                self.vars.set(&n, v.value.clone(), v.flavor, v.origin);
                if let Some(nv) = self.vars.get_mut(&n) {
                    *nv = v;
                }
            }
        }
    }

    /// Apply the target-specific variables in force; returns what to restore afterwards.
    pub(crate) fn apply_scope(&mut self) -> R<Vec<(String, Option<crate::vars::Var>)>> {
        let mut saved = Vec::new();
        for (tv, depth) in self.scope.clone() {
            if tv.private && depth != self.scope_depth {
                continue;
            }
            let name = self.expand(&tv.name)?.trim().to_string();
            saved.push((name.clone(), None));
            let last = saved.len() - 1;
            saved[last].1 = self.vars.get(&saved[last].0).cloned();
            let origin = if tv.overriding { Origin::Override } else { Origin::File };
            // Observed: a plain target-specific assignment replaces a file-level `override` and an
            // environment variable `-e` has not yet beaten (only the command line outranks it).
            if !tv.overriding {
                let env_ov = self.vars.env_override;
                if let Some(v) = self.vars.get_mut(&name) {
                    if v.origin == Origin::Override || (env_ov && v.origin == Origin::Environment) {
                        v.origin = Origin::File;
                    }
                }
            }
            let here = self.loc.clone();
            if tv.loc.is_some() {
                self.loc = tv.loc.clone();
            }
            let r = self.assign(&tv.name, tv.op, &tv.rhs, origin);
            self.loc = here;
            r?;
            if let Some(e) = tv.export {
                self.vars.set_export(&name, e);
            }
        }
        Ok(saved)
    }

    fn run_lines(&mut self, target: &str, recipe: &[RecipeLine]) -> Result<(), RecipeError> {
        if let Some(reason) = self.trace_reason.take() {
            if let (Some(first), false) = (recipe.first(), self.opts.touch) {
                self.out(&format!("{}:{}: update target '{}' due to: {}", first.loc.file, first.loc.line, target, reason));
            }
        }
        self.recipe_env = None;
        // GNU make expands every line of a recipe before running the first one.
        let mut expanded_lines = Vec::with_capacity(recipe.len());
        self.recipe_loc = recipe.first().map(|l| l.loc.clone());
        for line in recipe {
            self.loc = Some(line.loc.clone());
            match self.expand(&line.text) {
                Ok(v) => expanded_lines.push(v),
                Err(e) => {
                    self.recipe_loc = None;
                    return Err(RecipeError::Fatal(e));
                }
            }
        }
        self.recipe_loc = None;
        // A newline produced by expansion (not escaped by a backslash) starts a new command line,
        // with its own `@`, `-` and `+` prefixes.
        let mut pieces: Vec<(&RecipeLine, String)> = Vec::new();
        for (line, expanded) in recipe.iter().zip(&expanded_lines) {
            let mut cur = String::new();
            let mut prev = ' ';
            for ch in expanded.chars() {
                if ch == '\n' && prev != '\\' {
                    pieces.push((line, std::mem::take(&mut cur)));
                } else {
                    cur.push(ch);
                }
                prev = ch;
            }
            pieces.push((line, cur));
        }
        // `.ONESHELL`: the whole recipe is one script; only its first line's prefixes count, and a POSIX-style
        // shell gets the prefixes of the other lines removed.
        let any_recursive = recipe.iter().any(|l| l.text.contains("$(MAKE)") || l.text.contains("${MAKE}"));
        if self.rules.oneshell && !pieces.is_empty() {
            let posix = self
                .shell_and_flags()
                .map_err(RecipeError::Fatal)?
                .first()
                .is_some_and(|s| matches!(s.rsplit('/').next(), Some("sh" | "bash" | "dash" | "ksh" | "ash" | "zsh")));
            let mut script = pieces[0].1.clone();
            for (_, p) in &pieces[1..] {
                script.push('\n');
                if posix {
                    script.push_str(p.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '@' | '-' | '+')));
                } else {
                    script.push_str(p);
                }
            }
            let first = pieces[0].0;
            pieces = vec![(first, script)];
        }
        for (line, expanded) in pieces.iter().map(|(l, e)| (*l, e)) {
            self.loc = Some(line.loc.clone());
            // Under `.ONESHELL` a newline after the prefixes starts the script (it stays).
            let oneshell = self.rules.oneshell;
            let mut s = if oneshell { expanded.trim_start_matches([' ', '\t']) } else { expanded.trim_start() };
            let (mut silent, mut ignore, mut force) = (false, false, false);
            while let Some(c) = s.chars().next() {
                match c {
                    '@' => silent = true,
                    '-' => ignore = true,
                    '+' => force = true,
                    c if c.is_whitespace() && !(oneshell && c == '\n') => {}
                    _ => break,
                }
                s = &s[c.len_utf8()..];
            }
            if blank_command(s) {
                if self.opts.touch {
                    self.touch_skipped += 1;
                }
                continue;
            }
            self.dash_prefix = ignore;
            silent |= self.opts.silent || self.rules.silent_all || self.rules.silent.contains(target);
            ignore |= self.opts.ignore_errors || self.rules.ignore_all || self.rules.ignore.contains(target);
            let recursive = if self.rules.oneshell { any_recursive } else { line.text.contains("$(MAKE)") || line.text.contains("${MAKE}") };
            if self.opts.touch && !(force || recursive) {
                self.touch_skipped += 1;
                continue;
            }
            if self.questioning() {
                // `-q`: recursive lines run as usual; the first other line means the target is out of date and
                // ends the whole run with status 1.
                if !(force || recursive) {
                    return Err(RecipeError::Question);
                }
            } else {
                self.ran += 1;
            }
            if !silent || self.opts.dry_run || self.opts.trace {
                self.out(s);
            }
            if self.opts.dry_run && !(force || recursive) {
                continue;
            }
            let ended = self.run_command(s).map_err(RecipeError::Fatal)?;
            self.dash_prefix = false;
            // `-q`: a recursive (or `+`) line exiting with status 1 reports "out of date", not an error.
            if self.questioning() && (force || recursive) && matches!(ended, Ended::Code(1)) {
                if ignore && !self.opts.silent && !self.rules.silent_all {
                    let msg = messages::recipe_failed(&self.label(), &line.loc.clone(), target, "Error 1", true);
                    self.err(&msg);
                }
                return Err(RecipeError::Question);
            }
            if !matches!(ended, Ended::Code(0)) {
                let loc = line.loc.clone();
                // With `--shuffle`, failures name the mode so the run can be repeated.
                let mut msg = match ended {
                    Ended::Code(c) => messages::recipe_failed(&self.label(), &loc, target, &format!("Error {c}"), ignore),
                    Ended::Signal(n) => messages::recipe_failed(&self.label(), &loc, target, &signal_name(n), ignore),
                };
                if let Some(mode) = &self.opts.shuffle {
                    msg.push_str(&format!(" shuffle={mode}"));
                }
                if ignore {
                    // GNU make hides the "(ignored)" notice under -s.
                    if !self.opts.silent && !self.rules.silent_all {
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
        // Observed: with an `sh`-named shell, a line holding only `:` never starts it.
        let shell_is_sh = self.shell_and_flags()?.first().is_some_and(|s| s.rsplit('/').next() == Some("sh"));
        if cmd.trim() == ":" && shell_is_sh {
            return Ok(Ended::Code(0));
        }
        self.flush();
        if self.recipe_env.is_none() {
            self.recipe_env = Some(self.build_env()?);
        }
        let env = self.recipe_env.clone().unwrap_or_default();
        let (mut c, prog) = self.shell_command(cmd, false)?;
        c.env_clear().envs(env.clone());
        let mut result = c.status();
        // A program that is no executable format (a script without `#!`) is run by the shell instead.
        if result.as_ref().is_err_and(|e| e.raw_os_error() == Some(8)) {
            let mut sh = Command::new("/bin/sh");
            sh.arg("-c").arg(cmd).env_clear().envs(env);
            result = sh.status();
        }
        match result {
            Ok(st) => {
                use std::os::unix::process::ExitStatusExt;
                Ok(match st.code() {
                    Some(c) => Ended::Code(c),
                    None => Ended::Signal(st.signal().unwrap_or(0)),
                })
            }
            Err(e) => {
                self.err(&messages::exec_failed(&self.label(), &prog, &io_message(&e)));
                Ok(Ended::Code(127))
            }
        }
    }
}

enum RecipeError {
    /// `-q` found a recipe that would run: the run ends with status 1, silently.
    Question,
    /// A command failed; carries the printed error line (printed by the caller).
    Failed(String),
    Fatal(Fatal),
}

impl RecipeError {
    fn into_fatal(self) -> Fatal {
        match self {
            RecipeError::Question => Fatal(String::new()),
            RecipeError::Failed(m) => Fatal(m),
            RecipeError::Fatal(f) => f,
        }
    }
}

/// The text handed to the shell by `$(shell)`: newlines vanish, except after a backslash (a continuation).
fn remove_newlines(cmd: &str) -> String {
    let mut out = String::with_capacity(cmd.len());
    let mut it = cmd.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                out.push(c);
                if let Some(n) = it.next() {
                    out.push(n);
                }
            }
            '\n' => {}
            _ => out.push(c),
        }
    }
    out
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

/// Split `.SHELLFLAGS` at blanks, honouring single quotes, double quotes and backslashes like a shell
/// does (the quotes are removed). Without any quote or backslash this is the plain word split.
fn quoted_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            '\'' => {
                have = true;
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    cur.push(q);
                }
            }
            '"' => {
                have = true;
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' if matches!(chars.peek(), Some('"' | '\\' | '$' | '`')) => cur.push(chars.next().unwrap_or('\\')),
                        _ => cur.push(q),
                    }
                }
            }
            '\\' => {
                have = true;
                cur.push(chars.next().unwrap_or('\\'));
            }
            _ => {
                have = true;
                cur.push(c);
            }
        }
    }
    if have {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod direct_tests {
    use super::direct_words;

    fn dw(s: &str) -> Option<Vec<String>> {
        direct_words(s, false)
    }

    #[test]
    fn quotes_and_escapes_are_removed_without_a_shell() {
        assert_eq!(dw(r"echo 'a\nb' c\ d a\\b"), Some(vec!["echo".into(), r"a\nb".into(), "c d".into(), r"a\b".into()]));
        assert_eq!(dw("echo a=b %x ''"), Some(vec!["echo".into(), "a=b".into(), "%x".into(), "".into()]));
    }

    #[test]
    fn shell_syntax_needs_the_shell() {
        for c in ["echo a; b", "echo \"a\"", "echo 'a", "FOO=1 echo x", "cd /", "echo a > f", "echo *", "echo a#b"] {
            assert_eq!(dw(c), None, "{c}");
        }
    }
}
