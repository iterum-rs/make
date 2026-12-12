//! Global interpreter state shared by the reader, the expander and the executor.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::Write;

use crate::cli::Options;
use crate::messages::{Fatal, R};
use crate::rules::Rules;
use crate::vars::{Flavor, Origin, VarStore};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loc {
    pub file: String,
    pub line: usize,
}

impl fmt::Display for Loc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 { write!(f, "{}", self.file) } else { write!(f, "{}:{}", self.file, self.line) }
    }
}

pub struct Make {
    pub opts: Options,
    pub vars: VarStore,
    pub rules: Rules,
    /// argv[0] as given (used for `$(MAKE)` and usage errors).
    pub argv0: String,
    /// Program name used in messages (`make`).
    pub prog: String,
    pub level: u32,
    pub loc: Option<Loc>,
    /// Names of recursive variables being expanded (cycle detection).
    pub expanding: Vec<String>,
    /// Definition sites of the recursive variables being expanded (parallel to `expanding`).
    pub expanding_locs: Vec<Option<Loc>>,
    /// Automatic variables of the recipe being run (`@`, `<`, `^`, ...).
    pub auto: HashMap<String, String>,
    pub recipe_prefix: char,
    /// A `private` keyword is in effect for the assignment being processed.
    pub private_flag: bool,
    /// While a recipe runs: the global definitions hidden by its target-specific variables, so that an
    /// assignment made by `$(eval)` reaches the global variable and not the overlay.
    /// The environment of the commands of the recipe being run: built once, when its first command starts.
    pub recipe_env: Option<Vec<(String, String)>>,
    /// Exported variables whose value is being computed for an environment (a nested `$(shell)` skips them).
    pub env_stack: Vec<String>,
    /// While the lines of a recipe are expanded: where its first command is (a rule read then is an error).
    pub recipe_loc: Option<Loc>,
    /// `.EXPORT_ALL_VARIABLES:` was read; it applies once every makefile is read.
    pub export_all_target: bool,
    /// Every makefile has been read.
    pub read_done: bool,
    pub shadow: Vec<(String, Option<crate::vars::Var>)>,
    /// Count of command lines run (or printed under `-n`).
    pub ran: u64,
    /// Target-specific variables in force for the target being updated (outermost first).
    pub scope: Vec<(crate::rules::TVar, usize)>,
    /// Nesting depth of the target being updated (private target variables only apply at their own depth).
    pub scope_depth: usize,
    /// Included makefiles that could not be opened: (where, name, optional).
    pub missing_includes: Vec<(Loc, String, bool)>,
    /// The system's reason when an included makefile exists but cannot be read.
    pub include_reasons: std::collections::BTreeMap<String, String>,
    /// Message printed before the next error: an included makefile is missing and being remade.
    pub include_notice: std::cell::RefCell<Option<String>>,
    /// Error messages are dropped (remaking an optional makefile).
    pub mute_errors: std::cell::Cell<bool>,
    /// Makefiles read so far, in order (candidates for remaking).
    pub makefiles_read: Vec<String>,
    /// Working directory at startup (restored before a restart).
    pub orig_cwd: Option<std::path::PathBuf>,
    /// An "Entering directory" notice is due before the next output (`-w`, `-C`, recursion).
    pub want_dir: Cell<bool>,
    /// The "Entering directory" notice was printed (so "Leaving" is due at exit).
    pub entered: Cell<bool>,
    /// `-W` files not yet remade: their modification time is the far future.
    pub new_files: HashSet<String>,
    /// `-o` files: their modification time is the far past and they are never remade.
    pub old_files: HashSet<String>,
    /// Recipe lines skipped by `-t` while running the current recipe (and blank ones).
    pub touch_skipped: u32,
    /// Makefile read from standard input (`-f -`): shown name and text, handed on when the run restarts.
    pub stdin_makefile: Option<(String, Vec<u8>)>,
    /// The temporary file holding the copy of standard input, while it exists.
    pub stdin_tmp: Option<String>,
    /// Makefiles brought up to date before the goals: they count as done when the goals are examined.
    pub makefiles_done: Vec<(String, crate::exec::Outcome)>,
    /// The command being run has a `-` prefix: under `.POSIX` its shell does not get `-e`.
    pub dash_prefix: bool,
    /// The goals come from the default goal, not from the command line.
    pub default_goal_run: bool,
    /// The target a rule made the default goal (its name may hold a blank, which is still one goal).
    pub rule_default_goal: String,
    /// How many makefiles are being read inside each other.
    pub include_depth: usize,
    /// Standard output could not be written.
    pub stdout_failed: std::cell::Cell<bool>,
    /// `--trace`: why the target whose recipe is about to run is rebuilt.
    pub trace_reason: Option<String>,
    /// `-w` was given on the command line (a makefile's `--no-print-directory` cannot cancel it).
    pub w_from_cli: bool,
    /// `-s` (true) or `--no-silent` (false) given on the command line: a makefile's `MAKEFLAGS` cannot undo it.
    pub silent_from_cli: Option<bool>,
    /// A file with a modification time in the future was reported (only the first one is).
    pub skew: Cell<bool>,
}

impl Make {
    pub fn new(opts: Options, argv0: String) -> Make {
        let prog = std::path::Path::new(&argv0)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "make".into());
        Make {
            opts,
            vars: VarStore::default(),
            rules: Rules::default(),
            argv0,
            prog,
            level: 0,
            loc: None,
            expanding: Vec::new(),
            expanding_locs: Vec::new(),
            auto: HashMap::new(),
            recipe_prefix: '\t',
            private_flag: false,
            shadow: Vec::new(),
            read_done: false,
            export_all_target: false,
            recipe_loc: None,
            recipe_env: None,
            env_stack: Vec::new(),
            ran: 0,
            scope: Vec::new(),
            scope_depth: 0,
            missing_includes: Vec::new(),
            include_reasons: std::collections::BTreeMap::new(),
            include_notice: std::cell::RefCell::new(None),
            mute_errors: std::cell::Cell::new(false),
            makefiles_read: Vec::new(),
            orig_cwd: std::env::current_dir().ok(),
            want_dir: Cell::new(false),
            entered: Cell::new(false),
            new_files: HashSet::new(),
            old_files: HashSet::new(),
            touch_skipped: 0,
            stdin_makefile: None,
            stdin_tmp: None,
            makefiles_done: Vec::new(),
            dash_prefix: false,
            default_goal_run: false,
            rule_default_goal: String::new(),
            include_depth: 0,
            stdout_failed: std::cell::Cell::new(false),
            trace_reason: None,
            w_from_cli: false,
            silent_from_cli: None,
            skew: Cell::new(false),
        }
    }

    /// `make` at level 0, `make[N]` in a sub-make.
    pub fn label(&self) -> String {
        if self.level > 0 { format!("{}[{}]", self.prog, self.level) } else { self.prog.clone() }
    }

    /// Print the pending "Entering directory" notice, once, before the first output.
    pub fn announce(&self) {
        if self.want_dir.get() && !self.entered.get() {
            self.entered.set(true);
            let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let mut o = std::io::stdout().lock();
            let r = writeln!(o, "{}", crate::messages::entering(&self.label(), &cwd)).and_then(|()| o.flush());
            self.note_stdout(r);
        }
    }

    /// Remember that writing to standard output failed (GNU make then exits with status 1 and says so).
    /// A closed descriptor and a closed pipe are not reported.
    fn note_stdout(&self, r: std::io::Result<()>) {
        if let Err(e) = r {
            if !matches!(e.kind(), std::io::ErrorKind::BrokenPipe) && e.raw_os_error() != Some(9) {
                self.stdout_failed.set(true);
            }
        }
    }

    pub fn out(&self, s: &str) {
        self.announce();
        let mut o = std::io::stdout().lock();
        let r = writeln!(o, "{s}").and_then(|()| o.flush());
        self.note_stdout(r);
    }

    pub fn err(&self, s: &str) {
        if self.mute_errors.get() {
            return;
        }
        self.announce();
        if let Some(m) = self.include_notice.borrow_mut().take() {
            let _ = writeln!(std::io::stderr().lock(), "{m}");
        }
        let mut o = std::io::stderr().lock();
        // A message located in `-E` text has no file name: it is printed as from the program itself.
        let rest = s.strip_prefix(':').map(|r| r.trim_start_matches(|c: char| c.is_ascii_digit())).and_then(|r| r.strip_prefix(": "));
        match rest {
            Some(rest) => {
                let _ = writeln!(o, "{}: {rest}", self.label());
            }
            None => {
                let _ = writeln!(o, "{s}");
            }
        }
    }

    pub fn flush(&self) {
        self.announce();
        self.note_stdout(std::io::stdout().flush());
    }

    /// Define or update a variable from the program itself (not from a makefile line).
    pub fn set_builtin(&mut self, name: &str, value: &str, origin: Origin) {
        self.vars.set(name, value.to_string(), Flavor::Simple, origin);
    }

    pub fn fatal_here(&self, f: impl FnOnce(Option<&Loc>, &str) -> Fatal) -> Fatal {
        f(self.loc.as_ref(), &self.label())
    }

    pub fn fail<T>(&self, f: impl FnOnce(Option<&Loc>, &str) -> Fatal) -> R<T> {
        Err(self.fatal_here(f))
    }
}
