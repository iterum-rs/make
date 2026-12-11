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
use vars::{Flavor, Origin};

/// Entry point: returns the process exit status.
pub fn run(argv: Vec<String>) -> i32 {
    let argv0 = argv.first().cloned().unwrap_or_else(|| "make".into());
    let probe = Make::new(cli::Options::default(), argv0.clone());
    let label = probe.prog.clone();
    let inherited = match std::env::var("MAKEFLAGS") {
        Ok(v) => cli::parse_env_flags(&v, &label),
        Err(_) => cli::Options::default(),
    };
    let opts = match cli::parse_onto(inherited, &argv, &label) {
        Ok(o) => o,
        Err(CliError::Usage(m)) => {
            eprintln!("{m}");
            eprint!("{}", messages::usage(&label));
            return 2;
        }
        Err(CliError::Plain(m)) => {
            eprintln!("{m}");
            return 2;
        }
    };
    if opts.help {
        print!("{}", messages::usage(&label));
        return 0;
    }
    if opts.version {
        print!("{}", messages::VERSION);
        return 0;
    }
    let mut mk = Make::new(opts, argv0);
    mk.level = std::env::var("MAKELEVEL").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    let show_dir = (mk.opts.print_directory || !mk.opts.dirs.is_empty() || mk.level > 0)
        && !mk.opts.no_print_directory
        && !mk.opts.silent;
    let mut entered = false;
    let mut status = match mk.change_directories() {
        Ok(()) => 0,
        Err(f) => {
            if show_dir {
                announce_entering(&mk);
                entered = true;
            }
            report(&mk, &f)
        }
    };
    if status == 0 {
        if show_dir {
            announce_entering(&mk);
            entered = true;
        }
        status = match mk.main_flow() {
            Ok(s) => s,
            Err(f) => report(&mk, &f),
        };
    }
    if entered {
        let cwd = cwd_string();
        mk.out(&messages::leaving(&mk.label(), &cwd));
    }
    status
}

fn cwd_string() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn announce_entering(mk: &Make) {
    mk.out(&messages::entering(&mk.label(), &cwd_string()));
}

fn report(mk: &Make, f: &Fatal) -> i32 {
    mk.flush();
    mk.err(&f.0);
    2
}

impl Make {
    fn change_directories(&mut self) -> R<()> {
        for d in self.opts.dirs.clone() {
            if std::env::set_current_dir(&d).is_err() {
                return Err(messages::chdir_failed(&self.label(), &d));
            }
        }
        Ok(())
    }

    fn init_variables(&mut self) -> R<()> {
        let env_origin = if self.opts.env_override { Origin::EnvironmentOverride } else { Origin::Environment };
        for (k, v) in std::env::vars() {
            if matches!(k.as_str(), "SHELL" | "MAKELEVEL" | "MAKEFLAGS" | "MFLAGS") {
                continue;
            }
            self.vars.set(&k, v, Flavor::Recursive, env_origin);
            self.vars.set_export(&k, true);
        }
        if !self.opts.no_builtin_vars {
            for (k, v) in builtin::VARS {
                self.vars.set(k, (*v).to_string(), Flavor::Recursive, Origin::Default);
            }
        }
        let argv0 = self.argv0.clone();
        self.set_builtin("MAKE", &argv0, Origin::Default);
        self.set_builtin("MAKE_VERSION", "4.4.1", Origin::Default);
        self.set_builtin("SHELL", "/bin/sh", Origin::Default);
        self.set_builtin(".SHELLFLAGS", "-c", Origin::Default);
        let level = self.level.to_string();
        self.set_builtin("MAKELEVEL", &level, Origin::Environment);
        let cwd = cwd_string();
        self.set_builtin("CURDIR", &cwd, Origin::File);
        self.set_builtin("MAKEFILE_LIST", "", Origin::File);
        let flags = self.opts.makeflags();
        self.set_builtin("MAKEFLAGS", &flags, Origin::Default);
        let mflags = self.opts.mflags();
        self.set_builtin("MFLAGS", &mflags, Origin::Default);
        if !self.opts.goals.is_empty() {
            let g = self.opts.goals.join(" ");
            self.set_builtin("MAKECMDGOALS", &g, Origin::File);
        }
        for a in self.opts.assignments.clone() {
            if let Some((lhs, op, rhs)) = reader::split_assignment(&a) {
                let name = self.assign(lhs, op, rhs, Origin::CommandLine)?;
                self.vars.set_export(&name, true);
            }
        }
        Ok(())
    }

    fn load_builtin_rules(&mut self) -> R<()> {
        if self.opts.no_builtin_rules {
            return Ok(());
        }
        let defaults: Vec<String> = builtin::SUFFIXES.iter().map(|s| (*s).to_string()).collect();
        self.rules.suffixes = defaults.clone();
        self.read_text("<builtin>", builtin::RULES, 1)?;
        for r in &mut self.rules.patterns {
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
            if self.remakes(&f) {
                let o = self.remake_makefile(&f)?;
                restart |= o.remade && !o.failed;
            }
        }
        let missing = std::mem::take(&mut self.missing_includes);
        let mut failed = false;
        for (loc, name, optional) in missing {
            if self.remakes(&name) {
                let o = self.remake_makefile(&name)?;
                if o.failed {
                    failed = true;
                } else if o.remade || std::path::Path::new(&name).exists() {
                    restart |= o.remade && std::path::Path::new(&name).exists();
                    continue;
                }
            } else if self.rules.get(&name).is_some() && !optional {
                // A rule exists but may not rebuild makefiles: only the open error is reported.
                self.err(&messages::include_missing(&loc, &name));
                failed = true;
                continue;
            }
            if optional || failed {
                continue;
            }
            self.err(&messages::include_missing(&loc, &name));
            if self.opts.keep_going {
                self.err(&messages::no_rule(&self.label(), &name, None, false));
                self.err(&messages::failed_remake(&loc, &name));
                failed = true;
            } else {
                return Err(Fatal(messages::no_rule(&self.label(), &name, None, true)));
            }
        }
        if failed {
            return Ok(true);
        }
        if restart {
            self.restart();
        }
        Ok(false)
    }

    /// Whether a makefile has a rule that may rebuild it. Double-colon rules without prerequisites never do
    /// (observed on GNU make), which also avoids restarting forever.
    fn remakes(&self, name: &str) -> bool {
        if self.rules.phony.contains(name) {
            return false;
        }
        match self.rules.get(name) {
            Some(t) => t.dc.is_empty() || t.dc.iter().any(|d| !d.prereqs.is_empty()),
            None => self.rules.get(".DEFAULT").is_some(),
        }
    }

    /// Re-execute from scratch (manual 3.5), counting restarts in `MAKE_RESTARTS`.
    fn restart(&self) -> ! {
        use std::os::unix::process::CommandExt;
        self.flush();
        if let Some(d) = &self.orig_cwd {
            let _ = std::env::set_current_dir(d);
        }
        let n: u32 = std::env::var("MAKE_RESTARTS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let err = std::process::Command::new("/proc/self/exe")
            .arg0(&self.argv0)
            .args(args)
            .env("MAKE_RESTARTS", (n + 1).to_string())
            .env("MAKELEVEL", self.level.to_string())
            .exec();
        eprintln!("{}: *** cannot restart: {err}.  Stop.", self.label());
        std::process::exit(2);
    }

    fn main_flow(&mut self) -> R<i32> {
        self.init_variables()?;
        self.load_builtin_rules()?;
        let explicit = !self.opts.files.is_empty();
        let files: Vec<String> = if explicit {
            self.opts.files.clone()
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
            self.vars.remove(".DEFAULT_GOAL");
        }
        let mut missing: Vec<String> = Vec::new();
        for f in &files {
            match self.read_makefile(f) {
                Ok(r) => r?,
                Err(_) => {
                    self.err(&messages::no_such_file(&self.label(), f));
                    missing.push(f.clone());
                }
            }
        }
        self.loc = None;
        if let Some(m) = missing.first() {
            return Err(Fatal(messages::no_rule(&self.label(), m, None, true)));
        }
        if self.remake_makefiles()? {
            return Ok(2);
        }
        let goals: Vec<String> = if !self.opts.goals.is_empty() {
            self.opts.goals.iter().map(|g| crate::reader::norm_name(g)).collect()
        } else {
            let default = self.vars.get(".DEFAULT_GOAL").map(|v| v.value.clone()).unwrap_or_default();
            if default.is_empty() {
                return Err(if files.is_empty() {
                    messages::no_targets_no_makefile(&self.label())
                } else {
                    messages::no_targets(&self.label())
                });
            }
            vec![default]
        };
        self.update_goals(&goals)
    }
}
