//! Differential harness: runs every case in `tests/cases` through GNU make and through the program
//! under test, and compares exit status, stdout, stderr and (optionally) the resulting file tree.

use serde::Deserialize;
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const DEFAULT_ORACLE: &str = "/usr/bin/make";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct CaseConfig {
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    compare_tree: bool,
    /// Compare only the first line of standard error (our usage text differs from GNU's on purpose).
    #[serde(default)]
    stderr_first_line: bool,
    /// Text fed to the standard input of the run (nothing by default).
    #[serde(default)]
    stdin: String,
    #[serde(default)]
    #[allow(dead_code)]
    description: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    status: String,
    stdout: String,
    stderr: String,
    tree: Option<String>,
}

/// Replace the absolute scratch directory with `<DIR>`.
fn normalize(text: &str, dir: &Path) -> String {
    let text = text.replace(&*dir.to_string_lossy(), "<DIR>");
    // The temporary file a makefile read from standard input is named after has a random name.
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(i) = rest.find("/tmp/Gm") {
        out.push_str(&rest[..i]);
        out.push_str("<STDIN-MAKEFILE>");
        let tail = &rest[i + "/tmp/Gm".len()..];
        let n = tail.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(tail.len());
        rest = &tail[n..];
    }
    out.push_str(rest);
    out
}

/// Verdict of one case against the known-failures list.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Pass,
    Fail,
    Xfail,
    Xpass,
}

fn verdict(passed: bool, known: bool) -> Verdict {
    match (passed, known) {
        (true, false) => Verdict::Pass,
        (false, false) => Verdict::Fail,
        (false, true) => Verdict::Xfail,
        (true, true) => Verdict::Xpass,
    }
}

fn parse_known(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if src.file_name().is_some() && name == "case.toml" && entry.path().parent() == Some(src) {
            continue;
        }
        let to = dst.join(&name);
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
            // Keep modification times: some cases depend on them.
            if let Ok(t) = entry.metadata().and_then(|m| m.modified())
                && let Ok(f) = fs::OpenOptions::new().write(true).open(&to)
            {
                let _ = f.set_modified(t);
            }
        }
    }
    Ok(())
}

fn tree_listing(root: &Path, dir: &Path, out: &mut String) {
    let mut entries: Vec<_> = fs::read_dir(dir).map(|r| r.flatten().collect()).unwrap_or_default();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
        if p.is_dir() {
            out.push_str(&format!("== {rel}/\n"));
            tree_listing(root, &p, out);
        } else {
            let content = fs::read(&p).unwrap_or_default();
            out.push_str(&format!("== {rel}\n{}\n", String::from_utf8_lossy(&content)));
        }
    }
}

/// Both programs are started with `argv[0] = "make"`, so `$(MAKE)` reads `make` in both runs; `path` is the
/// `PATH` of the run: for the program under test its first entry is a directory holding a `make` symlink to it.
fn run_one(program: &Path, path: &str, dir: &Path, cfg: &CaseConfig) -> Outcome {
    use std::os::unix::process::CommandExt;
    let mut cmd = Command::new(program);
    cmd.arg0("make")
        .args(&cfg.args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", path)
        .env("LC_ALL", "C")
        .envs(&cfg.env)
        .stdin(if cfg.stdin.is_empty() { Stdio::null() } else { Stdio::piped() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Outcome {
                status: format!("spawn error: {e}"),
                stdout: String::new(),
                stderr: String::new(),
                tree: None,
            };
        }
    };
    if let Some(mut si) = child.stdin.take() {
        let _ = std::io::Write::write_all(&mut si, cfg.stdin.as_bytes());
    }
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t1 = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let t2 = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break format!("{s}"),
            Ok(None) if start.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                break "timeout (10 s)".to_string();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => break format!("wait error: {e}"),
        }
    };
    let stdout = String::from_utf8_lossy(&t1.join().unwrap_or_default()).into_owned();
    let mut stderr = String::from_utf8_lossy(&t2.join().unwrap_or_default()).into_owned();
    if cfg.stderr_first_line {
        stderr = stderr.lines().next().unwrap_or("").to_string();
    }
    let tree = if cfg.compare_tree {
        let mut s = String::new();
        tree_listing(dir, dir, &mut s);
        Some(normalize(&s, dir))
    } else {
        None
    };
    Outcome { status, stdout: normalize(&stdout, dir), stderr: normalize(&stderr, dir), tree }
}

/// Minimal line diff (LCS) printed in unified-like form.
fn line_diff(a: &str, b: &str) -> String {
    let a: Vec<&str> = a.lines().collect();
    let b: Vec<&str> = b.lines().collect();
    let mut lcs = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = String::new();
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.push_str(&format!("  {}\n", a[i]));
            i += 1;
            j += 1;
        } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
            out.push_str(&format!("+ {}\n", b[j]));
            j += 1;
        } else {
            out.push_str(&format!("- {}\n", a[i]));
            i += 1;
        }
    }
    out
}

fn describe_diff(gnu: &Outcome, iut: &Outcome) -> String {
    let mut s = String::new();
    if gnu.status != iut.status {
        s.push_str(&format!("--- exit status\n- {}\n+ {}\n", gnu.status, iut.status));
    }
    if gnu.stdout != iut.stdout {
        s.push_str(&format!("--- stdout (- GNU make, + under test)\n{}", line_diff(&gnu.stdout, &iut.stdout)));
    }
    if gnu.stderr != iut.stderr {
        s.push_str(&format!("--- stderr (- GNU make, + under test)\n{}", line_diff(&gnu.stderr, &iut.stderr)));
    }
    if gnu.tree != iut.tree {
        s.push_str(&format!(
            "--- file tree (- GNU make, + under test)\n{}",
            line_diff(gnu.tree.as_deref().unwrap_or(""), iut.tree.as_deref().unwrap_or(""))
        ));
    }
    s
}

fn run_case(case_dir: &Path, name: &str, program: &Path, oracle: &Path, scratch: &Path) -> Result<(bool, String), String> {
    let cfg_text = fs::read_to_string(case_dir.join("case.toml")).map_err(|e| format!("case.toml: {e}"))?;
    let cfg: CaseConfig = toml::from_str(&cfg_text).map_err(|e| format!("case.toml: {e}"))?;
    let root = scratch.join(name);
    let (gdir, idir, bin) = (root.join("gnu"), root.join("iut"), root.join("bin"));
    copy_dir(case_dir, &gdir).map_err(|e| e.to_string())?;
    copy_dir(case_dir, &idir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let link = bin.join("make");
    std::os::unix::fs::symlink(program, &link).map_err(|e| e.to_string())?;
    let gnu = run_one(oracle, "/usr/bin:/bin", &gdir, &cfg);
    let iut_path = format!("{}:/usr/bin:/bin", bin.display());
    let iut = run_one(&link, &iut_path, &idir, &cfg);
    let _ = fs::remove_dir_all(&root);
    if gnu == iut { Ok((true, String::new())) } else { Ok((false, describe_diff(&gnu, &iut))) }
}

struct Options {
    program: PathBuf,
    oracle: PathBuf,
    filter: Option<String>,
    update: bool,
    verbose: bool,
}

fn parse_args() -> Result<Options, String> {
    let mut o = Options { program: PathBuf::new(), oracle: PathBuf::from(DEFAULT_ORACLE), filter: None, update: false, verbose: false };
    let mut custom = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--make-under-test" => custom = Some(it.next().ok_or("--make-under-test needs a path")?),
            "--oracle" => o.oracle = PathBuf::from(it.next().ok_or("--oracle needs a path")?),
            "--filter" => o.filter = Some(it.next().ok_or("--filter needs a value")?),
            "--update-known-failures" => o.update = true,
            "-v" => o.verbose = true,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    o.program = match custom {
        Some(p) => fs::canonicalize(&p).map_err(|e| format!("{p}: {e}"))?,
        None => {
            let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/iterum-make");
            fs::canonicalize(&p).map_err(|_| {
                format!("{} not found: run `cargo build -p iterum-make` first", p.display())
            })?
        }
    };
    Ok(o)
}

fn main() -> ExitCode {
    let opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("difftest: {e}");
            return ExitCode::from(2);
        }
    };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cases_dir = repo.join("tests/cases");
    let known_path = repo.join("tests/known-failures.txt");
    let known = parse_known(&fs::read_to_string(&known_path).unwrap_or_default());
    let mut names: Vec<String> = fs::read_dir(&cases_dir)
        .map(|r| r.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    if let Some(f) = &opts.filter {
        names.retain(|n| n.contains(f.as_str()));
    }
    let scratch = std::env::temp_dir().join(format!("iterum-difftest-{}", std::process::id()));
    let _ = fs::create_dir_all(&scratch);

    let (mut pass, mut xfail, mut regress, mut xpass) = (0, 0, 0, 0);
    let mut failing = BTreeSet::new();
    let mut bad = Vec::new();
    for name in &names {
        let (passed, diff) = match run_case(&cases_dir.join(name), name, &opts.program, &opts.oracle, &scratch) {
            Ok(r) => r,
            Err(e) => (false, format!("harness error: {e}\n")),
        };
        if !passed {
            failing.insert(name.clone());
        }
        let v = verdict(passed, known.contains(name));
        let label = match v {
            Verdict::Pass => {
                pass += 1;
                "PASS"
            }
            Verdict::Fail => {
                regress += 1;
                bad.push(name.clone());
                "FAIL"
            }
            Verdict::Xfail => {
                xfail += 1;
                "XFAIL"
            }
            Verdict::Xpass => {
                xpass += 1;
                bad.push(name.clone());
                "XPASS"
            }
        };
        println!("{label} {name}");
        if opts.verbose && !passed && v == Verdict::Fail {
            print!("{diff}");
        }
    }
    let _ = fs::remove_dir_all(&scratch);
    println!("{} cases, {pass} pass, {xfail} known failures, {regress} regressions, {xpass} unexpected passes", names.len());
    if opts.update {
        if opts.filter.is_some() {
            eprintln!("difftest: --update-known-failures ignored with --filter");
            return ExitCode::from(2);
        }
        let body: String = failing.iter().map(|n| format!("{n}\n")).collect();
        if let Err(e) = fs::write(&known_path, body) {
            eprintln!("difftest: {e}");
            return ExitCode::from(2);
        }
        println!("known-failures.txt updated ({} entries)", failing.len());
        return ExitCode::SUCCESS;
    }
    if bad.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_dir() {
        let d = Path::new("/tmp/x/gnu");
        assert_eq!(normalize("make: Entering /tmp/x/gnu/sub\n", d), "make: Entering <DIR>/sub\n");
        assert_eq!(normalize("nothing", d), "nothing");
        assert_eq!(normalize("a /tmp/GmAb3xY9:2: b", d), "a <STDIN-MAKEFILE>:2: b");
    }

    #[test]
    fn parses_known() {
        let k = parse_known("a\n# c\n\n  b  \n");
        assert_eq!(k.into_iter().collect::<Vec<_>>(), vec!["a", "b"]);
    }

    #[test]
    fn verdicts() {
        assert_eq!(verdict(true, false), Verdict::Pass);
        assert_eq!(verdict(false, false), Verdict::Fail);
        assert_eq!(verdict(false, true), Verdict::Xfail);
        assert_eq!(verdict(true, true), Verdict::Xpass);
    }

    #[test]
    fn diff_marks_changes() {
        assert_eq!(line_diff("a\nb\n", "a\nc\n"), "  a\n+ c\n- b\n");
    }
}
