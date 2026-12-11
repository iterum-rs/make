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
    fatal(loc, label, &format!("invalid {which} argument to '{func}' function: '{value}'"))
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

pub fn no_such_file(label: &str, path: &str) -> String {
    format!("{label}: {path}: No such file or directory")
}

pub fn no_rule(label: &str, target: &str, needed_by: Option<&str>, stop: bool) -> String {
    let by = needed_by.map(|p| format!(", needed by '{p}'")).unwrap_or_default();
    let tail = if stop { ".  Stop." } else { "." };
    format!("{label}: *** No rule to make target '{target}'{by}{tail}")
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

pub fn long_option_needs_argument(argv0: &str, opt: &str) -> String {
    format!("{argv0}: option '--{opt}' requires an argument")
}

pub fn unsupported_option(label: &str, opt: &str) -> String {
    format!("{label}: option '{opt}' is not implemented yet")
}

pub fn not_implemented(loc: Option<&Loc>, label: &str, what: &str) -> Fatal {
    fatal(loc, label, &format!("{what}: not implemented yet"))
}

/// Usage text as printed by GNU make 4.4.1 (observed output), after the `Usage:` line.
pub const USAGE_BODY: &str = r#"Options:
  -b, -m                      Ignored for compatibility.
  -B, --always-make           Unconditionally make all targets.
  -C DIRECTORY, --directory=DIRECTORY
                              Change to DIRECTORY before doing anything.
  -d                          Print lots of debugging information.
  --debug[=FLAGS]             Print various types of debugging information.
  -e, --environment-overrides
                              Environment variables override makefiles.
  -E STRING, --eval=STRING    Evaluate STRING as a makefile statement.
  -f FILE, --file=FILE, --makefile=FILE
                              Read FILE as a makefile.
  -h, --help                  Print this message and exit.
  -i, --ignore-errors         Ignore errors from recipes.
  -I DIRECTORY, --include-dir=DIRECTORY
                              Search DIRECTORY for included makefiles.
  -j [N], --jobs[=N]          Allow N jobs at once; infinite jobs with no arg.
  --jobserver-style=STYLE     Select the style of jobserver to use.
  -k, --keep-going            Keep going when some targets can't be made.
  -l [N], --load-average[=N], --max-load[=N]
                              Don't start multiple jobs unless load is below N.
  -L, --check-symlink-times   Use the latest mtime between symlinks and target.
  -n, --just-print, --dry-run, --recon
                              Don't actually run any recipe; just print them.
  -o FILE, --old-file=FILE, --assume-old=FILE
                              Consider FILE to be very old and don't remake it.
  -O[TYPE], --output-sync[=TYPE]
                              Synchronize output of parallel jobs by TYPE.
  -p, --print-data-base       Print make's internal database.
  -q, --question              Run no recipe; exit status says if up to date.
  -r, --no-builtin-rules      Disable the built-in implicit rules.
  -R, --no-builtin-variables  Disable the built-in variable settings.
  --shuffle[={SEED|random|reverse|none}]
                              Perform shuffle of prerequisites and goals.
  -s, --silent, --quiet       Don't echo recipes.
  --no-silent                 Echo recipes (disable --silent mode).
  -S, --no-keep-going, --stop
                              Turns off -k.
  -t, --touch                 Touch targets instead of remaking them.
  --trace                     Print tracing information.
  -v, --version               Print the version number of make and exit.
  -w, --print-directory       Print the current directory.
  --no-print-directory        Turn off -w, even if it was turned on implicitly.
  -W FILE, --what-if=FILE, --new-file=FILE, --assume-new=FILE
                              Consider FILE to be infinitely new.
  --warn-undefined-variables  Warn when an undefined variable is referenced.

This program built for x86_64-pc-linux-gnu
Report bugs to <bug-make@gnu.org>
"#;

pub fn usage(prog: &str) -> String {
    format!("Usage: {prog} [options] [target] ...\n{USAGE_BODY}")
}

pub const VERSION: &str = "iterum-make 0.0.0 (clean-room rewrite of GNU make; targets GNU make 4.4.1 behaviour)\n\
License MIT.\n";

pub fn missing_endef(loc: Option<&Loc>, label: &str) -> Fatal {
    fatal(loc, label, "missing 'endef', unterminated 'define'")
}
