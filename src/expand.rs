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
];

pub fn words(s: &str) -> Vec<&str> {
    s.split_ascii_whitespace().collect()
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

/// Match `word` against a pattern with at most one `%`; returns the stem.
pub fn pat_stem<'a>(pat: &str, word: &'a str) -> Option<&'a str> {
    match pat.find('%') {
        Some(p) => {
            let (pre, suf) = (&pat[..p], &pat[p + 1..]);
            if word.len() >= pre.len() + suf.len() && word.starts_with(pre) && word.ends_with(suf) {
                Some(&word[pre.len()..word.len() - suf.len()])
            } else {
                None
            }
        }
        None => (pat == word).then_some(""),
    }
}

pub fn patsubst(pat: &str, rep: &str, text: &str) -> String {
    let out: Vec<String> = words(text)
        .into_iter()
        .map(|w| match pat_stem(pat, w) {
            Some(stem) => match rep.find('%') {
                Some(_) => rep.replacen('%', stem, 1),
                None => rep.to_string(),
            },
            None => w.to_string(),
        })
        .collect();
    out.join(" ")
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
                    let v = self.lookup(&ch.to_string())?;
                    out.push_str(&v);
                }
            }
        }
        Ok(out)
    }

    fn unterminated<T>(&self, inner: &str) -> R<T> {
        let first = inner.split(|c: char| c.is_whitespace()).next().unwrap_or("");
        if FUNCS.iter().any(|f| f.0 == first) && inner.len() > first.len() {
            self.fail(|l, lab| messages::unterminated_call(l, lab, first))
        } else {
            self.fail(messages::unterminated_reference)
        }
    }

    fn expand_ref(&mut self, inner: &str, open: u8) -> R<String> {
        if let Some(p) = inner.find(|c: char| c.is_ascii_whitespace()) {
            let name = &inner[..p];
            if let Some(&(_, min, max)) = FUNCS.iter().find(|f| f.0 == name) {
                let rest = inner[p..].trim_start_matches(|c: char| c.is_ascii_whitespace());
                return self.call_function(name, rest, open, min, max);
            }
        }
        let name = self.expand(inner)?;
        // Substitution reference `$(var:a=b)`.
        if let Some(c) = name.find(':') {
            let rest = &name[c + 1..];
            if let Some(eq) = rest.find('=') {
                let (from, to) = (&rest[..eq], &rest[eq + 1..]);
                let value = self.lookup(&name[..c])?;
                let pat = if from.contains('%') { from.to_string() } else { format!("%{from}") };
                let rep = if to.contains('%') { to.to_string() } else { format!("%{to}") };
                return Ok(patsubst(&pat, &rep, &value));
            }
        }
        self.lookup(&name)
    }

    /// Value of a variable reference by (already expanded) name.
    pub fn lookup(&mut self, name: &str) -> R<String> {
        if let Some(v) = self.auto.get(name) {
            return Ok(v.clone());
        }
        if let Some(v) = self.auto_variant(name) {
            return Ok(v);
        }
        let Some(var) = self.vars.get(name) else { return Ok(String::new()) };
        match var.flavor {
            Flavor::Simple => Ok(var.value.clone()),
            Flavor::Recursive => {
                if self.expanding.iter().any(|n| n == name) {
                    return self.fail(|l, lab| messages::recursive_variable(l, lab, name));
                }
                let value = var.value.clone();
                self.expanding.push(name.to_string());
                let r = self.expand(&value);
                self.expanding.pop();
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
                if !c.trim().is_empty() {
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
                    if !v.trim().is_empty() {
                        return Ok(v);
                    }
                }
                Ok(String::new())
            }
            "and" => {
                let mut last = String::new();
                for a in &args {
                    last = self.expand(a)?;
                    if last.trim().is_empty() {
                        return Ok(String::new());
                    }
                }
                Ok(last)
            }
            "foreach" => self.f_foreach(&args),
            "call" => self.f_call(&args),
            "value" => {
                let n = self.expand(args[0])?;
                Ok(self.vars.get(n.trim()).map(|v| v.value.clone()).unwrap_or_default())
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
            "patsubst" => patsubst(a[0].trim(), a[1].trim(), &a[2]),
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
                v.sort();
                v.dedup();
                v.join(" ")
            }
            "word" => {
                let n = a[0].trim();
                let Ok(k) = n.parse::<i64>() else {
                    return self.fail(|l, lab| messages::invalid_arg(l, lab, "first", "word", n));
                };
                if k == 0 {
                    return self.fail(messages::word_zero);
                }
                if k < 0 {
                    return self.fail(|l, lab| messages::invalid_arg(l, lab, "first", "word", n));
                }
                words(&a[1]).get(k as usize - 1).map(|s| s.to_string()).unwrap_or_default()
            }
            "wordlist" => {
                let (s, e) = (a[0].trim(), a[1].trim());
                let Ok(si) = s.parse::<i64>() else {
                    return self.fail(|l, lab| messages::invalid_arg(l, lab, "first", "wordlist", s));
                };
                let Ok(ei) = e.parse::<i64>() else {
                    return self.fail(|l, lab| messages::invalid_arg(l, lab, "second", "wordlist", e));
                };
                if si < 0 || ei < 0 {
                    let (w, v) = if si < 0 { ("first", s) } else { ("second", e) };
                    return self.fail(|l, lab| messages::invalid_arg(l, lab, w, "wordlist", v));
                }
                if si == 0 {
                    return self.fail(messages::wordlist_zero);
                }
                let ws = words(&a[2]);
                if si > ei || si as usize > ws.len() {
                    String::new()
                } else {
                    ws[si as usize - 1..(ei as usize).min(ws.len())].join(" ")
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
            "wildcard" => join(words(&a[0]).into_iter().flat_map(glob::glob).collect()),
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
                let n = a[0].trim();
                if self.auto.contains_key(n) {
                    "automatic".to_string()
                } else {
                    self.vars.get(n).map_or("undefined", |v| v.origin.name()).to_string()
                }
            }
            "flavor" => {
                let n = a[0].trim();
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
            "shell" => self.run_shell(&a[0])?,
            "eval" => {
                self.eval_string(&a[0])?;
                String::new()
            }
            _ => String::new(),
        })
    }

    fn f_foreach(&mut self, args: &[&str]) -> R<String> {
        let var = self.expand(args[0])?.trim().to_string();
        let list = self.expand(args[1])?;
        let saved = self.vars.remove(&var);
        let mut out = Vec::new();
        for w in words(&list) {
            self.vars.set(&var, w.to_string(), Flavor::Simple, Origin::Automatic);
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

    pub(crate) fn restore(&mut self, name: &str, saved: Option<crate::vars::Var>) {
        self.vars.remove(name);
        if let Some(v) = saved {
            self.vars.set(name, v.value, v.flavor, v.origin);
        }
    }

    fn f_call(&mut self, args: &[&str]) -> R<String> {
        let fname = self.expand(args[0])?.trim().to_string();
        let mut params = vec![fname.clone()];
        for a in &args[1..] {
            params.push(self.expand(a)?);
        }
        if let Some(&(_, min, max)) = FUNCS.iter().find(|f| f.0 == fname) {
            // `$(call origin,X)`: a built-in function called by name, with already expanded arguments.
            let given = &params[1..];
            if given.len() >= min && (max == 0 || given.len() <= max) && !matches!(fname.as_str(), "foreach" | "call") {
                return match fname.as_str() {
                    "if" => Ok(if !given[0].trim().is_empty() {
                        given[1].clone()
                    } else {
                        given.get(2).cloned().unwrap_or_default()
                    }),
                    "or" => Ok(given.iter().find(|g| !g.trim().is_empty()).cloned().unwrap_or_default()),
                    "and" => Ok(if given.iter().all(|g| !g.trim().is_empty()) {
                        given.last().cloned().unwrap_or_default()
                    } else {
                        String::new()
                    }),
                    "value" => Ok(self.vars.get(given[0].trim()).map(|v| v.value.clone()).unwrap_or_default()),
                    _ => self.eager_function(&fname, given),
                };
            }
        }
        let Some(var) = self.vars.get(&fname) else { return Ok(String::new()) };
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
