//! Every user-visible message string, in one place. Each text was observed from GNU make 4.4.1.

use crate::state::Loc;

/// A fatal error, already formatted for the terminal (without trailing newline).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fatal(pub String);

pub type R<T> = Result<T, Fatal>;

/// `file:line: *** msg.  Stop.` or `make: *** msg.  Stop.` when there is no location.
pub fn fatal(loc: Option<&Loc>, label: &str, msg: &str) -> Fatal {
    match loc {
        Some(l) => Fatal(format!("{l}: *** {msg}.  Stop.")),
        None => Fatal(format!("{label}: *** {msg}.  Stop.")),
    }
}

pub fn error_function(loc: Option<&Loc>, label: &str, text: &str) -> Fatal {
    fatal(loc, label, text)
}

pub fn warning(loc: Option<&Loc>, label: &str, text: &str) -> String {
    match loc {
        Some(l) => format!("{l}: {text}"),
        None => format!("{label}: {text}"),
    }
}

pub fn recursive_variable(loc: Option<&Loc>, label: &str, name: &str) -> Fatal {
    fatal(loc, label, &format!("Recursive variable '{name}' references itself (eventually)"))
}

pub fn missing_separator(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "missing separator")
}

pub fn recipe_before_target(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "recipe commences before first target")
}

pub fn invalid_conditional(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "invalid syntax in conditional")
}

pub fn extraneous(loc: Option<&Loc>, label: &str, word: &str) -> Fatal {
    fatal(loc, label, &format!("extraneous '{word}'"))
}

pub fn only_one_else(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "only one 'else' per conditional")
}

pub fn missing_endif(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "missing 'endif'")
}

pub fn empty_variable_name(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "empty variable name")
}

pub fn unterminated_call(loc: Option<&Loc>, label: &str, func: &str) -> Fatal {
    fatal(loc, label, &format!("unterminated call to function '{func}': missing ')'"))
}

pub fn unterminated_reference(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "unterminated variable reference")
}

pub fn insufficient_args(loc: Option<&Loc>, label: &str, got: usize, func: &str) -> Fatal {
    fatal(loc, label, &format!("insufficient number of arguments ({got}) to function '{func}'"))
}

pub fn invalid_arg(loc: Option<&Loc>, label: &str, which: &str, func: &str, value: &str) -> Fatal {
    let shown = if value.is_empty() { "empty value".to_string() } else { format!("'{value}'") };
    fatal(loc, label, &format!("invalid {which} argument to '{func}' function: {shown}"))
}

/// Like `invalid_arg` but `tail` is printed as `'tail` (the caller supplies the closing quote and suffix).
pub fn invalid_arg_raw(loc: Option<&Loc>, label: &str, which: &str, func: &str, tail: &str) -> Fatal {
    fatal(loc, label, &format!("invalid {which} argument to '{func}' function: '{tail}"))
}

pub fn non_numeric(loc: Option<&Loc>, label: &str, which: &str, func: &str, value: &str) -> Fatal {
    let shown = if value.is_empty() { "empty value".to_string() } else { format!("'{value}'") };
    fatal(loc, label, &format!("non-numeric {which} argument to '{func}' function: {shown}"))
}

pub fn word_zero(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "first argument to 'word' function must be greater than 0")
}

pub fn wordlist_zero(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "invalid first argument to 'wordlist' function: '0'")
}

pub fn overriding_recipe(loc: &Loc, target: &str) -> String {
    format!("{loc}: warning: overriding recipe for target '{target}'")
}

pub fn ignoring_old_recipe(loc: &Loc, target: &str) -> String {
    format!("{loc}: warning: ignoring old recipe for target '{target}'")
}

pub fn overriding_group(loc: &Loc, target: &str) -> String {
    format!("{loc}: warning: overriding group membership for target '{target}'")
}

pub fn group_needs_recipe(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "grouped targets must provide a recipe")
}

pub fn both_not_intermediate(label: &str, file: &str, other: &str) -> Fatal {
    fatal(None, label, &format!("{file} cannot be both .NOTINTERMEDIATE and {other}"))
}

pub fn not_intermediate_secondary(label: &str) -> Fatal {
    fatal(None, label, ".NOTINTERMEDIATE and .SECONDARY are mutually exclusive")
}

pub fn no_such_file(label: &str, path: &str, reason: &str) -> String {
    format!("{label}: {path}: {reason}")
}

/// The system's reason for a failed file operation, without Rust's `(os error N)` suffix.
pub fn io_reason(e: &std::io::Error) -> String {
    let s = e.to_string();
    s.split(" (os error").next().unwrap_or(&s).to_string()
}

pub fn no_rule(label: &str, target: &str, needed_by: Option<&str>, stop: bool) -> String {
    let by = needed_by.map(|p| format!(", needed by '{p}'")).unwrap_or_default();
    let tail = if stop { ".  Stop." } else { "." };
    format!("{label}: *** No rule to make target '{target}'{by}{tail}")
}

pub fn default_goal_many(label: &str) -> Fatal {
    Fatal(format!("{label}: *** .DEFAULT_GOAL contains more than one target.  Stop."))
}

pub fn no_targets(label: &str) -> Fatal {
    Fatal(format!("{label}: *** No targets.  Stop."))
}

pub fn no_targets_no_makefile(label: &str) -> Fatal {
    Fatal(format!("{label}: *** No targets specified and no makefile found.  Stop."))
}

pub fn chdir_failed(label: &str, dir: &str) -> Fatal {
    Fatal(format!("{label}: *** {dir}: No such file or directory.  Stop."))
}

pub fn up_to_date(label: &str, target: &str) -> String {
    format!("{label}: '{target}' is up to date.")
}

pub fn nothing_to_be_done(label: &str, target: &str) -> String {
    format!("{label}: Nothing to be done for '{target}'.")
}

pub fn circular(label: &str, parent: &str, dep: &str) -> String {
    format!("{label}: Circular {parent} <- {dep} dependency dropped.")
}

pub fn not_remade(label: &str, target: &str) -> String {
    format!("{label}: Target '{target}' not remade because of errors.")
}

/// `what` is `Error N` or a signal description such as `Killed`.
pub fn recipe_failed(label: &str, loc: &Loc, target: &str, what: &str, ignored: bool) -> String {
    // Rules given with `-E` have no file: GNU make names them `<builtin>`.
    let named = Loc { file: "<builtin>".to_string(), line: 0 };
    let loc = if loc.file.is_empty() { &named } else { loc };
    if ignored {
        format!("{label}: [{loc}: {target}] {what} (ignored)")
    } else {
        format!("{label}: *** [{loc}: {target}] {what}")
    }
}

pub fn exec_failed(label: &str, program: &str, err: &str) -> String {
    format!("{label}: {program}: {err}")
}

pub fn entering(label: &str, dir: &str) -> String {
    format!("{label}: Entering directory '{dir}'")
}

pub fn leaving(label: &str, dir: &str) -> String {
    format!("{label}: Leaving directory '{dir}'")
}

pub fn invalid_option(argv0: &str, opt: &str) -> String {
    format!("{argv0}: invalid option -- '{opt}'")
}

pub fn unrecognized_option(argv0: &str, opt: &str) -> String {
    format!("{argv0}: unrecognized option '{opt}'")
}

pub fn option_needs_argument(argv0: &str, opt: &str) -> String {
    format!("{argv0}: option requires an argument -- '{opt}'")
}

pub fn empty_option_argument(label: &str, opt: char) -> String {
    format!("{label}: the '-{opt}' option requires a non-empty string argument")
}

pub fn long_option_needs_argument(argv0: &str, opt: &str) -> String {
    format!("{argv0}: option '--{opt}' requires an argument")
}

pub fn unsupported_option(label: &str, opt: &str) -> String {
    format!("{label}: option '{opt}' is not implemented yet")
}

pub fn mixed_colons(loc: Option<&Loc>, label: &str, target: &str) -> Fatal {
    fatal(loc, label, &format!("target file '{target}' has both : and :: entries"))
}

pub fn not_implemented(loc: Option<&Loc>, label: &str, what: &str) -> Fatal {
    fatal(loc, label, &format!("{what}: not implemented yet"))
}

/// Usage text after the `Usage:` line. Option names follow GNU make (they are the interface); the
/// descriptions are our own words, not GNU's text: nothing parses `--help`.
pub const USAGE_BODY: &str = r#"Options:
  -b, -m                      Accepted and ignored.
  -B, --always-make           Treat every target as out of date.
  -C DIR, --directory=DIR     Change to DIR first.
  -d                          Debug output (all categories).
  --debug[=FLAGS]             Debug output for the given categories.
  -e, --environment-overrides
                              Let the environment win over makefile assignments.
  -E STRING, --eval=STRING    Parse STRING as makefile text.
  -f FILE, --file=FILE, --makefile=FILE
                              Use FILE as a makefile.
  -h, --help                  Show this help and exit.
  -i, --ignore-errors         Continue after failing recipe lines.
  -I DIR, --include-dir=DIR   Look in DIR for included makefiles.
  -j [N], --jobs[=N]          Run up to N jobs in parallel (no N: no limit).
  --jobserver-style=STYLE     Choose the jobserver style.
  -k, --keep-going            Build what can be built after an error.
  -l [N], --load-average[=N], --max-load[=N]
                              Start no new parallel job while load is above N.
  -L, --check-symlink-times   Use the newest mtime of a symlink and its target.
  -n, --just-print, --dry-run, --recon
                              Print recipes without running them.
  -o FILE, --old-file=FILE, --assume-old=FILE
                              Treat FILE as old; never rebuild it.
  -O[TYPE], --output-sync[=TYPE]
                              Group the output of parallel jobs by TYPE.
  -p, --print-data-base       Print rules and variables.
  -q, --question              Run nothing; exit status tells whether all is up to date.
  -r, --no-builtin-rules      No built-in implicit rules.
  -R, --no-builtin-variables  No built-in variables.
  --shuffle[={SEED|random|reverse|none}]
                              Change the order of prerequisites and goals.
  -s, --silent, --quiet       Do not echo recipe lines.
  --no-silent                 Echo recipe lines (cancels -s).
  -S, --no-keep-going, --stop
                              Cancel -k.
  -t, --touch                 Touch targets instead of running recipes.
  --trace                     Explain why each target is rebuilt.
  -v, --version               Show version and exit.
  -w, --print-directory       Print the working directory on entry and exit.
  --no-print-directory        Cancel -w.
  -W FILE, --what-if=FILE, --new-file=FILE, --assume-new=FILE
                              Treat FILE as just modified.
  --warn-undefined-variables  Warn on references to undefined variables.

Report bugs at https://github.com/iterum-rs/make/issues
"#;

pub fn usage(prog: &str) -> String {
    format!("Usage: {prog} [options] [target] ...\n{USAGE_BODY}")
}

/// The first line starts with "GNU Make X.Y.Z" because scripts and GNU's test driver look for it, then says
/// plainly that this is not GNU make.
pub const VERSION: &str = "GNU Make 4.4.1 compatible (iterum-make 0.0.0)\n\
Clean-room rewrite in Rust; not GNU make.\n\
License MIT.\n";

pub fn missing_endef(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "missing 'endef', unterminated 'define'")
}

pub fn include_missing(loc: &Loc, name: &str, reason: &str) -> String {
    format!("{loc}: {name}: {reason}")
}

pub fn failed_remake(loc: &Loc, name: &str) -> String {
    format!("{loc}: Failed to remake makefile '{name}'.")
}

pub fn static_mismatch(loc: &Loc, target: &str) -> String {
    format!("{loc}: target '{target}' doesn't match the target pattern")
}

pub fn extraneous_text(loc: &Loc, directive: &str) -> String {
    format!("{loc}: extraneous text after '{directive}' directive")
}

pub fn file_invalid_op(loc: Option<&Loc>, label: &str, op: &str) -> Fatal {
    fatal(loc, label, &format!("file: invalid file operation: {op}"))
}

pub fn file_missing_name(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "file: missing filename")
}

pub fn file_too_many(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "file: too many arguments")
}

pub fn file_io(loc: Option<&Loc>, label: &str, what: &str, name: &str, e: &std::io::Error) -> Fatal {
    let s = e.to_string();
    let msg = s.find(" (os error").map_or(s.as_str(), |p| &s[..p]);
    fatal(loc, label, &format!("{what}: {name}: {msg}"))
}

pub fn mixed_implicit(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "mixed implicit and normal rules")
}

pub fn static_no_percent(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "target pattern contains no '%'")
}

pub fn static_missing_pattern(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "missing target pattern")
}
