# iterum-make — rules for every agent (AGENTS.md links here)

**Clean-room is absolute (GPL, licenses incompatible with our MIT).** Never read a single line of GNU make's
source: implementation or tests. No source tarball, savannah/git mirror, `.c`/`.h`, test script, patch, code
snippet from a web page, search result or forum answer, nor code pasted by someone else. This binds every agent
and sub-agent: copy this rule into each sub-agent prompt. Allowed: the manual (`info make`), man pages, and
running the installed `make` binary as a black box. The upstream test suite is only ever *executed* by CI;
its files are never opened. If upstream code shows up in your context by accident, stop, say so to the user,
and do not use it.

- Behaviour comes from the manual and from GNU make itself: when in doubt, write a differential case
  (`docs/verification.md` §1) and run both makes. Never guess an output or an error message.
- Design: `docs/architecture.md`. Verification: `docs/verification.md`.
- Everything in English. Each commit body says what was AI-generated and how it was checked.
- One commit per GNU behaviour (one option, message or rule semantics), with its harness cases in the same
  commit; never bundle several behaviours in one commit.
- Run the harness and probes of our own binary through `tools/capped` (memory cap + timeout); never run two
  heavy jobs (harness, upstream suite, real-project builds) at once. A runaway make once crashed a dev machine.
- Run the harness and probes of our own binary through `tools/capped` (memory cap + timeout); never run two
  heavy jobs (harness, upstream suite, real-project builds) at once. A runaway make once crashed a dev machine.
