//! iterum-make: a clean-room Rust rewrite of GNU make.

pub mod builtin;
pub mod cli;
pub mod exec;
pub mod expand;
pub mod glob;
pub mod messages;
pub mod reader;
pub mod rules;
pub mod state;
pub mod vars;

use cli::CliError;
use messages::{Fatal, R};
use state::Make;
use expand::words;
use vars::{Flavor, Origin};

/// Entry point: returns the process exit status.
pub fn run(argv: Vec<String>) -> i32 {
    let argv0 = argv.first().cloned().unwrap_or_else(|| "make".into());
    let probe = Make::new(cli::Options::default(), argv0.clone());
    let label = probe.prog.clone();
    let mut inherited = cli::Options::default();
    for var in ["GNUMAKEFLAGS", "MAKEFLAGS"] {
        if let Ok(v) = std::env::var(var) {
            match cli::parse_env_flags_onto(inherited.clone(), &v, &label) {
                Ok(o) => inherited = o,
                Err(e) => return report_cli_error(e, &label),
            }
        }
    }
    let opts = match cli::parse_onto(inherited, &argv, &label) {
        Ok(o) => o,
        Err(e) => return report_cli_error(e, &label),
    };
    if opts.help {
        return print_checked(&label, &messages::usage(&label));
    }
    if opts.version {
        return print_checked(&label, messages::VERSION);
    }
    let mut mk = Make::new(opts, argv0);
    mk.level = std::env::var("MAKELEVEL").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    mk.update_want_dir();
    // A restarted run (a makefile was remade) continues the "Entering directory" notice of the one before it.
    if std::env::var_os("ITERUM_ENTERED").is_some() {
        mk.entered.set(true);
    }
    let mut status = match mk.change_directories() {
        Ok(()) => 0,
        Err(f) => report(&mk, &f),
    };
    if status == 0 {
        status = match mk.main_flow() {
            Ok(s) => s,
            Err(f) => report(&mk, &f),
        };
    }
    if mk.entered.get() {
        let cwd = cwd_string();
        mk.out(&messages::leaving(&mk.label(), &cwd));
    }
    mk.remove_stdin_tmp();
    {
        use std::io::Write;
        if std::io::stdout().flush().is_err_and(|e| e.raw_os_error() != Some(9) && e.kind() != std::io::ErrorKind::BrokenPipe) {
            mk.stdout_failed.set(true);
        }
    }
    if mk.stdout_failed.get() {
        eprintln!("{}: write error: stdout", mk.label());
        return 1;
    }
    status
}

/// Print `--help` or `--version` text; a write failure is reported with the system's reason, status 1.
fn print_checked(label: &str, text: &str) -> i32 {
    use std::io::Write;
    let mut o = std::io::stdout().lock();
    match o.write_all(text.as_bytes()).and_then(|()| o.flush()) {
        Err(e) if e.raw_os_error() != Some(9) && e.kind() != std::io::ErrorKind::BrokenPipe => {
            let why = e.to_string();
            let why = why.split(" (os error").next().unwrap_or(&why);
            eprintln!("{label}: write error: stdout: {why}");
            1
        }
        _ => 0,
    }
}

impl Make {
    /// A suffix rule written before its suffixes were declared was read as an ordinary target: once all
    /// makefiles are read, the ones whose suffixes are known become suffix rules, as in GNU make.
    fn convert_late_suffix_rules(&mut self) {
        let mut found: Vec<(Option<state::Loc>, String)> = self
            .rules
            .targets
            .iter()
            .filter(|(t, tg)| {
                t.starts_with('.') && tg.has_recipe && !tg.recipe.is_empty() && tg.dc.is_empty() && tg.vars.is_empty() && !t.contains('/') && !t.contains('%')
            })
            .filter(|(t, _)| self.suffix_rule_for(t).is_some())
            .map(|(t, tg)| (tg.recipe_loc.clone(), t.clone()))
            .collect();
        found.sort_by(|a, b| (a.0.as_ref().map(|l| (&l.file, l.line))).cmp(&b.0.as_ref().map(|l| (&l.file, l.line))));
        for (loc, t) in found {
            let Some(mut rule) = self.suffix_rule_for(&t) else { continue };
            let Some(tg) = self.rules.targets.remove(&t) else { continue };
            if !(tg.prereqs.is_empty() && tg.order_only.is_empty()) {
                if let (Some((a, b)), Some(l)) = (&rule.suffix, &loc) {
                    let count = |x: &String| self.rules.suffixes.iter().filter(|s| *s == x).count();
                    let m = messages::warning(Some(l), &self.label(), "warning: ignoring prerequisites on suffix rule definition");
                    for _ in 0..count(a) * count(b) {
                        self.err(&m);
                    }
                }
            }
            rule.recipe = tg.recipe;
            let same = |p: &rules::PatRule| p.targets == rule.targets && p.prereqs == rule.prereqs;
            let is_suffix = |p: &rules::PatRule| p.suffix.is_some() || p.from_suffix;
            if self.rules.patterns.iter().any(|p| same(p) && !is_suffix(p) && !p.builtin) {
                continue;
            }
            self.rules.patterns.retain(|p| !same(p));
            self.rules.patterns.push(rule);
        }
    }

    /// Why an included makefile could not be read (it does not exist unless a read failed).
    fn include_reason(&self, name: &str) -> String {
        self.include_reasons.get(name).cloned().unwrap_or_else(|| "No such file or directory".to_string())
    }
}

fn report_cli_error(e: CliError, label: &str) -> i32 {
    match e {
        CliError::Usage(m) => {
            eprintln!("{m}");
            eprint!("{}", messages::usage(label));
        }
        CliError::Plain(m) => eprintln!("{m}"),
    }
    2
}

fn cwd_string() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn report(mk: &Make, f: &Fatal) -> i32 {
    if f.0.is_empty() {
        // `-q` found something to remake.
        mk.skew_final();
        return 1;
    }
    mk.flush();
    mk.err(&f.0);
    2
}

impl Make {
    /// Whether an "Entering directory" notice is due: `-w` always asks for it, `-C` and sub-makes unless
    /// `-s`; `--no-print-directory` cancels all of them.
    pub fn update_want_dir(&self) {
        let o = &self.opts;
        let implicit = (!o.dirs.is_empty() || self.level > 0) && !o.silent;
        self.want_dir.set((o.print_directory || implicit) && !o.no_print_directory);
    }

    /// The include search path (`.INCLUDE_DIRS`): the `-I` directories that exist, listed as given (an exact
    /// repeat is dropped, a trailing slash is not part of the name), then the system directories; `-I-` clears
    /// everything before it and the system directories too.
    pub fn include_dirs_list(&self) -> Vec<String> {
        let mut dirs: Vec<String> = Vec::new();
        let mut seen: Vec<&String> = Vec::new();
        let mut system = true;
        for d in &self.opts.include_dirs {
            if d == "-" {
                dirs.clear();
                seen.clear();
                system = false;
                continue;
            }
            if seen.contains(&d) {
                continue;
            }
            seen.push(d);
            let t = if d.len() > 1 { d.trim_end_matches('/') } else { d.as_str() };
            if std::path::Path::new(t).is_dir() {
                dirs.push(t.to_string());
            }
        }
        if system {
            dirs.extend(["/usr/local/include".to_string(), "/usr/include".to_string()]);
        }
        dirs
    }

    fn change_directories(&mut self) -> R<()> {
        for d in self.opts.dirs.clone() {
            if std::env::set_current_dir(&d).is_err() {
                return Err(messages::chdir_failed(&self.label(), &d));
            }
        }
        Ok(())
    }

    fn init_variables(&mut self) -> R<()> {
        self.vars.env_override = self.opts.env_override;
        for (k, v) in std::env::vars() {
            if matches!(k.as_str(), "SHELL" | "MAKELEVEL" | "MAKEFLAGS" | "MFLAGS" | "GNUMAKEFLAGS" | "ITERUM_ENTERED" | "ITERUM_STDIN_MAKEFILE" | "ITERUM_STDIN_NAME") {
                continue;
            }
            self.vars.set(&k, v, Flavor::Recursive, Origin::Environment);
            self.vars.set_export(&k, true);
        }
        if !self.opts.no_builtin_vars {
            for (k, v) in builtin::VARS {
                self.vars.set(k, (*v).to_string(), Flavor::Recursive, Origin::Default);
            }
        }
        // A relative program path (one with a slash) is made absolute, from the directory make started in.
        let mut argv0 = self.argv0.clone();
        if argv0.contains('/') && !argv0.starts_with('/') {
            if let Some(d) = &self.orig_cwd {
                argv0 = format!("{}/{argv0}", d.display());
            }
        }
        self.set_builtin("MAKE_COMMAND", &argv0, Origin::Default);
        self.vars.set("MAKE", "$(MAKE_COMMAND)".into(), Flavor::Recursive, Origin::Default);
        self.set_builtin("MAKE_VERSION", "4.4.1", Origin::Default);
        self.set_builtin("MAKE_HOST", "x86_64-pc-linux-gnu", Origin::Default);
        self.set_builtin(".FEATURES", builtin::FEATURES, Origin::Default);
        self.set_builtin(".LOADED", "", Origin::Default);
        self.set_builtin(".VARIABLES", "", Origin::Default);
        self.set_builtin(".RECIPEPREFIX", "", Origin::Default);
        let dirs = self.include_dirs_list();
        self.set_builtin(".INCLUDE_DIRS", &dirs.join(" "), Origin::Default);
        if !self.opts.no_builtin_vars {
            self.vars.set(".LIBPATTERNS", "lib%.so lib%.a".into(), Flavor::Recursive, Origin::Default);
        }
        if std::env::var_os("MAKEFILES").is_none() {
            self.set_builtin("MAKEFILES", "", Origin::Default);
        }
        if std::env::var_os("GNUMAKEFLAGS").is_some() {
            self.set_builtin("GNUMAKEFLAGS", "", Origin::Override);
        } else if !self.opts.no_builtin_vars {
            self.vars.set("GNUMAKEFLAGS", String::new(), Flavor::Recursive, Origin::Default);
        }
        let shell_origin = if std::env::var_os("SHELL").is_some() { Origin::File } else { Origin::Default };
        self.vars.set("SHELL", "/bin/sh".into(), Flavor::Recursive, shell_origin);
        self.set_builtin(".SHELLFLAGS", "-c", Origin::Default);
        let level = self.level.to_string();
        self.set_builtin("MAKELEVEL", &level, Origin::Environment);
        let cwd = cwd_string();
        self.set_builtin("CURDIR", &cwd, Origin::File);
        self.set_builtin("MAKEFILE_LIST", "", Origin::File);
        self.set_flag_variables();
        self.set_builtin(".DEFAULT_GOAL", "", Origin::File);
        if !self.opts.goals.is_empty() {
            let g = self.opts.goals.join(" ");
            self.set_builtin("MAKECMDGOALS", &g, Origin::File);
        }
        for a in self.opts.assignments.clone() {
            if let Some((lhs, op, rhs)) = reader::split_assignment(&a) {
                let name = self.assign(lhs, op, rhs, Origin::CommandLine)?;
                if name != "SHELL" || std::env::var_os("SHELL").is_none() {
                    self.vars.set_export(&name, true);
                }
                if let Some(v) = self.vars.get(&name) {
                    let op = if v.flavor == vars::Flavor::Simple { ":=" } else { "=" };
                    let text = format!("{name}{op}{}", v.value);
                    self.opts.canonical.insert(name, text);
                }
            }
        }
        if !self.opts.canonical.is_empty() {
            self.set_flag_variables();
        }
        Ok(())
    }

    /// (Re)define `MAKEFLAGS`, `MFLAGS` and the hidden holder of the `--eval` words from the options.
    fn set_flag_variables(&mut self) {
        let eval_flags = self.opts.eval_flags();
        self.vars.set("-*-eval-flags-*-", eval_flags, Flavor::Simple, Origin::File);
        let flags = self.opts.makeflags();
        self.vars.set("MAKEFLAGS", flags, Flavor::Recursive, Origin::File);
        let mflags = self.opts.mflags();
        self.vars.set("MFLAGS", mflags, Flavor::Recursive, Origin::Environment);
        // `MAKEOVERRIDES` holds the command-line variable definitions (hidden holder: `-*-command-variables-*-`).
        let overrides = self.opts.overrides();
        if !overrides.is_empty() {
            self.vars.set("-*-command-variables-*-", overrides, Flavor::Simple, Origin::Automatic);
            self.vars.set("MAKEOVERRIDES", "$(-*-command-variables-*-)".to_string(), Flavor::Recursive, Origin::Default);
        }
    }

    /// A makefile assigned `MAKEFLAGS`: read the flags it holds, then regenerate the variable from the options.
    pub fn apply_makeflags(&mut self) -> R<()> {
        let value = self.lookup("MAKEFLAGS")?;
        let label = self.label();
        let kept = self.opts.assignments.len();
        let (rules_before, vars_before) = (self.opts.no_builtin_rules, self.opts.no_builtin_vars);
        // The value lists every flag again, `--eval` and `-I` words included.
        let mut base = self.opts.clone();
        base.evals.clear();
        base.include_dirs.clear();
        if let Ok(mut o) = cli::parse_env_flags_onto(base, &value, &label) {
            let new: Vec<String> = o.assignments.split_off(kept);
            if self.w_from_cli {
                o.print_directory = true;
                o.no_print_directory = false;
            }
            if let Some(v) = self.silent_from_cli {
                o.silent = v;
                o.no_silent = !v;
            }
            self.opts = o;
            for a in new {
                if let Some((lhs, op, rhs)) = reader::split_assignment(&a) {
                    self.assign(lhs, op, rhs, Origin::File)?;
                }
            }
        }
        if self.opts.no_builtin_rules && !rules_before {
            self.rules.patterns.retain(|p| !p.builtin);
            self.rules.suffixes.clear();
        }
        if self.opts.no_builtin_vars && !vars_before {
            let names: Vec<String> = builtin::VARS.iter().map(|(k, _)| (*k).to_string()).collect();
            for n in names {
                if self.vars.get(&n).is_some_and(|v| v.origin == Origin::Default) {
                    self.vars.remove(&n);
                }
            }
        }
        self.set_flag_variables();
        self.update_want_dir();
        Ok(())
    }

    fn load_builtin_rules(&mut self) -> R<()> {
        if self.opts.no_builtin_rules {
            return Ok(());
        }
        let defaults: Vec<String> = builtin::SUFFIXES.iter().map(|s| (*s).to_string()).collect();
        self.rules.suffixes = defaults.clone();
        self.read_text("<builtin>", builtin::RULES, 1, true)?;
        for r in &mut self.rules.patterns {
            r.builtin = true;
            for l in &mut r.recipe {
                l.loc.line = 0;
            }
            if let ([t], [p]) = (r.targets.as_slice(), r.prereqs.as_slice()) {
                let src = p.strip_prefix('%').filter(|x| defaults.iter().any(|d| d == x));
                let dst = t.strip_prefix('%').filter(|x| x.is_empty() || defaults.iter().any(|d| d == x));
                if let (Some(a), Some(b)) = (src, dst) {
                    r.suffix = Some((a.to_string(), b.to_string()));
                }
            }
        }
        self.loc = None;
        Ok(())
    }

    /// Remake makefiles (manual 3.5): restart when one was rebuilt. Returns true when the run must stop with
    /// status 2 because an included makefile is missing under `-k`.
    fn remake_makefiles(&mut self) -> R<bool> {
        let mut restart = false;
        let read: Vec<String> = self.makefiles_read.clone();
        for f in read {
            let _ = self.mt_public(&f);
            if self.remakes(&f) {
                let o = self.remake_makefile(&f)?;
                restart |= o.remade && !o.failed && !self.simulated_goal(&f);
            }
        }
        let missing = std::mem::take(&mut self.missing_includes);
        let mut failed = false;
        let mut reports: Vec<String> = Vec::new();
        for (loc, name, optional) in missing {
            let mut this_failed = false;
            if self.remakes(&name) {
                // A failed remake reports the missing file just before the first error it prints; a failure
                // of an optional (`-include`) makefile is ignored altogether.
                *self.include_notice.borrow_mut() = if optional { None } else { Some(messages::include_missing(&loc, &name, &self.include_reason(&name))) };
                self.mute_errors.set(optional);
                let r = self.remake_makefile(&name);
                self.mute_errors.set(false);
                let pending = self.include_notice.borrow_mut().take();
                let o = match r {
                    Ok(o) => o,
                    Err(f) => {
                        if optional {
                            continue;
                        }
                        if let Some(m) = pending {
                            self.err(&m);
                        }
                        return Err(f);
                    }
                };
                if o.failed {
                    if optional {
                        continue;
                    }
                    if let Some(m) = pending {
                        self.err(&m);
                    }
                    failed = true;
                    this_failed = true;
                    reports.push(messages::failed_remake(&loc, &name));
                } else if o.remade || std::path::Path::new(&name).exists() {
                    restart |= o.remade && std::path::Path::new(&name).exists() && !self.simulated_goal(&name);
                    continue;
                }
            } else if self.rules.get(&name).is_some() && !optional {
                // A rule exists but may not rebuild makefiles: only the open error is reported.
                self.err(&messages::include_missing(&loc, &name, &self.include_reason(&name)));
                failed = true;
                continue;
            }
            if optional || this_failed {
                continue;
            }
            self.err(&messages::include_missing(&loc, &name, &self.include_reason(&name)));
            if self.opts.keep_going {
                self.err(&messages::no_rule(&self.label(), &name, None, false));
                reports.push(messages::failed_remake(&loc, &name));
                failed = true;
            } else {
                return Err(Fatal(messages::no_rule(&self.label(), &name, None, true)));
            }
        }
        for r in &reports {
            self.err(r);
        }
        if failed {
            return Ok(true);
        }
        if restart {
            self.restart();
        }
        Ok(false)
    }

    /// A makefile named as a goal under `-n`, `-q` or `-t` is only simulated: nothing changed, no restart.
    fn simulated_goal(&self, name: &str) -> bool {
        (self.opts.dry_run || self.opts.question || self.opts.touch) && self.opts.goals.iter().any(|g| reader::norm_name(g) == name)
    }

    /// Whether a makefile has a rule that may rebuild it. Double-colon rules without prerequisites never do
    /// (observed on GNU make), which also avoids restarting forever.
    fn remakes(&mut self, name: &str) -> bool {
        if self.rules.phony.contains(name) {
            return false;
        }
        match self.rules.get(name) {
            Some(t) => t.dc.is_empty() || t.dc.iter().any(|d| !d.prereqs.is_empty()),
            None => self.rules.get(".DEFAULT").is_some() || self.has_implicit_rule(name),
        }
    }

    /// Delete the temporary copy of a makefile read from standard input.
    pub fn remove_stdin_tmp(&mut self) {
        if let Some(f) = self.stdin_tmp.take() {
            let _ = std::fs::remove_file(f);
        }
    }

    /// Re-execute from scratch (manual 3.5), counting restarts in `MAKE_RESTARTS`.
    fn restart(&mut self) -> ! {
        use std::os::unix::process::CommandExt;
        self.remove_stdin_tmp();
        self.flush();
        if let Some(d) = &self.orig_cwd {
            let _ = std::env::set_current_dir(d);
        }
        let entered = self.entered.get();
        let n: u32 = std::env::var("MAKE_RESTARTS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let mut cmd = std::process::Command::new("/proc/self/exe");
        if entered {
            cmd.env("ITERUM_ENTERED", "1");
        }
        if let Some((name, bytes)) = &self.stdin_makefile {
            let tmp = format!("/tmp/iterum-stdin-{}", std::process::id());
            if std::fs::write(&tmp, bytes).is_ok() {
                cmd.env("ITERUM_STDIN_MAKEFILE", tmp).env("ITERUM_STDIN_NAME", name);
            }
        }
        let err = cmd
            .arg0(&self.argv0)
            .args(args)
            .env("MAKE_RESTARTS", (n + 1).to_string())
            .env("MAKELEVEL", self.level.to_string())
            .exec();
        eprintln!("{}: *** cannot restart: {err}.  Stop.", self.label());
        std::process::exit(2);
    }

    fn main_flow(&mut self) -> R<i32> {
        self.w_from_cli = self.opts.print_directory;
        self.silent_from_cli = if self.opts.silent { Some(true) } else if self.opts.no_silent { Some(false) } else { None };
        self.new_files = self.opts.what_if.iter().map(|f| reader::norm_name(f)).collect();
        self.old_files = self.opts.old_files.iter().map(|f| reader::norm_name(f)).collect();
        // After a restart (a makefile was remade) the `-W` files no longer count as new (observed on GNU make).
        if std::env::var("MAKE_RESTARTS").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) > 0 {
            self.new_files.clear();
        }
        self.init_variables()?;
        self.load_builtin_rules()?;
        let explicit = !self.opts.files.is_empty();
        let files: Vec<String> = if explicit {
            self.opts.files.iter().map(|f| reader::norm_name(f)).collect()
        } else {
            ["GNUmakefile", "makefile", "Makefile"]
                .iter()
                .find(|f| std::path::Path::new(f).is_file())
                .map(|f| vec![(*f).to_string()])
                .unwrap_or_default()
        };
        let before_default = self.vars.get(".DEFAULT_GOAL").map(|v| v.value.clone()).unwrap_or_default();
        let extra = self.vars.get("MAKEFILES").map(|v| v.value.clone()).unwrap_or_default();
        let extra = self.expand(&extra)?;
        for f in extra.split_whitespace() {
            if std::path::Path::new(f).is_file() {
                if let Ok(r) = self.read_makefile(f) {
                    r?;
                }
            }
        }
        if before_default.is_empty() {
            self.set_builtin(".DEFAULT_GOAL", "", Origin::File);
        }
        for e in self.opts.evals.clone() {
            self.read_text("", &e, 1, true)?;
        }
        if files.iter().filter(|f| *f == "-").count() > 1 {
            return Err(Fatal(format!("{}: *** Makefile from standard input specified twice.  Stop.", self.label())));
        }
        let mut missing: Vec<String> = Vec::new();
        for f in &files {
            match self.read_makefile(f) {
                Ok(r) => r?,
                Err(e) => {
                    self.err(&messages::no_such_file(&self.label(), f, &messages::io_reason(&e)));
                    missing.push(f.clone());
                }
            }
        }
        self.loc = None;
        self.convert_late_suffix_rules();
        self.read_done = true;
        if self.export_all_target {
            self.vars.export_all = true;
        }
        if self.opts.warn_undefined && self.opts.no_builtin_vars && self.vars.get("GNUMAKEFLAGS").is_none() {
            // Observed: with `-R` GNU make itself looks `GNUMAKEFLAGS` up once the makefiles are read.
            self.err(&messages::warning(None, &self.label(), "warning: undefined variable 'GNUMAKEFLAGS'"));
        }
        if let Some(m) = missing.first() {
            return Err(Fatal(messages::no_rule(&self.label(), m, None, true)));
        }
        // After a restart `-B` no longer forces makefiles to be remade (observed on GNU make), else they
        // would restart forever.
        let restarted = std::env::var("MAKE_RESTARTS").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) > 0;
        let always = self.opts.always_make;
        if restarted {
            self.opts.always_make = false;
        }
        self.check_not_intermediate()?;
        let stop = self.remake_makefiles()?;
        self.opts.always_make = always;
        // The copy of standard input only lives while the makefiles are read and remade.
        self.remove_stdin_tmp();
        if stop {
            return Ok(2);
        }
        let goals: Vec<String> = if !self.opts.goals.is_empty() {
            self.opts.goals.iter().map(|g| crate::reader::norm_name(g)).collect()
        } else {
            let default = self.lookup(".DEFAULT_GOAL")?;
            if words(&default).len() > 1 && default != self.rule_default_goal {
                return Err(messages::default_goal_many(&self.label()));
            }
            let default = default.trim().to_string();
            if default.is_empty() {
                return Err(if files.is_empty() {
                    messages::no_targets_no_makefile(&self.label())
                } else {
                    messages::no_targets(&self.label())
                });
            }
            self.default_goal_run = true;
            vec![default]
        };
        self.update_goals(&goals)
    }
}
