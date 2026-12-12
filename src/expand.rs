//! The expander: `$x`, `$(...)`, `${...}`, substitution references, computed names, built-in functions.

use std::collections::HashMap;

use crate::glob;
use crate::messages::{self, Fatal, R};
use crate::state::Make;
use crate::vars::{Flavor, Origin};

/// (name, minimum arguments, maximum arguments; 0 = unlimited)
const FUNCS: &[(&str, usize, usize)] = &[
    ("subst", 3, 3),
    ("patsubst", 3, 3),
    ("strip", 1, 1),
    ("findstring", 2, 2),
    ("filter", 2, 2),
    ("filter-out", 2, 2),
    ("sort", 1, 1),
    ("word", 2, 2),
    ("wordlist", 3, 3),
    ("words", 1, 1),
    ("firstword", 1, 1),
    ("lastword", 1, 1),
    ("dir", 1, 1),
    ("notdir", 1, 1),
    ("suffix", 1, 1),
    ("basename", 1, 1),
    ("addsuffix", 2, 2),
    ("addprefix", 2, 2),
    ("join", 2, 2),
    ("wildcard", 1, 1),
    ("realpath", 1, 1),
    ("abspath", 1, 1),
    ("if", 2, 3),
    ("or", 1, 0),
    ("and", 1, 0),
    ("foreach", 3, 3),
    ("call", 1, 0),
    ("value", 1, 1),
    ("origin", 1, 1),
    ("flavor", 1, 1),
    ("error", 1, 1),
    ("warning", 1, 1),
    ("info", 1, 1),
    ("shell", 1, 1),
    ("eval", 1, 1),
    ("file", 1, 2),
    ("let", 3, 3),
    ("intcmp", 2, 5),
];

/// The blanks of the C locale: space, tab, newline, vertical tab, form feed and carriage return.
pub fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

pub fn words(s: &str) -> Vec<&str> {
    s.split(is_ws).filter(|w| !w.is_empty()).collect()
}

/// Index of the bracket closing the one opened just before `start`, counting only `open`/`close`.
pub fn find_close(s: &str, start: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 1;
    for (k, &b) in s.as_bytes()[start..].iter().enumerate() {
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some(start + k);
            }
        }
    }
    None
}

/// Split function arguments at top-level commas; at most `max` parts (0 = unlimited).
pub fn split_args(s: &str, open: u8, max: usize) -> Vec<&str> {
    let close = if open == b'(' { b')' } else { b'}' };
    let mut parts = Vec::new();
    let (mut depth, mut from) = (0usize, 0usize);
    for (k, &b) in s.as_bytes().iter().enumerate() {
        if b == open {
            depth += 1;
        } else if b == close {
            depth = depth.saturating_sub(1);
        } else if b == b',' && depth == 0 && (max == 0 || parts.len() + 1 < max) {
            parts.push(&s[from..k]);
            from = k + 1;
        }
    }
    parts.push(&s[from..]);
    parts
}

/// Split a pattern at its first unescaped `%`. Backslashes right before a `%` collapse in pairs and an odd one
/// escapes the `%`; other backslashes are kept. Returns the unescaped text before the wildcard and the verbatim
/// text after it (`None` when the pattern has no wildcard).
pub fn split_pattern(pat: &str) -> (String, Option<&str>) {
    let b = pat.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            let mut k = 0;
            while i + k < b.len() && b[i + k] == b'\\' {
                k += 1;
            }
            if b.get(i + k) == Some(&b'%') {
                out.push_str(&"\\".repeat(k / 2));
                if k % 2 == 1 {
                    out.push('%');
                    i += k + 1;
                    continue;
                }
                return (out, Some(&pat[i + k + 1..]));
            }
            out.push_str(&pat[i..i + k]);
            i += k;
        } else if b[i] == b'%' {
            return (out, Some(&pat[i + 1..]));
        } else {
            let ch = pat[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    (out, None)
}

/// A target name of a static pattern rule without its `%` escapes: a run of backslashes before a `%` collapses
/// in pairs and an odd one leaves a plain `%`. `None` when the name holds an unescaped `%`.
pub fn unescape_percent(name: &str) -> Option<String> {
    match split_pattern(name) {
        (out, None) => Some(out),
        (_, Some(_)) => None,
    }
}

/// Match `word` against a pattern with at most one `%`; returns the stem.
pub fn pat_stem<'a>(pat: &str, word: &'a str) -> Option<&'a str> {
    match split_pattern(pat) {
        (pre, Some(suf)) => {
            if word.len() >= pre.len() + suf.len() && word.starts_with(&pre) && word.ends_with(suf) {
                Some(&word[pre.len()..word.len() - suf.len()])
            } else {
                None
            }
        }
        (lit, None) => (lit == word).then_some(""),
    }
}

/// The replacement of `patsubst` for a matched word (`stem` is `None` when the pattern had no wildcard).
fn replacement(rep: &str, stem: Option<&str>) -> String {
    match split_pattern(rep) {
        (pre, Some(rest)) => format!("{pre}{}{rest}", stem.unwrap_or("%")),
        (lit, None) => lit,
    }
}

/// Words joined as GNU does it: every word is followed by a space and the last space is dropped, so an
/// empty replacement of a literal pattern leaves a gap.
fn join_gnu(items: impl Iterator<Item = String>) -> String {
    let mut acc = String::new();
    for w in items {
        acc.push_str(&w);
        acc.push(' ');
    }
    acc.pop();
    acc
}

pub fn patsubst(pat: &str, rep: &str, text: &str) -> String {
    let wild = split_pattern(pat).1.is_some();
    join_gnu(words(text).into_iter().filter_map(|w| match pat_stem(pat, w) {
        // With a wildcard, an empty replacement removes the word altogether.
        Some(_) if wild && rep.is_empty() => None,
        Some(stem) => Some(replacement(rep, wild.then_some(stem))),
        None => Some(w.to_string()),
    }))
}

/// Substitution reference `$(v:from=to)`: no backslash processing; without `%` it replaces a suffix.
fn subst_ref(from: &str, to: &str, value: &str) -> String {
    join_gnu(words(value).into_iter().filter_map(|w| match from.find('%') {
        Some(p) => {
            let (pre, suf) = (&from[..p], &from[p + 1..]);
            if w.len() >= pre.len() + suf.len() && w.starts_with(pre) && w.ends_with(suf) {
                if to.is_empty() {
                    return None;
                }
                let stem = &w[pre.len()..w.len() - suf.len()];
                Some(match to.find('%') {
                    Some(_) => to.replacen('%', stem, 1),
                    None => to.to_string(),
                })
            } else {
                Some(w.to_string())
            }
        }
        None => Some(match w.strip_suffix(from) {
            Some(stem) => format!("{stem}{to}"),
            None => w.to_string(),
        }),
    }))
}

/// Split at whitespace, but a backslash keeps the next character in the word (`a\ b` is one word).
fn words_escaped(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            cur.push(c);
            if let Some(n) = it.next() {
                cur.push(n);
            }
            have = true;
        } else if is_ws(c) {
            if have {
                out.push(std::mem::take(&mut cur));
                have = false;
            }
        } else {
            cur.push(c);
            have = true;
        }
    }
    if have {
        out.push(cur);
    }
    out
}

/// Parse an integer argument of `intcmp`: optional sign and digits, any size, as (negative, magnitude digits).
fn parse_bigint(s: &str) -> Option<(bool, String)> {
    let t = s.trim_matches(is_ws);
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mag = digits.trim_start_matches('0');
    let mag = if mag.is_empty() { "0" } else { mag };
    Some((neg && mag != "0", mag.to_string()))
}

fn cmp_bigint(a: &(bool, String), b: &(bool, String)) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let mag = |x: &String, y: &String| x.len().cmp(&y.len()).then_with(|| x.cmp(y));
    match (a.0, b.0) {
        (false, true) => Greater,
        (true, false) => Less,
        (false, false) => mag(&a.1, &b.1),
        // GNU make compares two negative numbers by magnitude only; reproduced as observed.
        (true, true) => mag(&a.1, &b.1),
    }
}

/// Error for an index argument that did not parse: a well-formed number too big for 64 bits is "out of range".
fn bad_index(loc: Option<&crate::state::Loc>, label: &str, which: &str, func: &str, n: &str) -> Fatal {
    let digits = n.strip_prefix(['+', '-']).unwrap_or(n);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        return messages::invalid_arg_raw(loc, label, which, func, &format!("{n}' out of range"));
    }
    messages::invalid_arg(loc, label, which, func, n)
}

fn dir_of(w: &str) -> String {
    match w.rfind('/') {
        Some(p) => w[..=p].to_string(),
        None => "./".to_string(),
    }
}

fn notdir_of(w: &str) -> &str {
    match w.rfind('/') {
        Some(p) => &w[p + 1..],
        None => w,
    }
}

fn suffix_of(w: &str) -> &str {
    let base = notdir_of(w);
    match base.rfind('.') {
        Some(p) => &base[p..],
        None => "",
    }
}

fn basename_of(w: &str) -> &str {
    let nd = notdir_of(w);
    match nd.rfind('.') {
        Some(p) => &w[..w.len() - (nd.len() - p)],
        None => w,
    }
}

fn abspath_of(cwd: &std::path::Path, w: &str) -> String {
    let joined = if w.starts_with('/') { std::path::PathBuf::from(w) } else { cwd.join(w) };
    let mut parts: Vec<String> = Vec::new();
    for c in joined.to_string_lossy().split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c.to_string()),
        }
    }
    format!("/{}", parts.join("/"))
}

impl Make {
    pub fn expand(&mut self, s: &str) -> R<String> {
        let mut out = String::with_capacity(s.len());
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] != b'$' {
                let j = s[i..].find('$').map_or(s.len(), |p| i + p);
                out.push_str(&s[i..j]);
                i = j;
                continue;
            }
            i += 1;
            if i >= b.len() {
                out.push('$');
                break;
            }
            match b[i] {
                b'$' => {
                    out.push('$');
                    i += 1;
                }
                open @ (b'(' | b'{') => {
                    let close = if open == b'(' { b')' } else { b'}' };
                    let Some(end) = find_close(s, i + 1, open, close) else {
                        return self.unterminated(&s[i + 1..]);
                    };
                    let inner = &s[i + 1..end];
                    i = end + 1;
                    let v = self.expand_ref(inner, open)?;
                    out.push_str(&v);
                }
                _ => {
                    let ch = s[i..].chars().next().unwrap_or(' ');
                    i += ch.len_utf8();
                    let v = self.lookup_ref(&ch.to_string())?;
                    out.push_str(&v);
                }
            }
        }
        Ok(out)
    }

    fn unterminated<T>(&self, inner: &str) -> R<T> {
        let first = inner.split(is_ws).next().unwrap_or("");
        let loc = self.expanding_locs.last().cloned().flatten().or_else(|| self.loc.clone());
        let label = self.label();
        if FUNCS.iter().any(|f| f.0 == first) {
            Err(messages::unterminated_call(loc.as_ref(), &label, first))
        } else {
            Err(messages::unterminated_reference(loc.as_ref(), &label))
        }
    }

    fn expand_ref(&mut self, inner: &str, open: u8) -> R<String> {
        if let Some(p) = inner.find(is_ws) {
            let name = &inner[..p];
            if let Some(&(_, min, max)) = FUNCS.iter().find(|f| f.0 == name) {
                let rest = inner[p..].trim_start_matches(is_ws);
                return self.call_function(name, rest, open, min, max);
            }
        }
        let name = self.expand(inner)?;
        // Substitution reference `$(var:a=b)`.
        if let Some(c) = name.find(':') {
            let rest = &name[c + 1..];
            if let Some(eq) = rest.find('=') {
                let (from, to) = (&rest[..eq], &rest[eq + 1..]);
                let value = self.lookup_ref(&name[..c])?;
                return Ok(subst_ref(from, to, &value));
            }
        }
        self.lookup_ref(&name)
    }

    /// A variable reference written in a makefile: like `lookup`, plus the `--warn-undefined-variables` warning.
    fn lookup_ref(&mut self, name: &str) -> R<String> {
        if self.opts.warn_undefined
            && self.vars.get(name).is_none()
            && !self.auto.contains_key(name)
            && self.auto_variant(name).is_none()
            && !matches!(name, ".VARIABLES" | "VPATH" | "MAKE_RESTARTS" | "MAKECMDGOALS" | "SUFFIXES" | "GPATH" | "MAKEOVERRIDES" | "MAKE_TERMOUT" | "MAKE_TERMERR" | "-*-command-variables-*-" | ".DEFAULT")
        {
            // `$(@D)` and friends are reported under the name of the automatic variable.
            let mut cs = name.chars();
            let shown = match (cs.next(), cs.next(), cs.next()) {
                (Some(b), Some('D' | 'F'), None) if "@<^*+?%|".contains(b) => b.to_string(),
                _ => name.to_string(),
            };
            let text = format!("warning: undefined variable '{shown}'");
            self.err(&messages::warning(self.loc.as_ref(), &self.label(), &text));
        }
        self.lookup(name)
    }

    /// Value of a variable reference by (already expanded) name.
    pub fn lookup(&mut self, name: &str) -> R<String> {
        // A `$(foreach)` or `$(let)` variable hides an automatic variable of the same name.
        if let Some(v) = self.vars.get(name).filter(|v| v.origin == Origin::Automatic) {
            return Ok(v.value.clone());
        }
        if let Some(v) = self.auto.get(name) {
            return Ok(v.clone());
        }
        if let Some(v) = self.auto_variant(name) {
            return Ok(v);
        }
        if name == ".VARIABLES" {
            let mut names: Vec<&String> = self.vars.iter().map(|(n, _)| n).filter(|n| !n.starts_with("-*-")).collect();
            names.sort();
            return Ok(names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(" "));
        }
        let Some(var) = self.vars.get(name) else { return Ok(String::new()) };
        match var.flavor {
            Flavor::Simple => Ok(var.value.clone()),
            Flavor::Recursive => {
                let vloc = var.loc.clone();
                if self.expanding.iter().any(|n| n == name) {
                    let loc = vloc.or_else(|| self.loc.clone());
                    return Err(messages::recursive_variable(loc.as_ref(), &self.label(), name));
                }
                let value = var.value.clone();
                self.expanding.push(name.to_string());
                self.expanding_locs.push(vloc);
                let r = self.expand(&value);
                self.expanding.pop();
                self.expanding_locs.pop();
                r
            }
        }
    }

    /// `$(@D)`, `$(<F)`, ... derived from the automatic variable.
    fn auto_variant(&self, name: &str) -> Option<String> {
        let mut cs = name.chars();
        let (base, kind) = (cs.next()?, cs.next()?);
        if cs.next().is_some() || !matches!(kind, 'D' | 'F') {
            return None;
        }
        let v = self.auto.get(&base.to_string())?;
        let f: fn(&str) -> String = if kind == 'D' {
            |w| match w.rfind('/') {
                Some(0) => "/".to_string(),
                Some(p) => w[..p].to_string(),
                None => ".".to_string(),
            }
        } else {
            |w| notdir_of(w).to_string()
        };
        Some(words(v).into_iter().map(f).collect::<Vec<_>>().join(" "))
    }

    fn call_function(&mut self, name: &str, raw: &str, open: u8, min: usize, max: usize) -> R<String> {
        let args = split_args(raw, open, max);
        if args.len() < min {
            let n = args.len();
            return self.fail(|l, lab| messages::insufficient_args(l, lab, n, name));
        }
        match name {
            // Lazily evaluated arguments.
            "if" => {
                let c = self.expand(args[0])?;
                if !c.trim_matches(is_ws).is_empty() {
                    self.expand(args[1])
                } else if args.len() > 2 {
                    self.expand(args[2])
                } else {
                    Ok(String::new())
                }
            }
            "or" => {
                for a in &args {
                    let v = self.expand(a)?;
                    if !v.trim_matches(is_ws).is_empty() {
                        return Ok(v);
                    }
                }
                Ok(String::new())
            }
            "and" => {
                let mut last = String::new();
                for a in &args {
                    last = self.expand(a)?;
                    if last.trim_matches(is_ws).is_empty() {
                        return Ok(String::new());
                    }
                }
                Ok(last)
            }
            "foreach" => self.f_foreach(&args),
            "file" => self.f_file(&args),
            "let" => self.f_let(&args),
            "intcmp" => {
                let mut side = [(); 2].map(|_| (false, String::new()));
                let mut raw = Vec::new();
                for (k, w) in ["first", "second"].iter().enumerate() {
                    let v = self.expand(args[k])?;
                    match parse_bigint(&v) {
                        Some(n) => side[k] = n,
                        None => {
                            let shown = v.trim_matches(is_ws).to_string();
                            return self.fail(|l, lab| messages::non_numeric(l, lab, w, "intcmp", &shown));
                        }
                    }
                    raw.push(v.trim_matches(is_ws).to_string());
                }
                use std::cmp::Ordering::*;
                let ord = cmp_bigint(&side[0], &side[1]);
                if args.len() == 2 {
                    return Ok(if ord == Equal { raw[1].trim_start_matches('+').to_string() } else { String::new() });
                }
                let pick = match ord {
                    Less => Some(2),
                    Equal => (args.len() > 3).then_some(3),
                    Greater => Some(if args.len() > 4 { 4 } else { 3 }).filter(|&k| k < args.len()),
                };
                match pick {
                    Some(k) => self.expand(args[k]),
                    None => Ok(String::new()),
                }
            }
            "call" => self.f_call(&args),
            "value" => {
                let n = self.expand(args[0])?;
                if let Some(v) = self.auto.get(&n) {
                    return Ok(v.clone());
                }
                Ok(self.vars.get(&n).map(|v| v.value.clone()).unwrap_or_default())
            }
            _ => {
                let mut ex = Vec::with_capacity(args.len());
                for a in &args {
                    ex.push(self.expand(a)?);
                }
                self.eager_function(name, &ex)
            }
        }
    }

    fn eager_function(&mut self, name: &str, a: &[String]) -> R<String> {
        let join = |v: Vec<String>| v.join(" ");
        let each = |f: &dyn Fn(&str) -> String| join(words(&a[0]).into_iter().map(f).collect());
        Ok(match name {
            "subst" => {
                if a[0].is_empty() { format!("{}{}", a[2], a[1]) } else { a[2].replace(&a[0], &a[1]) }
            }
            "patsubst" => patsubst(&a[0], &a[1], &a[2]),
            "strip" => words(&a[0]).join(" "),
            "findstring" => if a[1].contains(&a[0]) { a[0].clone() } else { String::new() },
            "filter" | "filter-out" => {
                let pats = words(&a[0]);
                let keep = name == "filter";
                join(
                    words(&a[1])
                        .into_iter()
                        .filter(|w| pats.iter().any(|p| pat_stem(p, w).is_some()) == keep)
                        .map(String::from)
                        .collect(),
                )
            }
            "sort" => {
                let mut v: Vec<&str> = words(&a[0]);
                // Observed: bytes compare as signed characters, so non-ASCII words come before ASCII ones.
                v.sort_by(|a, b| a.bytes().map(|c| c as i8).cmp(b.bytes().map(|c| c as i8)));
                v.dedup();
                v.join(" ")
            }
            "word" => {
                let n = a[0].trim_matches(is_ws);
                let Ok(k) = n.parse::<i64>() else {
                    return self.fail(|l, lab| bad_index(l, lab, "first", "word", n));
                };
                if k <= 0 {
                    return self.fail(messages::word_zero);
                }
                words(&a[1]).get(k as usize - 1).map(|s| s.to_string()).unwrap_or_default()
            }
            "wordlist" => {
                let (s, e) = (a[0].trim_matches(is_ws), a[1].trim_matches(is_ws));
                let Ok(si) = s.parse::<i64>() else {
                    return self.fail(|l, lab| bad_index(l, lab, "first", "wordlist", s));
                };
                let Ok(ei) = e.parse::<i64>() else {
                    return self.fail(|l, lab| bad_index(l, lab, "second", "wordlist", e));
                };
                if si < 0 || ei < 0 {
                    let (w, v) = if si < 0 { ("first", s) } else { ("second", e) };
                    return self.fail(|l, lab| messages::invalid_arg(l, lab, w, "wordlist", v));
                }
                if si == 0 {
                    return self.fail(messages::wordlist_zero);
                }
                // The result is a slice of the text: the blanks between the words kept are not touched.
                let text = a[2].as_str();
                let spans: Vec<(usize, usize)> = text
                    .split(is_ws)
                    .scan(0usize, |pos, w| {
                        let start = *pos;
                        *pos += w.len() + 1;
                        Some((start, w))
                    })
                    .filter(|(_, w)| !w.is_empty())
                    .map(|(st, w)| (st, st + w.len()))
                    .collect();
                if si > ei || si as usize > spans.len() {
                    String::new()
                } else {
                    let last = (ei as usize).min(spans.len());
                    text[spans[si as usize - 1].0..spans[last - 1].1].to_string()
                }
            }
            "words" => words(&a[0]).len().to_string(),
            "firstword" => words(&a[0]).first().map(|s| s.to_string()).unwrap_or_default(),
            "lastword" => words(&a[0]).last().map(|s| s.to_string()).unwrap_or_default(),
            "dir" => each(&dir_of),
            "notdir" => each(&|w| notdir_of(w).to_string()),
            "suffix" => join(words(&a[0]).into_iter().map(suffix_of).filter(|s| !s.is_empty()).map(String::from).collect()),
            "basename" => each(&|w| basename_of(w).to_string()),
            "addsuffix" => words(&a[1]).into_iter().map(|w| format!("{w}{}", a[0])).collect::<Vec<_>>().join(" "),
            "addprefix" => words(&a[1]).into_iter().map(|w| format!("{}{w}", a[0])).collect::<Vec<_>>().join(" "),
            "join" => {
                let (l, r) = (words(&a[0]), words(&a[1]));
                let n = l.len().max(r.len());
                join((0..n).map(|k| format!("{}{}", l.get(k).unwrap_or(&""), r.get(k).unwrap_or(&""))).collect())
            }
            "wildcard" => join(words_escaped(&a[0]).iter().flat_map(|w| glob::glob(w)).collect()),
            "realpath" => join(
                words(&a[0])
                    .into_iter()
                    .filter_map(|w| std::fs::canonicalize(w).ok())
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            ),
            "abspath" => {
                let cwd = std::env::current_dir().unwrap_or_default();
                each(&|w| abspath_of(&cwd, w))
            }
            "origin" => {
                let n = a[0].as_str();
                if self.auto.contains_key(n) || (self.auto_variant(n).is_some() && n.len() == 2) {
                    "automatic".to_string()
                } else {
                    self.vars.get(n).map_or("undefined", |v| v.origin.name()).to_string()
                }
            }
            "flavor" => {
                let n = a[0].as_str();
                if self.auto.contains_key(n) {
                    return Ok("simple".to_string());
                }
                if n.len() == 2 && self.auto_variant(n).is_some() {
                    return Ok("recursive".to_string());
                }
                self.vars.get(n).map_or("undefined", |v| v.flavor.name()).to_string()
            }
            "error" => return Err(messages::error_function(self.loc.as_ref(), &self.label(), &a[0])),
            "warning" => {
                self.err(&messages::warning(self.loc.as_ref(), &self.label(), &a[0]));
                String::new()
            }
            "info" => {
                self.out(&a[0]);
                String::new()
            }
            "shell" => self.run_shell(&a[0], true)?,
            "eval" => {
                self.eval_string(&a[0])?;
                String::new()
            }
            _ => String::new(),
        })
    }

    /// `$(file >f,text)`, `$(file >>f,text)` write a line; `$(file <f)` reads the whole file.
    fn f_file(&mut self, args: &[&str]) -> R<String> {
        use std::io::{Read, Write};
        let op = self.expand(args[0])?;
        let op = op.trim_start_matches(is_ws);
        let (mode, rest) = if let Some(r) = op.strip_prefix(">>") {
            ('a', r)
        } else if let Some(r) = op.strip_prefix('>') {
            ('w', r)
        } else if let Some(r) = op.strip_prefix('<') {
            ('r', r)
        } else {
            return self.fail(|l, lab| messages::file_invalid_op(l, lab, op));
        };
        let name = rest.split(is_ws).find(|w| !w.is_empty()).unwrap_or("");
        if name.is_empty() {
            return self.fail(messages::file_missing_name);
        }
        if mode == 'r' {
            if args.len() > 1 {
                return self.fail(messages::file_too_many);
            }
            return match std::fs::File::open(name) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
                Err(e) => self.fail(|l, lab| messages::file_io(l, lab, "open", name, &e)),
                Ok(mut f) => {
                    let mut buf = Vec::new();
                    if let Err(e) = f.read_to_end(&mut buf) {
                        return self.fail(|l, lab| messages::file_io(l, lab, "read", name, &e));
                    }
                    let mut text = String::from_utf8_lossy(&buf).into_owned();
                    // One trailing newline goes, together with the carriage return before it.
                    if text.ends_with('\n') {
                        text.pop();
                        if text.ends_with('\r') {
                            text.pop();
                        }
                    }
                    Ok(text)
                }
            };
        }
        let text = match args.get(1) {
            Some(a) => Some(self.expand(a)?),
            None => None,
        };
        let mut oo = std::fs::OpenOptions::new();
        if mode == 'a' { oo.append(true).create(true) } else { oo.write(true).create(true).truncate(true) };
        match oo.open(name) {
            Err(e) => self.fail(|l, lab| messages::file_io(l, lab, "open", name, &e)),
            Ok(mut f) => {
                if let Some(t) = text {
                    let _ = f.write_all(t.as_bytes()).and_then(|_| f.write_all(b"\n"));
                }
                Ok(String::new())
            }
        }
    }

    fn f_let(&mut self, args: &[&str]) -> R<String> {
        let names: Vec<String> = words(&self.expand(args[0])?).into_iter().map(String::from).collect();
        let list = self.expand(args[1])?;
        let saved: Vec<(String, Option<crate::vars::Var>)> = names.iter().map(|n| (n.clone(), self.vars.get(n).cloned())).collect();
        let mut rest = list.trim_start_matches(is_ws);
        for (k, n) in names.iter().enumerate() {
            let val = if k + 1 == names.len() {
                std::mem::take(&mut rest)
            } else {
                let end = rest.find(is_ws).unwrap_or(rest.len());
                let w = &rest[..end];
                rest = rest[end..].trim_start_matches(is_ws);
                w
            };
            let export = saved.iter().find(|(m, _)| m == n).and_then(|(_, v)| v.as_ref()).and_then(|v| v.export);
            self.set_local(n, val.to_string(), export);
        }
        let r = self.expand(args[2]);
        for (n, v) in saved {
            self.restore(&n, v);
        }
        r
    }

    fn f_foreach(&mut self, args: &[&str]) -> R<String> {
        let var = self.expand(args[0])?.split(is_ws).find(|w| !w.is_empty()).unwrap_or("").to_string();
        let list = self.expand(args[1])?;
        let saved = self.vars.remove(&var);
        let export = saved.as_ref().and_then(|v| v.export);
        let mut out = Vec::new();
        for w in words(&list) {
            self.set_local(&var, w.to_string(), export);
            match self.expand(args[2]) {
                Ok(v) => out.push(v),
                Err(e) => {
                    self.restore(&var, saved);
                    return Err(e);
                }
            }
        }
        self.restore(&var, saved);
        Ok(out.join(" "))
    }

    /// Define a loop or `let` variable; it stays exported if the variable it hides was.
    fn set_local(&mut self, name: &str, value: String, export: Option<bool>) {
        self.vars.remove(name);
        self.vars.set(name, value, Flavor::Simple, Origin::Automatic);
        if let Some(v) = self.vars.get_mut(name) {
            v.export = export;
        }
    }

    pub(crate) fn restore(&mut self, name: &str, saved: Option<crate::vars::Var>) {
        self.vars.remove(name);
        if let Some(v) = saved {
            self.vars.put(name, v);
        }
    }

    fn f_call(&mut self, args: &[&str]) -> R<String> {
        let fname = self.expand(args[0])?.trim_matches(is_ws).to_string();
        let mut params = vec![fname.clone()];
        for a in &args[1..] {
            params.push(self.expand(a)?);
        }
        if let Some(&(_, min, max)) = FUNCS.iter().find(|f| f.0 == fname) {
            // `$(call origin,X)`: a built-in function called by name, with already expanded arguments.
            let given = &params[1..];
            if given.len() >= min && (max == 0 || given.len() <= max) && !matches!(fname.as_str(), "foreach" | "call") {
                return match fname.as_str() {
                    "if" => Ok(if !given[0].trim_matches(is_ws).is_empty() {
                        given[1].clone()
                    } else {
                        given.get(2).cloned().unwrap_or_default()
                    }),
                    "or" => Ok(given.iter().find(|g| !g.trim_matches(is_ws).is_empty()).cloned().unwrap_or_default()),
                    "and" => Ok(if given.iter().all(|g| !g.trim_matches(is_ws).is_empty()) {
                        given.last().cloned().unwrap_or_default()
                    } else {
                        String::new()
                    }),
                    "value" => Ok(self.vars.get(&given[0]).map(|v| v.value.clone()).unwrap_or_default()),
                    "intcmp" | "let" => {
                        let raw: Vec<String> = given.iter().map(|g| g.replace('$', "$$")).collect();
                        self.call_function(&fname, &raw.join(","), b'(', min, max)
                    }
                    _ => self.eager_function(&fname, given),
                };
            }
        }
        let Some(var) = self.vars.get(&fname) else {
            if self.opts.warn_undefined {
                let text = format!("warning: undefined variable '{fname}'");
                self.err(&messages::warning(self.loc.as_ref(), &self.label(), &text));
            }
            return Ok(String::new());
        };
        let body = var.value.clone();
        // Replace numeric variables of an enclosing call.
        let mut stash: HashMap<String, crate::vars::Var> = HashMap::new();
        let numeric: Vec<String> = self
            .vars
            .iter()
            .filter(|(k, _)| !k.is_empty() && k.bytes().all(|c| c.is_ascii_digit()))
            .map(|(k, _)| k.clone())
            .collect();
        for k in numeric {
            if let Some(v) = self.vars.remove(&k) {
                stash.insert(k, v);
            }
        }
        for (k, p) in params.iter().enumerate() {
            self.vars.set(&k.to_string(), p.clone(), Flavor::Simple, Origin::Automatic);
        }
        let r = self.expand(&body);
        for k in 0..params.len() {
            self.vars.remove(&k.to_string());
        }
        for (k, v) in stash {
            self.vars.set(&k, v.value, v.flavor, v.origin);
        }
        r
    }
}

impl Make {
    /// Expand an assignment's right-hand side for `:=`-like flavors.
    pub fn expand_immediate(&mut self, s: &str) -> Result<String, Fatal> {
        self.expand(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Options;

    fn mk() -> Make {
        let mut m = Make::new(Options::default(), "make".into());
        m.vars.set("a", "x y".into(), Flavor::Recursive, Origin::File);
        m.vars.set("b", "$(a) z".into(), Flavor::Recursive, Origin::File);
        m.vars.set("n", "a".into(), Flavor::Simple, Origin::File);
        m
    }

    fn e(s: &str) -> String {
        mk().expand(s).ok().unwrap()
    }

    #[test]
    fn variables() {
        assert_eq!(e("$a|$(a)|${a}|$$"), "x y|x y|x y|$");
        assert_eq!(e("$(b)"), "x y z");
        assert_eq!(e("$($(n))"), "x y");
        assert_eq!(e("$(a:y=Y)"), "x Y");
        assert_eq!(e("$(a:%=%.o)"), "x.o y.o");
    }

    #[test]
    fn functions() {
        assert_eq!(e("$(subst ee,EE,feet)"), "fEEt");
        assert_eq!(e("$(patsubst %.c,%.o,a.c b.h)"), "a.o b.h");
        assert_eq!(e("$(sort b a b)"), "a b");
        assert_eq!(e("$(if x,yes,no)|$(if ,yes,no)"), "yes|no");
        assert_eq!(e("$(foreach i,1 2,$(i)$(i))"), "11 22");
        assert_eq!(e("$(dir a/b.c d)|$(notdir a/b.c)|$(suffix a/b.c)|$(basename a/b.c)"), "a/ ./|b.c|.c|a/b");
        assert_eq!(e("$(join a b,.c .o)"), "a.c b.o");
        assert_eq!(e("$(wordlist 2,3,a b c d)"), "b c");
    }

    #[test]
    fn recursion_is_fatal() {
        let mut m = mk();
        m.vars.set("r", "$(r)".into(), Flavor::Recursive, Origin::File);
        assert!(m.expand("$(r)").is_err());
    }

    #[test]
    fn arg_splitting() {
        assert_eq!(split_args("a,$(f x,y),c", b'(', 0), vec!["a", "$(f x,y)", "c"]);
        assert_eq!(split_args("a,b,c", b'(', 2), vec!["a", "b,c"]);
    }
}
