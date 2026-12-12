//! Minimal pathname expansion for `$(wildcard)`: `*`, `?`, `[...]` per path component, sorted results.

use std::fs;
use std::path::Path;

/// Whether a path component holds an unescaped wildcard character.
fn has_magic(s: &str) -> bool {
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                it.next();
            }
            '*' | '?' | '[' => return true,
            _ => {}
        }
    }
    false
}

/// Remove the backslashes that escape the next character.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            if let Some(n) = it.next() {
                out.push(n);
            } else {
                out.push(c);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn class_has(name: &str, c: char) -> Option<bool> {
    Some(match name {
        "alpha" => c.is_alphabetic(),
        "digit" => c.is_ascii_digit(),
        "alnum" => c.is_alphanumeric(),
        "upper" => c.is_uppercase(),
        "lower" => c.is_lowercase(),
        "space" => c.is_whitespace(),
        "blank" => c == ' ' || c == '\t',
        "punct" => c.is_ascii_punctuation(),
        "print" => !c.is_control(),
        "graph" => !c.is_control() && c != ' ',
        "cntrl" => c.is_control(),
        "xdigit" => c.is_ascii_hexdigit(),
        _ => return None,
    })
}

/// fnmatch-style match of one path component.
pub fn matches(pat: &[char], name: &[char]) -> bool {
    match pat.first() {
        None => name.is_empty(),
        Some('*') => (0..=name.len()).any(|k| matches(&pat[1..], &name[k..])),
        Some('?') => !name.is_empty() && matches(&pat[1..], &name[1..]),
        Some('[') => {
            let Some(&c) = name.first() else { return false };
            let mut j = 1;
            let neg = matches!(pat.get(j), Some('!') | Some('^'));
            if neg {
                j += 1;
            }
            let start = j;
            let mut hit = false;
            while j < pat.len() && (pat[j] != ']' || j == start) {
                if pat[j] == '[' && pat.get(j + 1) == Some(&':') {
                    if let Some(e) = (j + 2..pat.len().saturating_sub(1)).find(|&k| pat[k] == ':' && pat[k + 1] == ']') {
                        let cname: String = pat[j + 2..e].iter().collect();
                        if let Some(b) = class_has(&cname, c) {
                            hit |= b;
                            j = e + 2;
                            continue;
                        }
                    }
                }
                if j + 2 < pat.len() && pat[j + 1] == '-' && pat[j + 2] != ']' {
                    if pat[j] <= c && c <= pat[j + 2] {
                        hit = true;
                    }
                    j += 3;
                } else {
                    if pat[j] == c {
                        hit = true;
                    }
                    j += 1;
                }
            }
            if j >= pat.len() {
                // No closing bracket: '[' is literal.
                return c == '[' && matches(&pat[1..], &name[1..]);
            }
            hit != neg && matches(&pat[j + 1..], &name[1..])
        }
        Some('\\') if pat.len() > 1 => !name.is_empty() && name[0] == pat[1] && matches(&pat[2..], &name[1..]),
        Some(&p) => !name.is_empty() && name[0] == p && matches(&pat[1..], &name[1..]),
    }
}

/// Expand one pattern (sorted results; a pattern without wildcards yields itself when the file exists).
pub fn glob(pattern: &str) -> Vec<String> {
    let home = tilde(pattern);
    let pattern = home.as_deref().unwrap_or(pattern);
    let mut out = Vec::new();
    expand("", pattern, &mut out);
    out.sort();
    out
}

/// Replace a leading `~` or `~user` by the home directory; `None` when there is nothing to replace.
pub fn tilde(word: &str) -> Option<String> {
    let rest = word.strip_prefix('~')?;
    let (user, tail) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let home = if user.is_empty() {
        std::env::var("HOME").ok().filter(|h| !h.is_empty())?
    } else {
        let passwd = fs::read_to_string("/etc/passwd").ok()?;
        let line = passwd.lines().find(|l| l.split(':').next() == Some(user))?;
        line.split(':').nth(5)?.to_string()
    };
    Some(format!("{home}{tail}"))
}

fn exists(p: &str) -> bool {
    fs::symlink_metadata(if p.is_empty() { "." } else { p }).is_ok()
}

fn expand(base: &str, rest: &str, out: &mut Vec<String>) {
    if rest.is_empty() {
        if !base.is_empty() && exists(base) {
            out.push(base.to_string());
        }
        return;
    }
    // Leading separators belong to the base (`/usr`, `//x`).
    let lead = rest.len() - rest.trim_start_matches('/').len();
    if lead > 0 {
        expand(&format!("{base}{}", &rest[..lead]), &rest[lead..], out);
        return;
    }
    let p = rest.find('/').unwrap_or(rest.len());
    let comp = &rest[..p];
    let after_start = p + (rest.len() - p - rest[p..].trim_start_matches('/').len());
    let (seps, after) = (&rest[p..after_start], &rest[after_start..]);
    let last = after.is_empty();
    let magic = has_magic(comp);
    let push = |name: String, out: &mut Vec<String>| {
        if last {
            if seps.is_empty() {
                out.push(name);
            } else if Path::new(&name).is_dir() {
                out.push(format!("{name}{seps}"));
            } else if !magic && exists(&name) {
                // Observed: a plain file named with a trailing slash is still found, without the slash.
                out.push(name);
            }
        } else if Path::new(&name).is_dir() {
            expand(&format!("{name}{seps}"), after, out);
        }
    };
    if magic {
        let dir = if base.is_empty() { "." } else { base };
        let Ok(rd) = fs::read_dir(Path::new(dir)) else { return };
        let pc: Vec<char> = comp.chars().collect();
        let mut names: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        if comp.starts_with('.') {
            names.push(".".into());
            names.push("..".into());
        }
        names.sort();
        for n in names {
            if (!n.starts_with('.') || comp.starts_with('.')) && matches(&pc, &n.chars().collect::<Vec<_>>()) {
                push(format!("{base}{n}"), out);
            }
        }
    } else {
        let name = format!("{base}{}", unescape(comp));
        if exists(&name) {
            push(name, out);
        }
    }
}

/// Expand the wildcard words of a prerequisite or target list; a word that matches nothing stays as is.
pub fn expand_words(list: Vec<String>) -> Vec<String> {
    expand_names(list, true)
}

/// Like `expand_words`; `escapes` also looks up words holding a backslash (`a\*b` names the file `a*b`).
pub fn expand_names(list: Vec<String>, escapes: bool) -> Vec<String> {
    let mut out = Vec::new();
    for w in list {
        let w = tilde(&w).unwrap_or(w);
        if has_magic(&w) || (escapes && w.contains('\\')) {
            let found = glob(&w);
            if !found.is_empty() {
                out.extend(found);
                continue;
            }
        }
        out.push(w);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(p: &str, n: &str) -> bool {
        matches(&p.chars().collect::<Vec<_>>(), &n.chars().collect::<Vec<_>>())
    }

    #[test]
    fn fnmatch() {
        assert!(m("*.c", "a.c"));
        assert!(!m("*.c", "a.h"));
        assert!(m("a?c", "abc"));
        assert!(m("[a-c]x", "bx"));
        assert!(!m("[!a-c]x", "bx"));
    }
}
