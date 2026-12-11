# iterum-make — architecture plan

Status: adopted (2026-12-11). Source of truth for behaviour: the GNU Make 4.4.1 manual
(`info make`) and black-box observation of `/usr/bin/make`. The GNU make source is never read (clean-room,
see the org rules); this plan was written from the manual only.

## Goal

A drop-in replacement for GNU make, written in Rust, MIT-licensed. "Drop-in" means: same command line, same
makefile language including GNU extensions, same exit codes, and the same stdout/stderr byte for byte wherever
a build script could depend on it (echoed recipes, `make: *** [...] Error N`, `Nothing to be done for`,
`-p` database dump later). POSIX make already exists in Rust (posixutils-rs); our value is the GNU dialect
that real projects (Linux kernel, glibc-style autotools output, Buildroot) actually use.

## Workspace layout

One Cargo workspace in the `iterum-rs/make` repo:

| Crate | Role |
|---|---|
| `iterum-make` (bin + lib) | CLI, option parsing, `MAKEFLAGS`, top-level driver |
| `iterum-make-parse` | logical lines, directives, conditionals, rule/assignment recognition |
| `iterum-make-eval` | variable store, flavors, expansion engine, built-in functions |
| `iterum-make-graph` | file database, rule database, implicit rule search, vpath, timestamps |
| `iterum-make-exec` | recipe execution, shell invocation, jobs, jobserver, output sync, signals |
| `tests/` | differential harness (see `verification.md`) |

Start as a single crate with these as modules; split only when compile times or API boundaries call for it.
Keeping them modules first avoids freezing internal APIs too early.

## Pipeline

The manual (§3.7) describes two phases; the architecture follows them strictly.

### Phase 1 — read

1. **Line reader.** Produces logical lines: backslash-newline joining (different rules inside recipes, where
   the backslash-newline is kept and passed to the shell, §5.1.1), comment stripping (not inside recipes),
   recipe-prefix detection (`.RECIPEPREFIX`, default tab). Tracks file name and line number for every line:
   GNU's error messages include `Makefile:12:` and we must match them.
2. **Directive dispatch.** `include`/`-include`/`sinclude`, `define`…`endef`, `undefine`, `override`,
   `export`/`unexport`, `private`, `vpath`, conditionals (`ifeq`/`ifneq`/`ifdef`/`ifndef`/`else`/`endif`,
   evaluated immediately, so the conditional stack lives in the reader).
3. **Immediate expansion** of the parts the manual marks IMMEDIATE (left side of assignments, target and
   prerequisite lists, right side of `:=`/`::=`/`:::=`/`!=`). Deferred parts are stored unexpanded.
4. **Classification** after expansion: assignment (`=`, `:=`, `::=`, `:::=`, `?=`, `+=`, `!=`), rule (`:`,
   `::`, `&:` grouped targets, static pattern `targets: pattern: prereqs`, `|` order-only), target- or
   pattern-specific variable. Lines are not re-split after expansion (§3.8): a multi-line value only becomes
   rules through `$(eval)`, which re-enters this same reader on a string.
5. **Internalize** into the variable store and the rule database.

After reading: convert suffix rules to pattern rules, apply `.SUFFIXES`, then **remake makefiles** (§3.5):
treat every makefile read as a goal, update it, and if any changed, re-exec from scratch (keeping
`MAKE_RESTARTS`). This loop is why phase 1 must be cheap and side-effect free apart from `$(shell)`.

### Variables and expansion

- Value = (text, flavor {recursive, simple}, origin {default, environment, environment override, file,
  command line, override, automatic}, export state, private flag). `$(origin)` and `$(flavor)` expose these,
  and precedence rules (§6.4, §6.7, §6.10) depend on origin.
- Scopes, innermost first: automatic → target-specific (inherited along the prerequisite chain unless
  `private`) → pattern-specific (most specific stem wins, §6.12) → global.
- Expansion engine: a single recursive-descent expander over `$x`, `$(...)`, `${...}`, substitution refs
  `$(v:a=b)`, computed names `$($(x))`, function calls. Recursion detection for `A = $(A)` must produce GNU's
  exact message. `$(eval)` and `$(call)` re-enter the expander; `$(shell)` re-enters the exec layer.
- Built-in functions (§8): text (`subst patsubst strip findstring filter filter-out sort word wordlist words
  firstword lastword`), file names (`dir notdir suffix basename addsuffix addprefix join wildcard realpath
  abspath`), conditionals (`if or and intcmp`), `let foreach file call value eval origin flavor`,
  `error warning info`, `shell`. `guile` is out of scope.

### Phase 2 — update

1. **Goals**: command-line goals, else `.DEFAULT_GOAL`, else the first target not starting with `.` (with
   GNU's exceptions for pattern rules and targets containing `/`).
2. **Graph walk** from each goal: depth-first, with explicit-rule lookup, then the implicit rule search of §10.8
   (steps 1–8, including chains with intermediate files and the "ought to exist" definition), `.DEFAULT`
   last. Secondary expansion (`.SECONDEXPANSION`, §3.9) happens here, just before a target's prerequisites
   are used.
3. **Out-of-date test**: nanosecond mtimes, vpath/`VPATH`/`-lNAME` search (§4.5), phony, order-only,
   `-o`/`-W`/`-t`/`-q`/`-n`, `.INTERMEDIATE`/`.SECONDARY`/`.NOTINTERMEDIATE`/`.PRECIOUS`, cleanup of
   intermediates at the end.
4. **Execution**: each recipe line expanded just before it runs, prefixes `@`, `-`, `+`, one shell per line
   unless `.ONESHELL`, `SHELL`/`.SHELLFLAGS`, environment built from exported variables. `.DELETE_ON_ERROR`,
   signal handling (delete partially built targets, §5.6).
5. **Parallelism** (`-j`, `-l`): a scheduler over the graph walk, jobserver protocol (named FIFO, the 4.4
   default, plus the inherited pipe form) as client and server, since recursive `$(MAKE)` must share slots
   with a real GNU make and vice versa (§13.1). `--output-sync`, `.NOTPARALLEL`, `.WAIT`.

Design choice: phase 2 is a pure function of the read database plus the filesystem, so it can be tested
without a shell (dry-run `-n` output compared with GNU's) long before execution is complete.

## Scope

### v0.1 (first public milestone)

Everything a typical hand-written GNU makefile uses:
- full line reader, all assignment operators, `define`, conditionals, `include`/`-include`;
- every function above except `guile` and `file` (`file` comes early in v0.2);
- explicit rules, multiple targets, double-colon, static pattern rules, pattern rules with chaining,
  the built-in rule catalogue for C/C++/assembler (§10.2), suffix rules;
- automatic variables including `D`/`F` forms; target- and pattern-specific variables;
- `.PHONY .DEFAULT .SUFFIXES .PRECIOUS .INTERMEDIATE .SECONDARY .DELETE_ON_ERROR .ONESHELL
  .DEFAULT_GOAL .RECIPEPREFIX`;
- options: `-f -C -n -s -k -i -B -e -j -q -t -r -R -w --no-print-directory -v -h`, command-line variables,
  `MAKEFLAGS`/`MAKELEVEL`/`MAKECMDGOALS`/`MAKEFILE_LIST`/`CURDIR`;
- recursive make via `$(MAKE)`, `-j` with the jobserver;
- remaking makefiles (needed by every autotools/`-MMD` makefile).

**Milestone 1 (internal, before v0.1):** parse + expand + explicit rules + `-n`. Done when `-n` output and
exit status match GNU make on: a corpus of small makefiles written for the purpose, plus two or three real
small projects with hand-written makefiles (candidates: Lua, `redis/src`, a small C library), first with `-n`,
then built for real in a scratch copy and compared file by file with GNU make's build.

### Later

`-p` database dump, `--output-sync`, `-l`, `.WAIT`, `.NOTPARALLEL` with prerequisites, `.SECONDEXPANSION`,
`.EXTRA_PREREQS`, `.NOTINTERMEDIATE`, archive members `lib(member)`, `--trace`, `-d`/`--debug` (format
matched only where tools parse it), `--shuffle`.

### Out of scope (stated publicly)

- `guile` integration and `load` of dynamic objects: they embed GNU's C ABI, which a Rust rewrite cannot
  honour without reproducing its plugin interface; revisit only if someone needs it.
- Windows/VMS/Amiga specifics. Linux first, then macOS and the BSDs.
- Translated (NLS) messages: we emit the `C` locale messages, which is what scripts match on.

## Risks

- **Error-message fidelity.** Scripts and test suites grep make's messages. Every message is a constant in
  one module, checked by the differential harness, never improvised.
- **Expansion corner cases** (whitespace handling in `$(call)`, trailing spaces in assignments, `$$` inside
  `$(eval)`). Mitigation: fuzzing the expander against GNU make with generated makefiles.
- **Jobserver interop** with a real GNU make above or below us: an explicit test matrix (us→GNU, GNU→us).
- **Performance** on huge makefiles (kernel): measured from milestone 1 onwards, not optimised before v0.1.
