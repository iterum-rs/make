//! Command-line parsing (GNU getopt-like: clustered short options, `--long[=value]`, permutation).

use crate::messages;

#[derive(Default, Debug, Clone)]
pub struct Options {
    pub files: Vec<String>,
    pub dirs: Vec<String>,
    pub goals: Vec<String>,
    /// `NAME=value` style arguments, verbatim (parsed later like makefile assignments).
    pub assignments: Vec<String>,
    /// Each command-line variable as its definition ended up (`NAME=value`, `NAME:=value`), for `MAKEFLAGS`.
    pub canonical: std::collections::HashMap<String, String>,
    pub dry_run: bool,
    pub question: bool,
    pub silent: bool,
    pub keep_going: bool,
    /// `-S` / `--no-keep-going` given explicitly (listed in `MAKEFLAGS`).
    pub stop: bool,
    pub ignore_errors: bool,
    pub env_override: bool,
    pub no_builtin_rules: bool,
    pub no_builtin_vars: bool,
    pub always_make: bool,
    /// `--trace`: explain why each target is rebuilt and echo every recipe line.
    pub trace: bool,
    pub print_directory: bool,
    pub no_print_directory: bool,
    pub no_silent: bool,
    pub touch: bool,
    pub warn_undefined: bool,
    /// `-d` / `-L` letters (listed in `MAKEFLAGS`; debugging output and symlink times are not implemented).
    pub debug: bool,
    pub check_symlinks: bool,
    /// `-E STRING` / `--eval=STRING`, in order.
    pub evals: Vec<String>,
    /// `--shuffle`: `reverse` or a numeric seed (`none` clears it).
    pub shuffle: Option<String>,
    /// `-W FILE`: files treated as infinitely new.
    pub what_if: Vec<String>,
    /// `-o FILE`: files treated as very old, never remade.
    pub old_files: Vec<String>,
    /// `-I DIR` directories, in order.
    pub include_dirs: Vec<String>,
    pub version: bool,
    pub help: bool,
}

pub enum CliError {
    /// Message to print on stderr, followed by the usage text.
    Usage(String),
    /// Message to print on stderr only.
    Plain(String),
}

impl Options {
    /// Flag letters in the order GNU make lists them in `MAKEFLAGS`.
    pub fn flag_letters(&self) -> String {
        let mut s = String::new();
        let table = [
            (self.always_make, 'B'),
            (self.debug, 'd'),
            (self.env_override, 'e'),
            (self.ignore_errors, 'i'),
            (self.keep_going, 'k'),
            (self.check_symlinks, 'L'),
            (self.dry_run, 'n'),
            (self.question, 'q'),
            (self.no_builtin_rules, 'r'),
            (self.no_builtin_vars, 'R'),
            (self.silent, 's'),
            (self.stop, 'S'),
            (self.touch, 't'),
            (self.print_directory, 'w'),
        ];
        for (on, c) in table {
            if on {
                s.push(c);
            }
        }
        s
    }

    /// Long options and `-I` words that follow the letters in `MAKEFLAGS`.
    fn extra_words(&self) -> Vec<String> {
        let mut v: Vec<String> = self.include_dirs.iter().map(|d| format!("-I{d}")).collect();
        if self.trace {
            v.push("--trace".to_string());
        }
        if self.no_print_directory {
            v.push("--no-print-directory".to_string());
        }
        if self.warn_undefined {
            v.push("--warn-undefined-variables".to_string());
        }
        if self.no_silent {
            v.push("--no-silent".to_string());
        }
        if let Some(s) = &self.shuffle {
            v.push(format!("--shuffle={s}"));
        }
        v
    }

    /// The `--eval=` words, as held by the hidden variable `-*-eval-flags-*-` (`$` doubled, spaces escaped).
    pub fn eval_flags(&self) -> String {
        let esc = |e: &String| e.replace('\\', "\\\\").replace(' ', "\\ ").replace('$', "$$");
        self.evals.iter().map(|e| format!("--eval={}", esc(e))).collect::<Vec<_>>().join(" ")
    }

    /// Command-line assignments as `MAKEFLAGS` lists them: each name at the place of its first definition and
    /// with its last value, newest name first.
    fn flag_assignments(&self) -> Vec<String> {
        let name_of = |a: &String| crate::reader::split_assignment(a).map(|(l, _, _)| l.trim().to_string());
        let mut names: Vec<Option<String>> = Vec::new();
        let mut out: Vec<String> = Vec::new();
        for a in &self.assignments {
            let n = name_of(a);
            // Once the variables are defined, GNU make lists what they ended up as.
            let a = n.as_ref().and_then(|n| self.canonical.get(n)).unwrap_or(a);
            match names.iter().position(|m| *m == n) {
                Some(i) => out[i] = a.clone(),
                None => {
                    names.push(n);
                    out.push(a.clone());
                }
            }
        }
        out.reverse();
        out
    }

    /// The value of the `MAKEFLAGS` variable (and of the environment variable passed to recipes).
    pub fn makeflags(&self) -> String {
        let mut s = self.flag_letters();
        for w in self.extra_words() {
            s.push(' ');
            s.push_str(&w);
        }
        if !self.evals.is_empty() {
            s.push_str(" $(-*-eval-flags-*-)");
        }
        let assigns = self.flag_assignments();
        if !assigns.is_empty() {
            let esc: Vec<String> = assigns.iter().map(|a| a.replace('\\', "\\\\").replace(' ', "\\ ").replace('$', "$$$$")).collect();
            s.push_str(" -- ");
            s.push_str(&esc.join(" "));
        }
        s
    }

    /// The command-line definitions as `MAKEOVERRIDES` lists them.
    pub fn overrides(&self) -> String {
        self.flag_assignments().iter().map(|a| a.replace('\\', "\\\\").replace(' ', "\\ ")).collect::<Vec<_>>().join(" ").replace('$', "$$")
    }

    /// The value of `MFLAGS`.
    pub fn mflags(&self) -> String {
        let letters = self.flag_letters();
        let mut parts = Vec::new();
        if !letters.is_empty() {
            parts.push(format!("-{letters}"));
        }
        parts.extend(self.extra_words());
        parts.join(" ")
    }
}

/// Options inherited through the `MAKEFLAGS` environment variable (manual 5.7.3). A first word without a
/// dash and without `=` is a cluster of letters; `--` introduces variable assignments.
pub fn parse_env_flags(value: &str, label: &str) -> Options {
    parse_env_flags_onto(Options::default(), value, label).unwrap_or_default()
}

/// Like `parse_env_flags`, on top of existing options; an invalid option is an error.
pub fn parse_env_flags_onto(base: Options, value: &str, label: &str) -> Result<Options, CliError> {
    let (files, dirs, goals) = (base.files.len(), base.dirs.len(), base.goals.len());
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some(&n) if n == ' ' || n == '\\') => {
                cur.push(chars.next().unwrap_or(' '));
                have = true;
            }
            c if c.is_whitespace() => {
                if have {
                    words.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            c => {
                cur.push(c);
                have = true;
            }
        }
    }
    if have {
        words.push(cur);
    }
    if let Some(first) = words.first_mut() {
        if !first.starts_with('-') && !first.contains('=') {
            first.insert(0, '-');
        }
    }
    let mut argv = vec![String::new()];
    argv.extend(words);
    let n_evals = base.evals.len();
    let n_assigns = base.assignments.len();
    let mut o = parse_onto(base, &argv, label)?;
    for e in o.evals.iter_mut().skip(n_evals) {
        *e = e.replace("$$", "$");
    }
    for a in o.assignments.iter_mut().skip(n_assigns) {
        *a = a.replace("$$", "$");
    }
    o.files.truncate(files);
    o.dirs.truncate(dirs);
    o.goals.truncate(goals);
    Ok(o)
}

/// `--shuffle[=MODE]`: `reverse`, a numeric seed, `random` (or no mode: a fresh seed) or `none`.
fn parse_shuffle(value: Option<&str>, argv0: &str, label: &str) -> Result<Option<String>, CliError> {
    let fresh = || {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() ^ std::process::id());
        Some((t % 2_000_000_000).to_string())
    };
    let lower = value.map(str::to_ascii_lowercase);
    match lower.as_deref() {
        None | Some("random") => Ok(fresh()),
        Some("") => Err(CliError::Usage(format!("{argv0}: the '--shuffle' option requires a non-empty string argument"))),
        Some("none") => Ok(None),
        Some("reverse") => Ok(Some("reverse".to_string())),
        Some("identity") => Ok(Some("identity".to_string())),
        Some(v) => match v.parse::<i64>() {
            Ok(n) => Ok(Some(n.to_string())),
            Err(_) => Err(CliError::Plain(format!("{label}: *** invalid shuffle mode: Invalid value: '{}'.  Stop.", value.unwrap_or(v)))),
        },
    }
}

const LONG_OPTIONS: &[&str] = &[
    "always-make", "assume-new", "assume-old", "check-symlink-times", "debug", "directory", "dry-run",
    "environment-overrides", "eval", "file", "help", "ignore-errors", "include-dir", "jobs", "jobserver-auth",
    "jobserver-fds", "jobserver-style", "just-print", "keep-going", "load-average", "makefile", "max-load",
    "new-file", "no-builtin-rules", "no-builtin-variables", "no-keep-going", "no-print-directory", "no-silent",
    "old-file", "output-sync", "print-data-base", "print-directory", "question", "quiet", "recon", "shuffle",
    "silent", "stop", "touch", "trace", "version", "warn-undefined-variables", "what-if",
];

/// getopt-style long option lookup: an exact name, or a unique prefix. Unknown names are returned as they are.
fn resolve_long(name: &str, argv0: &str) -> Result<String, CliError> {
    if name.is_empty() || LONG_OPTIONS.contains(&name) {
        return Ok(name.to_string());
    }
    let hits: Vec<&&str> = LONG_OPTIONS.iter().filter(|o| o.starts_with(name)).collect();
    match hits.as_slice() {
        [] => Ok(name.to_string()),
        [one] => Ok((**one).to_string()),
        many => {
            let list: Vec<String> = many.iter().map(|o| format!("'--{o}'")).collect();
            Err(CliError::Usage(format!("{argv0}: option '--{name}' is ambiguous; possibilities: {}", list.join(" "))))
        }
    }
}

/// A load average given as a separate argument: digits with at most one decimal point.
fn is_load_number(v: &str) -> bool {
    !v.is_empty() && v.chars().any(|c| c.is_ascii_digit()) && v.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn is_positive(v: &str) -> bool {
    v.chars().all(|c| c.is_ascii_digit()) && v.parse::<u64>().is_ok_and(|n| n > 0)
}

fn jobs_error(argv0: &str) -> CliError {
    CliError::Usage(format!("{argv0}: the '-j' option requires a positive integer argument"))
}

fn check_output_sync(v: &str, label: &str) -> Result<(), CliError> {
    if matches!(v, "none" | "line" | "target" | "recurse") {
        Ok(())
    } else {
        Err(CliError::Plain(format!("{label}: *** unknown output-sync type '{v}'.  Stop.")))
    }
}

/// `--debug=FLAGS`: only the first letter of each flag counts.
fn check_debug(v: &str, label: &str) -> Result<(), CliError> {
    for tok in v.split([',', ' ']).filter(|t| !t.is_empty()) {
        if !tok.chars().next().is_some_and(|c| "abijmnpvwABIJMNPVW".contains(c)) {
            return Err(CliError::Plain(format!("{label}: *** unknown debug level specification '{tok}'.  Stop.")));
        }
    }
    Ok(())
}

/// Whether an argument is a variable assignment (`NAME=value`, `NAME:=value`, ...).
pub fn is_assignment(arg: &str) -> bool {
    crate::reader::split_assignment(arg).is_some()
}

pub fn parse(argv: &[String], label: &str) -> Result<Options, CliError> {
    parse_onto(Options::default(), argv, label)
}

/// Parse `argv` on top of options inherited from `MAKEFLAGS`.
pub fn parse_onto(base: Options, argv: &[String], label: &str) -> Result<Options, CliError> {
    let argv0 = argv.first().cloned().unwrap_or_else(|| "make".into());
    let mut o = base;
    let mut i = 1;
    let mut only_goals = false;
    while i < argv.len() {
        let a = &argv[i];
        i += 1;
        if only_goals || a == "-" || !a.starts_with('-') {
            if is_assignment(a) {
                o.assignments.push(a.clone());
            } else if a != "-" {
                // A lone `-` names no goal (observed on GNU make).
                o.goals.push(a.clone());
            }
            continue;
        }
        if a == "--" {
            only_goals = true;
            continue;
        }
        if let Some(long) = a.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            let name = resolve_long(name, &argv0)?;
            let name = name.as_str();
            let mut need = |o: &mut Vec<String>| -> Result<(), CliError> {
                let v = match value.clone() {
                    Some(v) => v,
                    None => {
                        if i < argv.len() {
                            i += 1;
                            argv[i - 1].clone()
                        } else {
                            return Err(CliError::Usage(messages::long_option_needs_argument(&argv0, name)));
                        }
                    }
                };
                if v.is_empty() {
                    let short = match name {
                        "file" | "makefile" => 'f',
                        "eval" => 'E',
                        "what-if" | "new-file" | "assume-new" => 'W',
                        "old-file" | "assume-old" => 'o',
                        "directory" => 'C',
                        _ => 'I',
                    };
                    return Err(CliError::Usage(messages::empty_option_argument(&argv0, short)));
                }
                o.push(v);
                Ok(())
            };
            match name {
                "file" | "makefile" => need(&mut o.files)?,
                "eval" => need(&mut o.evals)?,
                "what-if" | "new-file" | "assume-new" => need(&mut o.what_if)?,
                "old-file" | "assume-old" => need(&mut o.old_files)?,
                "touch" => o.touch = true,
                "warn-undefined-variables" => o.warn_undefined = true,
                "shuffle" => o.shuffle = parse_shuffle(value.as_deref(), &argv0, label)?,
                "directory" => need(&mut o.dirs)?,
                "include-dir" => {
                    let before = o.include_dirs.len();
                    need(&mut o.include_dirs)?;
                    if let Some(d) = o.include_dirs.get_mut(before) {
                        *d = crate::reader::norm_name(d);
                    }
                }
                "question" => o.question = true,
                "just-print" | "dry-run" | "recon" => o.dry_run = true,
                "silent" | "quiet" => {
                    o.silent = true;
                    o.no_silent = false;
                }
                "no-silent" => {
                    o.silent = false;
                    o.no_silent = true;
                }
                "jobserver-auth" | "jobserver-fds" => {}
                "keep-going" => {
                    o.keep_going = true;
                    o.stop = false;
                }
                "no-keep-going" | "stop" => {
                    o.keep_going = false;
                    o.stop = true;
                }
                "ignore-errors" => o.ignore_errors = true,
                "environment-overrides" => o.env_override = true,
                "no-builtin-rules" => o.no_builtin_rules = true,
                "no-builtin-variables" => {
                    o.no_builtin_vars = true;
                    o.no_builtin_rules = true;
                }
                "always-make" => o.always_make = true,
                "print-directory" => {
                    o.print_directory = true;
                    o.no_print_directory = false;
                }
                "no-print-directory" => {
                    o.print_directory = false;
                    o.no_print_directory = true;
                }
                "version" => o.version = true,
                "help" => o.help = true,
                // TODO(milestone 2+): parallelism is accepted and ignored (serial execution is a valid schedule).
                "jobs" => {
                    match &value {
                        Some(v) if !is_positive(v) => return Err(jobs_error(&argv0)),
                        Some(_) => {}
                        None => {
                            if i < argv.len() && !argv[i].is_empty() && argv[i].chars().all(|d| d.is_ascii_digit()) {
                                if !is_positive(&argv[i]) {
                                    return Err(jobs_error(&argv0));
                                }
                                i += 1;
                            }
                        }
                    }
                }
                // Accepted without effect for now (output is not interleaved by a serial build).
                "output-sync" => {
                    if let Some(v) = &value {
                        check_output_sync(v, label)?;
                    }
                }
                "debug" => {
                    if let Some(v) = &value {
                        check_debug(v, label)?;
                    }
                }
                "trace" => o.trace = true,
                "check-symlink-times" => o.check_symlinks = true,
                "load-average" | "max-load" => {
                    if value.is_none() && i < argv.len() && is_load_number(&argv[i]) {
                        i += 1;
                    }
                }
                "jobserver-style" => {
                    if value.is_none() {
                        i += 1;
                    }
                }
                "print-data-base" => {
                    return Err(CliError::Plain(messages::unsupported_option(label, &format!("--{name}"))));
                }
                _ => return Err(CliError::Usage(messages::unrecognized_option(&argv0, a))),
            }
            continue;
        }
        // Clustered short options.
        let chars: Vec<char> = a[1..].chars().collect();
        let mut k = 0;
        while k < chars.len() {
            let c = chars[k];
            k += 1;
            let takes_arg = matches!(c, 'f' | 'C' | 'I' | 'o' | 'W' | 'E');
            if takes_arg {
                let rest: String = chars[k..].iter().collect();
                let v = if !rest.is_empty() {
                    rest
                } else if i < argv.len() {
                    i += 1;
                    argv[i - 1].clone()
                } else {
                    return Err(CliError::Usage(messages::option_needs_argument(&argv0, &c.to_string())));
                };
                if v.is_empty() {
                    return Err(CliError::Usage(messages::empty_option_argument(&argv0, c)));
                }
                match c {
                    'f' => o.files.push(v),
                    'C' => o.dirs.push(v),
                    'I' => o.include_dirs.push(crate::reader::norm_name(&v)),
                    'E' => o.evals.push(v),
                    'W' => o.what_if.push(v),
                    'o' => o.old_files.push(v),
                    _ => return Err(CliError::Plain(messages::unsupported_option(label, &format!("-{c}")))),
                }
                break;
            }
            match c {
                'n' => o.dry_run = true,
                's' => {
                    o.silent = true;
                    o.no_silent = false;
                }
                'k' => {
                    o.keep_going = true;
                    o.stop = false;
                }
                'S' => {
                    o.keep_going = false;
                    o.stop = true;
                }
                'i' => o.ignore_errors = true,
                'e' => o.env_override = true,
                'r' => o.no_builtin_rules = true,
                'R' => {
                    o.no_builtin_vars = true;
                    o.no_builtin_rules = true;
                }
                'B' => o.always_make = true,
                'w' => {
                    o.print_directory = true;
                    o.no_print_directory = false;
                }
                't' => o.touch = true,
                'L' => o.check_symlinks = true,
                'v' => o.version = true,
                'h' => o.help = true,
                'b' | 'm' => {}
                // `-j [N]` and `-l [N]` take an optional argument; parallelism is ignored for now (TODO).
                'j' => {
                    let rest: String = chars[k..].iter().collect();
                    if !rest.is_empty() {
                        if !is_positive(&rest) {
                            return Err(jobs_error(&argv0));
                        }
                    } else if i < argv.len() && !argv[i].is_empty() && argv[i].chars().all(|d| d.is_ascii_digit()) {
                        if !is_positive(&argv[i]) {
                            return Err(jobs_error(&argv0));
                        }
                        i += 1;
                    }
                    break;
                }
                'l' => {
                    if k >= chars.len() && i < argv.len() && is_load_number(&argv[i]) {
                        i += 1;
                    }
                    break;
                }
                // `-O[TYPE]` takes its argument attached; `-d` debug output is not produced yet.
                'd' => o.debug = true,
                'O' => {
                    let rest: String = chars[k..].iter().collect();
                    if !rest.is_empty() {
                        check_output_sync(&rest, label)?;
                    }
                    break;
                }
                'q' => o.question = true,
                'p' => {
                    return Err(CliError::Plain(messages::unsupported_option(label, &format!("-{c}"))));
                }
                _ => return Err(CliError::Usage(messages::invalid_option(&argv0, &c.to_string()))),
            }
        }
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Options {
        let v: Vec<String> = std::iter::once("make").chain(args.iter().copied()).map(String::from).collect();
        parse(&v, "make").ok().unwrap()
    }

    #[test]
    fn clusters_and_goals() {
        let o = p(&["-ksf", "mk", "all", "X=1", "-n"]);
        assert!(o.keep_going && o.silent && o.dry_run);
        assert_eq!(o.files, vec!["mk"]);
        assert_eq!(o.goals, vec!["all"]);
        assert_eq!(o.assignments, vec!["X=1"]);
        assert_eq!(o.flag_letters(), "kns");
    }

    #[test]
    fn inherited_makeflags() {
        let o = parse_env_flags("kn --no-print-directory -Ia -- X=a\\ b V=1", "make");
        assert!(o.keep_going && o.dry_run && o.no_print_directory);
        assert_eq!(o.include_dirs, vec!["a"]);
        assert_eq!(o.assignments, vec!["X=a b", "V=1"]);
        assert_eq!(o.makeflags(), "kn -Ia --no-print-directory -- V=1 X=a\\ b");
        assert_eq!(o.mflags(), "-kn -Ia --no-print-directory");
    }

    #[test]
    fn long_options() {
        let o = p(&["--file=a", "--directory", "d", "--just-print"]);
        assert_eq!(o.files, vec!["a"]);
        assert_eq!(o.dirs, vec!["d"]);
        assert!(o.dry_run);
    }
}
