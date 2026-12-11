//! iterum-make: a clean-room Rust rewrite of GNU make.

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

/// Variables GNU make defines by default (a subset: only what explicit rules and recipes commonly use).
const DEFAULT_VARS: &[(&str, &str)] = &[
    ("AR", "ar"),
    ("ARFLAGS", "-rv"),
    ("AS", "as"),
    ("CC", "cc"),
    ("CXX", "g++"),
    ("CPP", "$(CC) -E"),
    ("FC", "f77"),
    ("GET", "get"),
    ("LD", "ld"),
    ("LEX", "lex"),
    ("LINT", "lint"),
    ("M2C", "m2c"),
    ("PC", "pc"),
    ("YACC", "yacc"),
    ("MAKEINFO", "makeinfo"),
    ("TEX", "tex"),
    ("TEXI2DVI", "texi2dvi"),
    ("WEAVE", "weave"),
    ("CWEAVE", "cweave"),
    ("TANGLE", "tangle"),
    ("CTANGLE", "ctangle"),
    ("RM", "rm -f"),
    ("CO", "co"),
    ("OBJC", "cc"),
];

/// Entry point: returns the process exit status.
pub fn run(argv: Vec<String>) -> i32 {
    let argv0 = argv.first().cloned().unwrap_or_else(|| "make".into());
    let probe = Make::new(cli::Options::default(), argv0.clone());
    let label = probe.prog.clone();
    let opts = match cli::parse(&argv, &label) {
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
            // TODO(milestone 2): parse an inherited MAKEFLAGS (recursive make); it is ignored for now.
            if matches!(k.as_str(), "SHELL" | "MAKELEVEL" | "MAKEFLAGS" | "MFLAGS") {
                continue;
            }
            self.vars.set(&k, v, Flavor::Recursive, env_origin);
            self.vars.set_export(&k, true);
        }
        if !self.opts.no_builtin_vars {
            for (k, v) in DEFAULT_VARS {
                self.vars.set(k, (*v).to_string(), Flavor::Recursive, Origin::Default);
            }
            self.vars.set("COFLAGS", String::new(), Flavor::Recursive, Origin::Default);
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
        let letters = self.opts.flag_letters();
        let assigns: Vec<String> = self.opts.assignments.iter().rev().cloned().collect();
        let flags = if assigns.is_empty() { letters.clone() } else { format!("{letters} -- {}", assigns.join(" ")) };
        self.set_builtin("MAKEFLAGS", &flags, Origin::Default);
        let mflags = if letters.is_empty() { String::new() } else { format!("-{letters}") };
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

    fn main_flow(&mut self) -> R<i32> {
        self.init_variables()?;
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
        // TODO(milestone 2): remake makefiles (§3.5); for now a missing -f file is simply fatal.
        if let Some(m) = missing.first() {
            return Err(Fatal(messages::no_rule(&self.label(), m, None, true)));
        }
        let goals: Vec<String> = if !self.opts.goals.is_empty() {
            self.opts.goals.clone()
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
