//! Minimal pathname expansion for `$(wildcard)`: `*`, `?`, `[...]` per path component, sorted results.

use std::fs;
use std::path::Path;

fn has_magic(s: &str) -> bool {
    s.contains(['*', '?', '['])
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

pub fn glob(pattern: &str) -> Vec<String> {
    if !has_magic(pattern) {
        return if fs::symlink_metadata(pattern).is_ok() { vec![pattern.to_string()] } else { vec![] };
    }
    let absolute = pattern.starts_with('/');
    let comps: Vec<&str> = pattern.split('/').filter(|c| !c.is_empty()).collect();
    let mut cur: Vec<String> = vec![if absolute { "/".to_string() } else { String::new() }];
    for (idx, comp) in comps.iter().enumerate() {
        let last = idx + 1 == comps.len();
        let mut next = Vec::new();
        for base in &cur {
            let join = |name: &str| -> String {
                if base.is_empty() {
                    name.to_string()
                } else if base.ends_with('/') {
                    format!("{base}{name}")
                } else {
                    format!("{base}/{name}")
                }
            };
            if has_magic(comp) {
                let dir = if base.is_empty() { "." } else { base.as_str() };
                let Ok(rd) = fs::read_dir(Path::new(dir)) else { continue };
                let pc: Vec<char> = comp.chars().collect();
                let mut names: Vec<String> = rd
                    .filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| (!n.starts_with('.') || comp.starts_with('.')) && matches(&pc, &n.chars().collect::<Vec<_>>()))
                    .collect();
                names.sort();
                for n in names {
                    let p = join(&n);
                    if last || Path::new(&p).is_dir() {
                        next.push(p);
                    }
                }
            } else {
                let p = join(comp);
                if fs::symlink_metadata(&p).is_ok() {
                    next.push(p);
                }
            }
        }
        cur = next;
    }
    cur.sort();
    cur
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
