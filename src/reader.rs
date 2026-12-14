//! Phase 1: logical lines, comments, recipe prefix, directives, conditionals, assignments, rules.

use crate::expand::{find_close, words};
use crate::messages::{self, R};
use crate::rules::{DcRule, DepLine, PatRule, RecipeLine, TVar};
use crate::state::{Loc, Make};
use crate::vars::{Flavor, Origin};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AssignOp {
    Recursive,
    Simple,
    /// `:::=`: expanded once, `$` re-escaped, recursive flavor.
    Escaped,
    Conditional,
    Append,
    Shell,
}

/// Split `lhs OP rhs` at the first assignment operator, skipping variable references.
/// Returns `None` when the first separator is a plain `:` (a rule) or there is none.
pub fn split_assignment(line: &str) -> Option<(&str, AssignOp, &str)> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'$' => match b.get(i + 1) {
                Some(&o @ (b'(' | b'{')) => {
                    let close = if o == b'(' { b')' } else { b'}' };
                    i = find_close(line, i + 2, o, close)? + 1;
                }
                _ => i += 2,
            },
            b':' => {
                let mut j = i;
                while j < b.len() && b[j] == b':' {
                    j += 1;
                }
                let n = j - i;
                if j < b.len() && b[j] == b'=' && n <= 3 {
                    let op = match n {
                        1 | 2 => AssignOp::Simple,
                        _ => AssignOp::Escaped,
                    };
                    return Some((&line[..i], op, &line[j + 1..]));
                }
                return None;
            }
            b'=' => {
                let (end, op) = match i.checked_sub(1).map(|k| b[k]) {
                    Some(b'?') => (i - 1, AssignOp::Conditional),
                    Some(b'+') => (i - 1, AssignOp::Append),
                    Some(b'!') => (i - 1, AssignOp::Shell),
                    _ => (i, AssignOp::Recursive),
                };
                return Some((&line[..end], op, &line[i + 1..]));
            }
            _ => i += 1,
        }
    }
    None
}

/// Whether `s` begins with an assignment operator (nothing before it names a variable).
fn starts_with_op(s: &str) -> bool {
    split_assignment(s).is_some_and(|(l, _, _)| l.trim().is_empty())
}

/// Position of the first top-level occurrence of `target`, skipping variable references.
fn find_top(line: &str, target: u8) -> Option<usize> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'$' => match b.get(i + 1) {
                Some(&o @ (b'(' | b'{')) => {
                    let close = if o == b'(' { b')' } else { b'}' };
                    i = find_close(line, i + 2, o, close)? + 1;
                }
                _ => i += 2,
            },
            // A colon after an odd run of backslashes is part of a name, not a separator.
            b':' if target == b':' && b[..i].iter().rev().take_while(|&&c| c == b'\\').count() % 2 == 1 => i += 1,
            c if c == target => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// Split a list of target or prerequisite names at blanks. A run of backslashes before a blank or a colon
/// collapses in pairs and an odd one makes the blank or colon part of the name; other backslashes are kept.
fn rule_words(s: &str, line_end: bool) -> Vec<String> {
    rule_words_at(s, line_end, false)
}

/// `before_colon`: the text ends where a colon was (a target list), so backslashes at its end pair up too.
fn rule_words_at(s: &str, line_end: bool, before_colon: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    // Trailing blanks never escape anything.
    let s = if line_end { s.trim_end_matches([' ', '\t']) } else { s };
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => {
                let mut k = 0;
                while b.get(i + k) == Some(&b'\\') {
                    k += 1;
                }
                let next = b.get(i + k).copied();
                if matches!(next, Some(b' ' | b'\t' | b':')) || (before_colon && next.is_none()) {
                    cur.push_str(&"\\".repeat(k / 2));
                    have = true;
                    i += k;
                    if k % 2 == 1 && i < b.len() {
                        cur.push(b[i] as char);
                        i += 1;
                    }
                } else {
                    cur.push_str(&s[i..i + k]);
                    have = true;
                    i += k;
                }
            }
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
                i += 1;
            }
            _ => {
                let ch = s[i..].chars().next().unwrap_or(' ');
                cur.push(ch);
                have = true;
                i += ch.len_utf8();
            }
        }
    }
    if have {
        out.push(cur);
    }
    out
}

/// Whether a variable name (before expansion) contains a blank outside variable references.
fn has_top_level_blank(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'$' => match b.get(i + 1) {
                Some(&o @ (b'(' | b'{')) => {
                    let close = if o == b'(' { b')' } else { b'}' };
                    match find_close(s, i + 2, o, close) {
                        Some(e) => i = e + 1,
                        None => return false,
                    }
                }
                _ => i += 2,
            },
            b' ' | b'\t' => return true,
            _ => i += 1,
        }
    }
    false
}

fn odd_trailing_backslashes(s: &str) -> bool {
    s.bytes().rev().take_while(|&c| c == b'\\').count() % 2 == 1
}

/// Non-recipe continuation: backslash-newline plus surrounding blanks become one space.
/// `.POSIX` was read: backslash-newline joins like POSIX.2 says.
pub static POSIX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn join_continuations(s: &str) -> String {
    if !s.contains("\\\n") {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(p) = rest.find("\\\n") {
        // Only a backslash that is not itself escaped continues the line.
        let before = &rest[..p];
        let escaped = before.bytes().rev().take_while(|&c| c == b'\\').count() % 2 == 1;
        if escaped {
            out.push_str(&rest[..p + 2]);
            rest = &rest[p + 2..];
            continue;
        }
        // Escaped backslashes before the continuation collapse in pairs.
        let k = before.bytes().rev().take_while(|&c| c == b'\\').count();
        let text = &before[..before.len() - (k - k / 2)];
        // `.POSIX`: blanks before the backslash stay and consecutive continuations are not condensed.
        let posix = POSIX.load(std::sync::atomic::Ordering::Relaxed);
        out.push_str(if k > 0 || posix { text } else { before.trim_end_matches([' ', '\t']) });
        out.push(' ');
        rest = rest[p + 2..].trim_start_matches([' ', '\t']);
        while !posix && rest.starts_with("\\\n") {
            rest = rest[2..].trim_start_matches([' ', '\t']);
        }
    }
    out.push_str(rest);
    out
}

/// Remove a trailing comment; `\#` is a literal `#`.
/// Remove leading `./` (and the slashes after it) from a target or prerequisite name.
pub fn norm_name(name: &str) -> String {
    let mut n = name;
    while let Some(rest) = n.strip_prefix("./") {
        let t = rest.trim_start_matches('/');
        if t.is_empty() {
            break;
        }
        n = t;
    }
    n.to_string()
}

pub fn strip_comment(s: &str) -> String {
    if !s.contains('#') {
        return s.to_string();
    }
    let mut out = String::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            // A run of backslashes before `#`: pairs collapse, an odd one quotes the `#`.
            let mut k = 0;
            while b.get(i + k) == Some(&b'\\') {
                k += 1;
            }
            if b.get(i + k) == Some(&b'#') {
                out.push_str(&"\\".repeat(k / 2));
                if k % 2 == 0 {
                    break;
                }
                out.push('#');
                i += k + 1;
            } else {
                out.push_str(&s[i..i + k]);
                i += k;
            }
        } else if b[i] == b'#' {
            break;
        } else if b[i] == b'$' && matches!(b.get(i + 1), Some(b'(' | b'{')) {
            // A `#` inside a variable reference or function call is not a comment.
            let open = b[i + 1];
            let close = if open == b'(' { b')' } else { b'}' };
            match crate::expand::find_close(s, i + 2, open, close) {
                Some(end) => {
                    out.push_str(&s[i..=end]);
                    i = end + 1;
                }
                None => {
                    out.push('$');
                    i += 1;
                }
            }
        } else {
            let ch = s[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

struct Cond {
    parent_active: bool,
    active: bool,
    taken: bool,
    seen_else: bool,
}

struct RuleCtx {
    targets: Vec<String>,
    id: usize,
    /// Index into `Rules::patterns` when the rule is a pattern rule.
    pat: Option<usize>,
    /// The other pattern rules a line with several suffix-rule targets defines (they share the recipe).
    more_pats: Vec<usize>,
    /// Where the recipe of an identical suffix rule that this one replaces starts.
    replaced_recipe: Option<Loc>,
    double: bool,
    /// Index into `Rules::groups` for a `&:` rule.
    group: Option<usize>,
    /// Where the rule line is.
    loc: Option<Loc>,
    /// How many normal and order-only prerequisites the rule line gave.
    deps: (usize, usize),
}

#[derive(Default)]
struct Ctx {
    conds: Vec<Cond>,
    rule: Option<RuleCtx>,
}

struct Src<'a> {
    lines: Vec<&'a str>,
    pos: usize,
}

fn first_word(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    match s.find(|c: char| c.is_whitespace()) {
        Some(p) => (&s[..p], s[p..].trim_start()),
        None => (s, ""),
    }
}

/// Messages number the commands of a recipe from the first one: each is one line after the previous
/// command, whatever blank lines, comments or continuations lie between them.
fn numbered(prev: &[RecipeLine], loc: &Loc) -> Loc {
    match prev.first() {
        Some(f) => Loc { file: f.loc.file.clone(), line: f.loc.line + prev.len() },
        None => loc.clone(),
    }
}

impl Make {
    /// Read a makefile from disk (appends to `MAKEFILE_LIST`).
    pub fn read_makefile(&mut self, path: &str) -> std::io::Result<R<()>> {
        self.read_makefile_as(path, None)
    }

    /// Like `read_makefile`; `shown` is the name used in messages (an included file is named as written in the
    /// `include` line even when it was found through `-I`).
    pub fn read_makefile_as(&mut self, path: &str, shown: Option<&str>) -> std::io::Result<R<()>> {
        if path != "-" && std::fs::metadata(path).is_ok_and(|m| m.is_dir()) {
            return Ok(Err(crate::Fatal(format!("{}: *** {path}: Is a directory.  Stop.", self.label()))));
        }
        let hold: Option<std::fs::File>;
        let (bytes, path) = if path == "-" {
            hold = None;
            // GNU copies standard input to a temporary file and names that file in messages. A restarted run
            // gets the text (and the name) from the run that read it, since standard input is used up.
            use std::io::Read;
            let handed = std::env::var("ITERUM_STDIN_MAKEFILE").ok().and_then(|f| {
                let name = std::env::var("ITERUM_STDIN_NAME").ok()?;
                let bytes = std::fs::read(&f).ok()?;
                let _ = std::fs::remove_file(&f);
                Some((bytes, name))
            });
            let (b, name) = match handed {
                Some(h) => h,
                None => {
                    let mut b = Vec::new();
                    std::io::stdin().read_to_end(&mut b)?;
                    let tag = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.subsec_nanos() ^ std::process::id());
                    let name = format!("/tmp/Gm{tag:08x}");
                    // The copy exists (private) until the run ends, so `$(wildcard)`, `$(file <)` and recipes see it.
                    use std::os::unix::fs::OpenOptionsExt;
                    let copy = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&name);
                    if copy.and_then(|mut f| std::io::Write::write_all(&mut f, &b)).is_ok() {
                        self.stdin_tmp = Some(name.clone());
                    }
                    (b, name)
                }
            };
            self.stdin_makefile = Some((name.clone(), b.clone()));
            (b, name)
        } else {
            // The file stays open while it is read, nested includes included, so that GNU make's descriptor
            // limit applies to a makefile that includes itself.
            use std::io::Read;
            // Deeper nesting than any sane limit on open files is cut short the same way.
            if self.include_depth >= 4000 {
                return Err(std::io::Error::from_raw_os_error(24));
            }
            let mut f = std::fs::File::open(path)?;
            let mut b = Vec::new();
            f.read_to_end(&mut b)?;
            hold = Some(f);
            (b, path.to_string())
        };
        let _hold = hold;
        let path = path.as_str();
        self.makefiles_read.push(path.to_string());
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let list = self.vars.get("MAKEFILE_LIST").map(|v| v.value.clone()).unwrap_or_default();
        let list = if list.is_empty() { path.to_string() } else { format!("{list} {path}") };
        self.vars.set("MAKEFILE_LIST", list, Flavor::Simple, Origin::File);
        self.include_depth += 1;
        let r = self.read_text(shown.unwrap_or(path), &text, 1, true);
        self.include_depth -= 1;
        Ok(r)
    }

    /// `$(eval)`: parse a string as makefile content at the current location.
    pub fn eval_string(&mut self, text: &str) -> R<()> {
        let saved = self.loc.clone();
        let (file, line) = saved.as_ref().map_or(("<eval>".to_string(), 1), |l| (l.file.clone(), l.line));
        // Every line of the text is reported at the line of the `$(eval)` itself.
        let r = self.read_text(&file, text, line, false);
        self.loc = saved;
        r
    }

    pub fn read_text(&mut self, file: &str, text: &str, first_line: usize, numbered: bool) -> R<()> {
        let mut lines: Vec<&str> = text.split('\n').collect();
        if lines.last() == Some(&"") {
            lines.pop();
        }
        let total = lines.len();
        let mut src = Src { lines, pos: 0 };
        let mut ctx = Ctx::default();
        while src.pos < total {
            let start = src.pos;
            let mut logical = src.lines[src.pos].trim_end_matches('\r').to_string();
            src.pos += 1;
            while odd_trailing_backslashes(&logical) && src.pos < total {
                logical.push('\n');
                logical.push_str(src.lines[src.pos].trim_end_matches('\r'));
                src.pos += 1;
            }
            self.loc = Some(Loc { file: file.to_string(), line: if numbered { first_line + start } else { first_line } });
            self.process_line(&mut ctx, &logical, &mut src, file, first_line)?;
        }
        if !ctx.conds.is_empty() {
            self.loc = Some(Loc { file: file.to_string(), line: if numbered { first_line + text.matches('\n').count() } else { first_line } });
            return self.fail(messages::missing_endif);
        }
        for (loc, id) in std::mem::take(&mut self.rules.group_pending) {
            if !self.rules.recipe_seen.contains(&id) {
                return Err(messages::group_needs_recipe(Some(&loc), &self.label()));
            }
        }
        Ok(())
    }

    fn process_line(&mut self, ctx: &mut Ctx, logical: &str, src: &mut Src, file: &str, first_line: usize) -> R<()> {
        let active = ctx.conds.last().is_none_or(|c| c.active);
        let prefixed = logical.starts_with(self.recipe_prefix);
        if prefixed && ctx.rule.is_some() {
            if active {
                let mut text = String::new();
                for (k, part) in logical.split('\n').enumerate() {
                    if k > 0 {
                        text.push('\n');
                    }
                    text.push_str(part.strip_prefix(self.recipe_prefix).unwrap_or(part));
                }
                let loc = self.loc.clone().unwrap_or(Loc { file: file.to_string(), line: first_line });
                self.add_recipe_line(ctx, loc, Some(text));
            }
            return Ok(());
        }
        let joined = join_continuations(logical);
        let stripped = strip_comment(&joined);
        let line = stripped.trim_start();
        if line.trim().is_empty() {
            return Ok(());
        }
        let (kw, rest) = first_word(line);
        // The keyword may be glued to a parenthesis: `ifeq(a,b)`.
        let (kw, rest) = match kw.find('(') {
            Some(p) if matches!(&kw[..p], "ifeq" | "ifneq") => (&line[..p], line[p..].trim_start()),
            _ => (kw, rest),
        };
        // A keyword directly followed by an assignment operator is a variable name (`export = 1`).
        let kw = if starts_with_op(rest) { "" } else { kw };
        match kw {
            "ifeq" | "ifneq" | "ifdef" | "ifndef" => {
                if !active {
                    ctx.conds.push(Cond { parent_active: false, active: false, taken: true, seen_else: false });
                } else {
                    let c = self.eval_cond(kw, rest)?;
                    ctx.conds.push(Cond { parent_active: true, active: c, taken: c, seen_else: false });
                }
                return Ok(());
            }
            "else" => {
                if !rest.is_empty() && !matches!(first_word(rest).0, "ifeq" | "ifneq" | "ifdef" | "ifndef") {
                    if let Some(l) = &self.loc {
                        self.err(&messages::extraneous_text(l, "else"));
                    }
                    return self.process_line(ctx, "else", src, file, first_line);
                }
                let Some(top) = ctx.conds.last() else {
                    return self.fail(|l, lab| messages::extraneous(l, lab, "else"));
                };
                if top.seen_else {
                    return self.fail(messages::only_one_else);
                }
                let (parent, taken) = (top.parent_active, top.taken);
                let (new_active, new_taken, seen) = if !parent || taken {
                    (false, true, rest.is_empty())
                } else if rest.is_empty() {
                    (true, true, true)
                } else {
                    let (k2, r2) = first_word(rest);
                    if !matches!(k2, "ifeq" | "ifneq" | "ifdef" | "ifndef") {
                        return self.fail(messages::invalid_conditional);
                    }
                    let c = self.eval_cond(k2, r2)?;
                    (c, c, false)
                };
                let top = ctx.conds.last_mut().expect("checked above");
                top.active = new_active;
                top.taken = top.taken || new_taken;
                top.seen_else = seen;
                return Ok(());
            }
            "endif" => {
                if !rest.is_empty() {
                    if let Some(l) = &self.loc {
                        self.err(&messages::extraneous_text(l, "endif"));
                    }
                }
                if ctx.conds.pop().is_none() {
                    return self.fail(|l, lab| messages::extraneous(l, lab, "endif"));
                }
                return Ok(());
            }
            _ => {}
        }
        if !active {
            let mut k = kw;
            let mut r = rest;
            while matches!(k, "override" | "export" | "private") && !starts_with_op(r) {
                let (k2, r2) = first_word(r);
                k = k2;
                r = r2;
            }
            if k == "define" {
                self.skip_define(src);
            }
            return Ok(());
        }
        if self.directive(kw, rest, src, false, None)? {
            ctx.rule = None;
            return Ok(());
        }
        if let Some((lhs, op, rhs)) = split_assignment(line) {
            self.assign(lhs, op, rhs, Origin::File)?;
            ctx.rule = None;
            return Ok(());
        }
        if let Some(colon) = find_top(line, b':') {
            return self.add_rule(ctx, line, &joined, logical, colon);
        }
        // No separator: fine if the line expands to nothing (`$(info ...)`, `$(eval ...)`).
        ctx.rule = None;
        if prefixed {
            return self.fail(messages::recipe_before_target);
        }
        let expanded = self.expand(line)?;
        if expanded.trim().is_empty() {
            return Ok(());
        }
        self.fail(messages::missing_separator)
    }

    /// Skip the body of a `define` inside an inactive conditional.
    fn skip_define(&mut self, src: &mut Src) {
        let mut depth = 1;
        while src.pos < src.lines.len() {
            let nc = strip_comment(src.lines[src.pos]);
            src.pos += 1;
            match first_word(&nc).0 {
                "define" => depth += 1,
                "endef" => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    /// Handle `define`, `undefine`, `override`, `export`, `unexport`, `private`, `include`, `vpath`.
    /// Returns whether the line was a directive.
    fn directive(
        &mut self,
        kw: &str,
        rest: &str,
        src: &mut Src,
        overriding: bool,
        export: Option<bool>,
    ) -> R<bool> {
        let origin = if overriding { Origin::Override } else { Origin::File };
        match kw {
            "define" => {
                let (lhs, op) = match split_assignment(rest) {
                    Some((l, op, _)) => (l, op),
                    None => (rest, AssignOp::Recursive),
                };
                if lhs.trim().is_empty() {
                    return self.fail(messages::empty_variable_name);
                }
                let mut body: Vec<&str> = Vec::new();
                let mut depth = 1;
                let mut closed = false;
                while src.pos < src.lines.len() {
                    let l = src.lines[src.pos].trim_end_matches('\r');
                    src.pos += 1;
                    let nc = strip_comment(l);
                    let (w, _) = first_word(&nc);
                    if w == "define" {
                        depth += 1;
                    } else if w == "endef" {
                        depth -= 1;
                        if depth == 0 {
                            closed = true;
                            if !first_word(&nc).1.trim().is_empty() {
                                let loc = Loc { file: self.loc.as_ref().map_or(String::new(), |l| l.file.clone()), line: self.loc.as_ref().map_or(0, |l| l.line) + body.len() + 1 };
                                self.err(&messages::extraneous_text(&loc, "endef"));
                            }
                            break;
                        }
                    }
                    body.push(l);
                }
                if !closed {
                    return self.fail(messages::missing_endef);
                }
                let name = self.assign_value(lhs, op, &join_continuations(&body.join("\n")), origin, false)?;
                if let Some(e) = export {
                    self.vars.set_export(&name, e);
                }
                Ok(true)
            }
            "undefine" => {
                let n = self.expand(rest)?;
                if n.trim().is_empty() {
                    return self.fail(messages::empty_variable_name);
                }
                let name = n.trim();
                if self.vars.may_set(name, origin) {
                    self.vars.remove(name);
                }
                Ok(true)
            }
            "override" | "private" => {
                let (k2, r2) = first_word(rest);
                let was_private = self.private_flag;
                if kw == "private" {
                    self.private_flag = true;
                }
                let ov = overriding || kw == "override";
                let r = if matches!(k2, "define" | "export" | "unexport" | "override" | "private" | "undefine") && !starts_with_op(r2) {
                    self.directive(k2, r2, src, ov, export)
                } else {
                    match split_assignment(rest) {
                        Some((l, op, r)) => {
                            let name = self.assign(l, op, r, if ov { Origin::Override } else { Origin::File });
                            match name {
                                Ok(name) => {
                                    if let Some(e) = export {
                                        self.vars.set_export(&name, e);
                                    }
                                    Ok(true)
                                }
                                Err(f) => Err(f),
                            }
                        }
                        None => self.fail(messages::missing_separator),
                    }
                };
                self.private_flag = was_private;
                r
            }
            "export" | "unexport" => {
                let on = kw == "export";
                if rest.is_empty() {
                    self.vars.export_all = on;
                    return Ok(true);
                }
                let (k2, r2) = first_word(rest);
                if matches!(k2, "define" | "override" | "private") && !starts_with_op(r2) {
                    return self.directive(k2, r2, src, overriding, Some(on));
                }
                {
                    // A single name takes the assignment; several names are just a list (the `=` and the
                    // value words are then names too).
                    if let Some((l, op, r)) = split_assignment(rest).filter(|(l, _, _)| words(l).len() <= 1) {
                        let name = self.assign_value(l, op, r.trim_start(), origin, false)?;
                        self.vars.set_export(&name, on);
                        return Ok(true);
                    }
                }
                let names = self.expand(rest)?;
                for n in words(&names) {
                    self.vars.set_export(n, on);
                }
                Ok(true)
            }
            "include" | "-include" | "sinclude" => {
                let optional = kw != "include";
                let names = self.expand(rest)?;
                let here = self.loc.clone();
                for w in words(&names) {
                    let mut files = if w.contains(['*', '?', '[']) { crate::glob::glob(w) } else { Vec::new() };
                    if files.is_empty() {
                        files.push(w.to_string());
                    }
                    for f in files {
                        let f = norm_name(&f);
                        let mut found = None;
                        let mut candidates = vec![f.clone()];
                        if !f.starts_with('/') {
                            candidates.extend(self.include_dirs_list().iter().map(|d| norm_name(&format!("{d}/{f}"))));
                        }
                        for c in candidates {
                            if std::fs::metadata(&c).is_ok() {
                                found = Some(c);
                                break;
                            }
                        }
                        match found {
                            Some(c) => {
                                match self.read_makefile_as(&c, Some(&f)) {
                                    Ok(r) => r?,
                                    Err(e) if e.raw_os_error() == Some(24) => {
                                        return self.fail(|l, lab| messages::fatal(l, lab, "Too many open files"));
                                    }
                                    Err(e) => {
                                        self.include_reasons.insert(f.clone(), messages::io_reason(&e));
                                        if let Some(l) = &here {
                                            self.missing_includes.push((l.clone(), f, optional));
                                        }
                                    }
                                }
                                self.loc = here.clone();
                            }
                            None => {
                                if let Some(l) = &here {
                                    self.missing_includes.push((l.clone(), f, optional));
                                }
                            }
                        }
                    }
                }
                Ok(true)
            }
            "vpath" => {
                let text = self.expand(rest)?;
                let ws = words(&text);
                match ws.split_first() {
                    None => self.rules.vpaths.clear(),
                    Some((pat, dirs)) => {
                        if dirs.is_empty() {
                            self.rules.vpaths.retain(|(p, _)| p != pat);
                        } else {
                            let list: Vec<String> = dirs
                                .iter()
                                .flat_map(|d| d.split(':'))
                                .filter(|d| !d.is_empty())
                                .map(String::from)
                                .collect();
                            self.rules.vpaths.push((pat.to_string(), list));
                        }
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn eval_cond(&mut self, kw: &str, rest: &str) -> R<bool> {
        match kw {
            "ifdef" | "ifndef" => {
                let name = self.expand(rest)?;
                if words(&name).len() > 1 {
                    return self.fail(messages::invalid_conditional);
                }
                let defined = self.vars.get(name.trim()).is_some_and(|v| !v.value.is_empty());
                Ok(defined == (kw == "ifdef"))
            }
            _ => {
                let Some((a, b, extra)) = split_eq_args(rest) else {
                    return self.fail(messages::invalid_conditional);
                };
                if extra {
                    if let Some(l) = &self.loc {
                        self.err(&messages::extraneous_text(l, kw));
                    }
                }
                let (a, b) = (self.expand(&a)?, self.expand(&b)?);
                Ok((a == b) == (kw == "ifeq"))
            }
        }
    }

    /// Perform an assignment; returns the (expanded) variable name.
    pub fn assign(&mut self, lhs: &str, op: AssignOp, rhs: &str, origin: Origin) -> R<String> {
        self.assign_value(lhs, op, rhs.trim_start(), origin, true)
    }

    /// Like `assign`, but the value is used as is (a `define` body keeps its leading blanks).
    pub fn assign_value(&mut self, lhs: &str, op: AssignOp, rhs: &str, origin: Origin, check_name: bool) -> R<String> {
        let name = self.expand(lhs)?.trim().to_string();
        if name.is_empty() {
            return self.fail(messages::empty_variable_name);
        }
        if check_name && has_top_level_blank(lhs.trim()) {
            return if matches!(op, AssignOp::Simple | AssignOp::Escaped) {
                self.fail(messages::empty_variable_name)
            } else {
                self.fail(messages::missing_separator)
            };
        }
        if let Some(idx) = self.shadow.iter().position(|(n, _)| *n == name) {
            // The recipe sees a target-specific value: the assignment goes to the global variable underneath.
            let mut shadow = std::mem::take(&mut self.shadow);
            let overlay = self.vars.remove(&name);
            if let Some(g) = shadow[idx].1.take() {
                self.vars.put(&name, g);
            }
            let r = self.assign_value(lhs, op, rhs, origin, false);
            shadow[idx].1 = self.vars.remove(&name);
            if let Some(o) = overlay {
                self.vars.put(&name, o);
            }
            self.shadow = shadow;
            return r;
        }
        let stores = self.vars.stores;
        match op {
            AssignOp::Recursive => {
                self.vars.set(&name, rhs.to_string(), Flavor::Recursive, origin);
            }
            AssignOp::Simple => {
                let v = self.expand(rhs)?;
                self.vars.set(&name, v, Flavor::Simple, origin);
            }
            AssignOp::Escaped => {
                let v = self.expand(rhs)?.replace('$', "$$");
                self.vars.set(&name, v, Flavor::Recursive, origin);
            }
            AssignOp::Conditional => {
                if self.vars.get(&name).is_none() {
                    self.vars.set(&name, rhs.to_string(), Flavor::Recursive, origin);
                }
            }
            AssignOp::Shell => {
                let cmd = self.expand(rhs)?;
                let v = self.run_shell(&cmd, false)?;
                self.vars.set(&name, v, Flavor::Recursive, origin);
            }
            AssignOp::Append => match self.vars.get(&name).cloned() {
                None => {
                    self.vars.set(&name, rhs.to_string(), Flavor::Recursive, origin);
                }
                Some(old) => {
                    if self.vars.may_set(&name, origin) {
                        let add = if old.flavor == Flavor::Simple { self.expand(rhs)? } else { rhs.to_string() };
                        let value = if old.value.is_empty() { add } else { format!("{} {}", old.value, add) };
                        self.vars.set(&name, value, old.flavor, origin);
                    } else {
                        self.vars.note_blocked(&name, origin);
                    }
                }
            },
        }
        if name == "MAKEFLAGS" && self.vars.stores != stores && origin == Origin::File {
            self.apply_makeflags()?;
        }
        if self.vars.stores != stores {
            let (loc, private) = (self.loc.clone(), self.private_flag);
            if let Some(v) = self.vars.get_mut(&name) {
                v.loc = loc;
                v.private = private;
            }
        }
        if name == ".RECIPEPREFIX" {
            self.recipe_prefix = self.vars.get(&name).and_then(|v| v.value.chars().next()).unwrap_or('\t');
        }
        Ok(name)
    }

    fn add_recipe_line(&mut self, ctx: &mut Ctx, loc: Loc, text: Option<String>) {
        let Some(rule) = ctx.rule.as_ref() else { return };
        self.rules.recipe_seen.insert(rule.id);
        if rule.double {
            self.rules.recipe_seen.insert(rule.id);
            for t in rule.targets.clone() {
                if let Some(d) = self.rules.entry(&t).dc.last_mut() {
                    if let Some(text) = &text {
                        d.recipe.push(RecipeLine { loc: numbered(&d.recipe, &loc), text: text.clone() });
                    }
                }
            }
            return;
        }
        if let Some(i) = rule.pat {
            let all: Vec<usize> = std::iter::once(i).chain(rule.more_pats.iter().copied()).collect();
            let replaced = ctx.rule.as_mut().and_then(|r| r.replaced_recipe.take());
            if let Some(old) = replaced {
                if text.as_ref().is_some_and(|t| !t.is_empty()) {
                    let name = self.rules.patterns.get(i).map(|p| match &p.suffix {
                        Some((a, b)) => format!("{a}{b}"),
                        None => p.prereqs.first().map(|x| x.trim_start_matches('%').to_string()).unwrap_or_default(),
                    }).unwrap_or_default();
                    self.err(&messages::overriding_recipe(&loc, &name));
                    self.err(&messages::ignoring_old_recipe(&old, &name));
                }
            }
            if let Some(text) = text {
                for i in all {
                    if let Some(p) = self.rules.patterns.get_mut(i) {
                        p.recipe.push(RecipeLine { loc: numbered(&p.recipe, &loc), text: text.clone() });
                    }
                }
            }
            return;
        }
        let (id, targets, group, deps) = (rule.id, rule.targets.clone(), rule.group, rule.deps);
        let rule_loc = rule.loc.clone().unwrap_or(loc.clone());
        self.rules.recipe_seen.insert(id);
        let mut regrouped: Vec<String> = Vec::new();
        for t in targets {
            let tg = self.rules.entry(&t);
            if t == ".WAIT" && tg.recipe_rule != id {
                let m = format!("{}: .WAIT should not have commands", rule_loc);
                self.err(&m);
            }
            let tg = self.rules.entry(&t);
            if tg.recipe_rule != id {
                if tg.has_recipe && tg.recipe_rule != 0 {
                    let old = tg.recipe_loc.clone();
                    let msg = messages::overriding_recipe(&loc, &t);
                    tg.recipe.clear();
                    self.err(&msg);
                    if let Some(old) = old {
                        self.err(&messages::ignoring_old_recipe(&old, &t));
                    }
                }
                let tg = self.rules.entry(&t);
                tg.recipe_rule = id;
                tg.promote_last(deps.0, deps.1);
                tg.recipe_loc = Some(loc.clone());
                tg.has_recipe = true;
                // A new recipe takes the target out of the group of the old one.
                // The old group keeps the member: its other members still list it (membership is asymmetric).
                if tg.group.take().is_some() && group.is_some() {
                    regrouped.push(messages::overriding_group(&loc, &t));
                }
                self.rules.entry(&t).group = group;
            }
            if let Some(text) = &text {
                let tg = self.rules.entry(&t);
                let at = numbered(&tg.recipe, &loc);
                tg.recipe.push(RecipeLine { loc: at, text: text.clone() });
            }
        }
        for m in regrouped.into_iter().rev() {
            self.err(&m);
        }
    }

    /// Store a pattern rule (an identical earlier one is replaced) and make it the current rule.
    fn start_pattern(&mut self, ctx: &mut Ctx, rule: PatRule, inline: Option<String>) -> R<()> {
        self.start_patterns(ctx, vec![rule], inline)
    }

    /// Store pattern rules that share one recipe (a line naming several suffix rules).
    fn start_patterns(&mut self, ctx: &mut Ctx, rules: Vec<PatRule>, inline: Option<String>) -> R<()> {
        self.rules.next_rule_id += 1;
        let id = self.rules.next_rule_id;
        let mut replaced_recipe = None;
        let is_suffix = |p: &PatRule| p.suffix.is_some() || p.from_suffix;
        let mut slots: Vec<usize> = Vec::new();
        for rule in rules {
            let same = |p: &PatRule| p.targets == rule.targets && p.prereqs == rule.prereqs;
            // Defining a suffix rule again replaces it, with the same warnings as for an ordinary target;
            // an identical pattern rule of the makefile comes first and keeps the lead.
            if is_suffix(&rule) {
                if let Some(old) = self.rules.patterns.iter().find(|p| same(p) && is_suffix(p) && !p.builtin).and_then(|p| p.recipe.first()) {
                    replaced_recipe = Some(old.loc.clone());
                }
            }
            let keeps_lead = is_suffix(&rule) && self.rules.patterns.iter().any(|p| same(p) && !is_suffix(p) && !p.builtin);
            self.rules.patterns.retain(|p| !same(p) || (keeps_lead && !is_suffix(p) && !p.builtin));
            // Suffix rules come after the pattern rules, whatever the order they were written in.
            let at = if is_suffix(&rule) {
                self.rules.patterns.len()
            } else {
                self.rules.patterns.iter().position(|p| is_suffix(p) && !p.builtin).unwrap_or(self.rules.patterns.len())
            };
            self.rules.patterns.insert(at, rule);
            slots.push(at);
        }
        let idx = slots[0];
        let more_pats = slots[1..].to_vec();
        ctx.rule = Some(RuleCtx { targets: Vec::new(), id, pat: Some(idx), more_pats, replaced_recipe, double: false, group: None, loc: None, deps: (0, 0) });
        if let Some(text) = inline {
            let loc = self.loc.clone().unwrap_or(Loc { file: String::new(), line: 0 });
            if text.is_empty() {
                // `%.x: ;` is a rule with an empty recipe, unlike `%.x:` which cancels the rule.
                for i in slots.iter().copied() {
                    self.rules.patterns[i].recipe.push(RecipeLine { loc: loc.clone(), text: String::new() });
                }
                self.rules.recipe_seen.insert(id);
            } else {
                self.add_recipe_line(ctx, loc, Some(text));
            }
        }
        Ok(())
    }

    /// `.c.o` or `.c` with known suffixes, as the equivalent pattern rule.
    pub(crate) fn suffix_rule_for(&self, t: &str) -> Option<PatRule> {
        self.suffix_rule(t)
    }

    fn suffix_rule(&self, t: &str) -> Option<PatRule> {
        let sufs = &self.rules.suffixes;
        if sufs.iter().any(|s| s == t) {
            return Some(PatRule { targets: vec!["%".into()], prereqs: vec![format!("%{t}")], from_suffix: true, ..PatRule::default() });
        }
        for a in sufs {
            if let Some(b) = t.strip_prefix(a.as_str()) {
                if sufs.iter().any(|s| s == b) {
                    return Some(PatRule {
                        targets: vec![format!("%{b}")],
                        prereqs: vec![format!("%{a}")],
                        suffix: Some((a.clone(), b.to_string())),
                        ..PatRule::default()
                    });
                }
            }
        }
        None
    }

    fn add_rule(&mut self, ctx: &mut Ctx, line: &str, joined: &str, raw: &str, colon: usize) -> R<()> {
        let mut lhs = &line[..colon];
        let mut after = &line[colon + 1..];
        let double = after.starts_with(':');
        if double {
            after = &after[1..];
        }
        let grouped = lhs.trim_end().ends_with('&');
        if grouped {
            lhs = lhs.trim_end().trim_end_matches('&');
        }
        let semi = find_top(after, b';');
        let prereq_raw = semi.map_or(after, |p| &after[..p]);
        {
            let (mut overriding, mut private, mut export, mut body) = (false, false, None, prereq_raw.trim_start());
            loop {
                let (w, r) = first_word(body);
                match w {
                    "override" => overriding = true,
                    "private" => private = true,
                    "export" => export = Some(true),
                    "unexport" => export = Some(false),
                    _ => break,
                }
                body = r;
            }
            if let Some((lhs_v, op, rhs_v)) = split_assignment(body) {
                let targets_s = self.expand(lhs)?;
                // `:=`, `:::=` and `!=` are evaluated when the line is read, with the target-specific
                // variables the target already has; the value is kept with `$` doubled so that assigning it
                // later restores the same text.
                let eager = matches!(op, AssignOp::Simple | AssignOp::Escaped | AssignOp::Shell);
                for t in words(&targets_s).into_iter().map(norm_name) {
                    let (mut op, mut rhs_text) = (op, rhs_v.trim_start().to_string());
                    if eager {
                        let prior: Vec<(TVar, usize)> = if t.contains('%') {
                            Vec::new()
                        } else {
                            let d = self.scope_depth;
                            self.rules.get(&t).map(|e| e.vars.iter().cloned().map(|v| (v, d)).collect()).unwrap_or_default()
                        };
                        let saved_scope = std::mem::replace(&mut self.scope, prior);
                        let applied = self.apply_scope();
                        let evaluated = match applied {
                            Ok(undo) => {
                                let r = self.expand(rhs_v.trim_start()).and_then(|e| match op {
                                    AssignOp::Shell => self.run_shell(&e, false),
                                    _ => Ok(e),
                                });
                                for (n, v) in undo.into_iter().rev() {
                                    self.restore(&n, v);
                                }
                                r
                            }
                            Err(e) => Err(e),
                        };
                        self.scope = saved_scope;
                        let v = evaluated?;
                        match op {
                            AssignOp::Shell => {
                                op = AssignOp::Recursive;
                                rhs_text = v;
                            }
                            AssignOp::Escaped => {
                                op = AssignOp::Recursive;
                                rhs_text = v.replace('$', "$$");
                            }
                            _ => rhs_text = v.replace('$', "$$"),
                        }
                    }
                    let tv = TVar { name: lhs_v.trim().to_string(), op, rhs: rhs_text, overriding, private, export, loc: self.loc.clone() };
                    if t.contains('%') {
                        self.rules.pattern_vars.push((t, tv));
                    } else {
                        self.rules.entry(&t).vars.push(tv);
                    }
                }
                ctx.rule = None;
                return Ok(());
            }
        }
        let static_split = find_top(prereq_raw, b':');
        let inline: Option<String> = semi.map(|p| {
            // The recipe text keeps its comments: take it from the line before comment stripping.
            let offset = find_top(joined, b';').unwrap_or(line.len() - after.len() + p) + 1;
            // Backslash-newlines of the recipe are kept (they show under `-n`), the tab of a continued line goes.
            if raw.contains("\\\n") {
                if let Some(want) = joined.get(..offset) {
                    let hit = raw.match_indices(';').find(|(i, _)| join_continuations(&raw[..=*i]) == want);
                    if let Some((i, _)) = hit {
                        let mut text = String::new();
                        for (k, part) in raw[i + 1..].trim_start().split('\n').enumerate() {
                            if k > 0 {
                                text.push('\n');
                            }
                            text.push_str(if k > 0 { part.strip_prefix(self.recipe_prefix).unwrap_or(part) } else { part });
                        }
                        return text;
                    }
                }
            }
            joined.get(offset..).unwrap_or("").trim_start().to_string()
        });
        if let Some(l) = self.recipe_loc.clone() {
            return Err(messages::fatal(Some(&l), &self.label(), "prerequisites cannot be defined in recipes"));
        }
        let targets_s = self.expand(lhs)?;
        let mut targets: Vec<String> = crate::glob::expand_names(rule_words_at(&targets_s, false, true).iter().map(|w| norm_name(w)).collect(), false);
        let (static_pat, prereq_s) = match static_split {
            Some(c2) => (Some(norm_name(self.expand(&prereq_raw[..c2])?.trim())), self.expand(&prereq_raw[c2 + 1..])?),
            None => (None, self.expand(prereq_raw)?),
        };
        if let Some(p) = &static_pat {
            if p.is_empty() {
                return self.fail(messages::static_missing_pattern);
            }
            if rule_words(p, true).len() > 1 {
                return self.fail(|l, lab| messages::fatal(l, lab, "multiple target patterns"));
            }
            if crate::expand::split_pattern(p).1.is_none() {
                return self.fail(messages::static_no_percent);
            }
            // The targets are plain names there: an unescaped `%` mixes the two kinds of rule, `\%` is a `%`.
            let plain: Option<Vec<String>> = targets.iter().map(|t| crate::expand::unescape_percent(t)).collect();
            match plain {
                Some(names) => targets = names,
                None => return self.fail(|l, lab| messages::fatal(l, lab, "mixed implicit and static pattern rules")),
            }
        }
        let (normal_s, order_s) = match split_bar(&prereq_s) {
            Some((a, b)) => (a.to_string(), b.to_string()),
            None => (prereq_s.clone(), String::new()),
        };
        let split = |t: &str, last: bool| -> Vec<String> {
            if self.rules.second_expansion {
                split_deferred(t).into_iter().map(|w| norm_name(&w)).collect()
            } else {
                rule_words(t, last).iter().map(|w| norm_name(w)).collect()
            }
        };
        let (mut normal, mut order) = (crate::glob::expand_words(split(&normal_s, order_s.is_empty())), crate::glob::expand_words(split(&order_s, true)));
        // `.WAIT` only orders prerequisites: it is no target and stays out of the lists.
        let had_wait = normal.iter().chain(order.iter()).any(|w| w == ".WAIT");
        normal.retain(|w| w != ".WAIT");
        order.retain(|w| w != ".WAIT");
        if targets.is_empty() {
            ctx.rule = None;
            return Ok(());
        }
        let mixed = targets.iter().any(|t| t.contains('%')) && targets.iter().any(|t| !t.contains('%'));
        if static_pat.is_none() && mixed && !targets[0].contains('%') {
            // Observed: only a warning, and every name is then an ordinary target (`%.x` included).
            if let Some(l) = &self.loc {
                self.err(&format!("{l}: *** mixed implicit and normal rules: deprecated syntax"));
            }
        } else if static_pat.is_none() && mixed {
            return self.fail(messages::mixed_implicit);
        }
        if static_pat.is_none() && targets.iter().any(|t| t.contains('%')) && !(mixed && !targets[0].contains('%')) {
            let rule = PatRule { targets, prereqs: normal, order_only: order, terminal: double, ..PatRule::default() };
            self.start_pattern(ctx, rule, inline)?;
            if grouped {
                if let (Some(rc), Some(loc)) = (&ctx.rule, self.loc.clone()) {
                    self.rules.group_pending.push((loc, rc.id));
                }
            }
            return Ok(());
        }
        if static_pat.is_none() && !targets.is_empty() {
            let suffix_rules: Vec<PatRule> = targets.iter().filter_map(|t| self.suffix_rule(t)).collect();
            let has_prereqs = !normal.is_empty() || !order.is_empty();
            let all_suffix = suffix_rules.len() == targets.len();
            if all_suffix {
                if has_prereqs {
                    // GNU make warns once for every way the two suffixes appear in the suffix list.
                    for r in &suffix_rules {
                        if let (Some((a, b)), Some(l)) = (&r.suffix, &self.loc) {
                            let count = |x: &String| self.rules.suffixes.iter().filter(|s| *s == x).count();
                            let m = messages::warning(Some(l), &self.label(), "warning: ignoring prerequisites on suffix rule definition");
                            for _ in 0..count(a) * count(b) {
                                self.err(&m);
                            }
                        }
                    }
                }
                return self.start_patterns(ctx, suffix_rules, inline);
            }
        }
        if !double && !targets.is_empty() && static_pat.is_none() {
            // A name repeated in one single-colon rule is warned about and kept once.
            let mut seen: Vec<String> = Vec::new();
            for t in std::mem::take(&mut targets) {
                let special = t.strip_prefix('.').is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'));
                if seen.contains(&t) && !special {
                    if let Some(l) = self.loc.clone() {
                        self.err(&format!("{l}: target '{t}' given more than once in the same rule"));
                        if grouped {
                            self.err(&messages::overriding_group(&l, &t));
                        }
                    }
                } else if !seen.contains(&t) || special {
                    seen.push(t);
                }
            }
            targets = seen;
        }
        self.rules.next_rule_id += 1;
        let id = self.rules.next_rule_id;
        let mut real = Vec::new();
        // A static rule whose first target is named with a `%` offers no default goal.
        let percent_first = static_pat.is_some() && targets.first().is_some_and(|t| t.contains('%'));
        for t in &targets {
            if let Some(pat) = &static_pat {
                let Some(stem) = crate::expand::pat_stem(pat, t).map(String::from) else {
                    if let Some(l) = &self.loc {
                        self.err(&messages::static_mismatch(l, t));
                    }
                    // The target still exists, takes the recipe but none of the prerequisites, and becomes the
                    // default goal when it is the first one met.
                    let sx = self.rules.second_expansion;
                    let tg = self.rules.entry(t);
                    tg.single = true;
                    tg.add_deps(DepLine { id, normal: Vec::new(), order: Vec::new(), deferred: sx, stem: Some(t.clone()) });
                    tg.stem = Some(t.clone());
                    real.push(t.clone());
                    let default_unset = self.vars.get(".DEFAULT_GOAL").is_none_or(|v| v.value.is_empty());
                    if default_unset && !percent_first && (!t.starts_with('.') || t.contains('/')) {
                        self.vars.set(".DEFAULT_GOAL", t.clone(), Flavor::Simple, Origin::File);
                        self.rule_default_goal = t.clone();
                    }
                    continue;
                };
                let sub = |w: &String| match crate::expand::split_pattern(w) {
                    (pre, Some(rest)) => format!("{pre}{stem}{rest}"),
                    (_, None) => w.clone(),
                };
                let (n2, o2): (Vec<String>, Vec<String>) = (normal.iter().map(sub).filter(|w| !w.is_empty()).collect(), order.iter().map(sub).filter(|w| !w.is_empty()).collect());
                if self.rules.get(t).is_some_and(|tg| !tg.dc.is_empty()) {
                    return self.fail(|l, lab| messages::mixed_colons(l, lab, t));
                }
                let sx = self.rules.second_expansion;
                let tg = self.rules.entry(t);
                tg.single = true;
                tg.add_deps(DepLine { id, normal: n2, order: o2, deferred: sx, stem: Some(stem.clone()) });
                tg.stem = Some(stem);
                real.push(t.clone());
                let default_unset = self.vars.get(".DEFAULT_GOAL").is_none_or(|v| v.value.is_empty());
                if default_unset && !percent_first && (!t.starts_with('.') || t.contains('/')) {
                    self.vars.set(".DEFAULT_GOAL", t.clone(), Flavor::Simple, Origin::File);
                        self.rule_default_goal = t.clone();
                }
                continue;
            }
            if t == ".WAIT" && (!normal.is_empty() || !order.is_empty()) {
                if let Some(l) = &self.loc {
                    let m = format!("{l}: .WAIT should not have prerequisites");
                    self.err(&m);
                }
            }
            // Files named by a special target count as mentioned (they take part in implicit-rule searches).
            if matches!(
                t.as_str(),
                ".SUFFIXES" | ".PRECIOUS" | ".DELETE_ON_ERROR" | ".INTERMEDIATE" | ".SECONDARY" | ".SILENT" | ".IGNORE"
                    | ".NOTINTERMEDIATE" | ".NOTPARALLEL" | ".EXPORT_ALL_VARIABLES" | ".LOW_RESOLUTION_TIME"
            ) {
                self.rules.special_mentions.extend(normal.iter().cloned());
            }
            match t.as_str() {
                ".SUFFIXES" => {
                    if normal.is_empty() {
                        self.rules.suffixes.clear();
                    } else {
                        self.rules.suffixes.extend(normal.iter().cloned());
                    }
                }
                ".PRECIOUS" => {
                    if normal.is_empty() {
                        self.rules.precious_all = true;
                    }
                    self.rules.precious.extend(normal.iter().cloned());
                }
                ".DELETE_ON_ERROR" => self.rules.delete_on_error = true,
                ".SECONDEXPANSION" => self.rules.second_expansion = true,
                ".INTERMEDIATE" => {
                    self.rules.intermediate.extend(normal.iter().cloned());
                    self.rules.intermediate_order.extend(normal.iter().cloned());
                }
                ".SECONDARY" => {
                    if normal.is_empty() {
                        self.rules.secondary_all = true;
                    }
                    self.rules.secondary.extend(normal.iter().cloned());
                    self.rules.secondary_order.extend(normal.iter().cloned());
                }
                ".PHONY" => self.rules.phony.extend(normal.iter().cloned()),
                ".SILENT" => {
                    if normal.is_empty() {
                        self.rules.silent_all = true;
                    }
                    self.rules.silent.extend(normal.iter().cloned());
                }
                ".IGNORE" => {
                    if normal.is_empty() {
                        self.rules.ignore_all = true;
                    }
                    self.rules.ignore.extend(normal.iter().cloned());
                }
                // Accepted without effect: nothing here depends on them yet.
                ".ONESHELL" => self.rules.oneshell = true,
                ".POSIX" => {
                    POSIX.store(true, std::sync::atomic::Ordering::Relaxed);
                    // POSIX-conforming defaults, unless the makefile or the command line already chose.
                    for (name, value) in [(".SHELLFLAGS", "-ec"), ("CC", "c99"), ("FC", "fort77"), ("CFLAGS", "-O1"), ("FFLAGS", "-O1")] {
                        if self.vars.get(name).is_none_or(|v| v.origin == Origin::Default) {
                            self.set_builtin(name, value, Origin::Default);
                        }
                    }
                }
                ".NOTINTERMEDIATE" => {
                    if normal.is_empty() {
                        self.rules.notintermediate_all = true;
                    }
                    self.rules.notintermediate.extend(normal.iter().cloned());
                }
                ".NOTPARALLEL" => {
                    if normal.is_empty() {
                        self.rules.notparallel_all = true;
                    }
                    self.rules.notparallel.extend(normal.iter().cloned());
                }
                ".EXPORT_ALL_VARIABLES"
                | ".LOW_RESOLUTION_TIME" => {
                    if t == ".EXPORT_ALL_VARIABLES" {
                        self.export_all_target = true;
                    }
                }
                _ => {
                    if self.rules.get(t).is_some_and(|tg| if double { tg.single } else { !tg.dc.is_empty() }) {
                        return self.fail(|l, lab| messages::mixed_colons(l, lab, t));
                    }
                    let sx = self.rules.second_expansion;
                    let tg = self.rules.entry(t);
                    tg.single |= !double;
                    tg.wait |= had_wait;
                    if double {
                        let group = grouped.then(|| (id, targets.clone()));
                        tg.dc.push(DcRule { deferred: sx, prereqs: normal.clone(), order_only: order.clone(), recipe: Vec::new(), group });
                    } else {
                        tg.add_deps(DepLine { id, normal: normal.clone(), order: order.clone(), deferred: sx, stem: None });
                    }
                    real.push(t.clone());
                    let default_unset = self.vars.get(".DEFAULT_GOAL").is_none_or(|v| v.value.is_empty());
                    if default_unset && (!t.starts_with('.') || t.contains('/')) {
                        self.vars.set(".DEFAULT_GOAL", t.clone(), Flavor::Simple, Origin::File);
                        self.rule_default_goal = t.clone();
                    }
                }
            }
        }
        let group = if grouped && !double && !real.is_empty() {
            self.rules.groups.push(real.clone());
            let loc = self.loc.clone().unwrap_or(Loc { file: String::new(), line: 0 });
            self.rules.group_pending.push((loc, id));
            Some(self.rules.groups.len() - 1)
        } else {
            None
        };
        if grouped && double && !real.is_empty() {
            let loc = self.loc.clone().unwrap_or(Loc { file: String::new(), line: 0 });
            self.rules.group_pending.push((loc, id));
        }
        ctx.rule = Some(RuleCtx { targets: real, id, pat: None, more_pats: Vec::new(), replaced_recipe: None, double, group, loc: self.loc.clone(), deps: (normal.len(), order.len()) });
        if let Some(text) = inline {
            let loc = self.loc.clone().unwrap_or(Loc { file: String::new(), line: 0 });
            let text = if text.is_empty() { None } else { Some(text) };
            self.add_recipe_line(ctx, loc, text);
        }
        Ok(())
    }
}

/// Parse the arguments of `ifeq`/`ifneq`: `(a,b)` or `"a" "b"` (quotes may be mixed).
/// Returns both sides and whether text follows them.
pub fn split_eq_args(s: &str) -> Option<(String, String, bool)> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix('(') {
        let end = find_close(inner, 0, b'(', b')')?;
        let extra = !inner[end + 1..].trim().is_empty();
        let inner = &inner[..end];
        let comma = {
            let b = inner.as_bytes();
            let mut depth = 0;
            let mut found = None;
            for (k, &c) in b.iter().enumerate() {
                match c {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    b',' if depth == 0 => {
                        found = Some(k);
                        break;
                    }
                    _ => {}
                }
            }
            found?
        };
        return Some((inner[..comma].trim_end().to_string(), inner[comma + 1..].trim_start().to_string(), extra));
    }
    let mut rest = s;
    let mut parts = Vec::new();
    for _ in 0..2 {
        rest = rest.trim_start();
        let q = rest.chars().next()?;
        if q != '"' && q != '\'' {
            return None;
        }
        let end = rest[1..].find(q)?;
        parts.push(rest[1..1 + end].to_string());
        rest = &rest[end + 2..];
    }
    let extra = !rest.trim().is_empty();
    let b = parts.pop()?;
    let a = parts.pop()?;
    Some((a, b, extra))
}

/// Split a prerequisite list at its first `|` outside a `$(...)` / `${...}` reference.
fn split_bar(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    let mut prev = '\0';
    for (i, c) in s.char_indices() {
        if (c == '(' || c == '{') && (depth > 0 || prev == '$') {
            depth += 1;
        } else if (c == ')' || c == '}') && depth > 0 {
            depth -= 1;
        } else if c == '|' && depth == 0 {
            return Some((&s[..i], &s[i + 1..]));
        }
        prev = c;
    }
    None
}

/// Split a prerequisite list on blanks, keeping `$(...)` / `${...}` references (still unexpanded after the
/// first expansion of a `.SECONDEXPANSION` rule) in one piece.
pub fn split_deferred(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    let mut prev = '\0';
    for c in s.chars() {
        if depth == 0 && c.is_whitespace() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            if (c == '(' || c == '{') && (depth > 0 || prev == '$') {
                depth += 1;
            } else if (c == ')' || c == '}') && depth > 0 {
                depth -= 1;
            }
            cur.push(c);
        }
        prev = c;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_slash_names() {
        assert_eq!(norm_name("./a"), "a");
        assert_eq!(norm_name(".//./b/c"), "b/c");
        assert_eq!(norm_name("./"), "./");
        assert_eq!(norm_name("./.."), "..");
        assert_eq!(norm_name("d/./a"), "d/./a");
    }

    #[test]
    fn assignment_split() {
        assert_eq!(split_assignment("a = b"), Some(("a ", AssignOp::Recursive, " b")));
        assert_eq!(split_assignment("a:=b"), Some(("a", AssignOp::Simple, "b")));
        assert_eq!(split_assignment("a:::=b"), Some(("a", AssignOp::Escaped, "b")));
        assert_eq!(split_assignment("a?=b"), Some(("a", AssignOp::Conditional, "b")));
        assert_eq!(split_assignment("a+=b"), Some(("a", AssignOp::Append, "b")));
        assert_eq!(split_assignment("a!=b"), Some(("a", AssignOp::Shell, "b")));
        assert_eq!(split_assignment("$(x)_$(y) := c"), Some(("$(x)_$(y) ", AssignOp::Simple, " c")));
        assert_eq!(split_assignment("a: b = c"), None);
        assert_eq!(split_assignment("all: x"), None);
        assert_eq!(split_assignment("echo hi"), None);
    }

    #[test]
    fn continuations_and_comments() {
        assert_eq!(join_continuations("a \\\n   b"), "a b");
        assert_eq!(join_continuations("a\\\\\nb"), "a\\\\\nb");
        assert_eq!(strip_comment("a # c"), "a ");
        assert_eq!(strip_comment("a \\# b"), "a # b");
    }

    #[test]
    fn eq_args() {
        assert_eq!(split_eq_args("(a,b)"), Some(("a".into(), "b".into(), false)));
        assert_eq!(split_eq_args("(a, b)"), Some(("a".into(), "b".into(), false)));
        assert_eq!(split_eq_args("\"a\" 'b'"), Some(("a".into(), "b".into(), false)));
        assert_eq!(split_eq_args("(a)"), None);
    }
}
