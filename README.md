# iterum-make

GNU make, rewritten in Rust from scratch as a drop-in replacement: same command line, same makefile language
including GNU extensions, same output. Part of [Iterum](https://github.com/iterum-rs).

**Status: not usable yet.** The plan is written; work on the first milestone (parsing, expansion, explicit
rules, `make -n`) is starting.

## How we verify it

- **Differential testing**: every case runs through GNU make and iterum-make; exit status, output and
  resulting files are compared byte for byte. Expected results are never hand-written: GNU make is the oracle.
- **GNU make's own test suite**, run in CI as a black box from the official release; the pass rate is
  published.
- **Fuzzing** of the expander, the dependency graph and the parser.
- **Real projects** built with both makes.

Details: [`docs/verification.md`](docs/verification.md). Design: [`docs/architecture.md`](docs/architecture.md).

## Running the harness

```sh
cargo build -p iterum-make                     # program under test: target/debug/iterum-make
cargo run -q -p difftest -- [-v] [--filter SUBSTR] [--make-under-test PATH] [--oracle PATH]
cargo run -q -p difftest -- --update-known-failures
cargo test -p difftest
```

Each case in `tests/cases/<section-slug>/` (makefiles, inputs, `case.toml`) is run by `/usr/bin/make` and by the
program under test in scratch copies, then exit status, stdout, stderr (and optionally the file tree) are
compared. `tests/known-failures.txt` lists the cases expected to fail; `difftest` exits 1 on any regression
or unexpected pass. `-v` prints a diff for each regression.

## Upstream suite and CI

`.github/workflows/ci.yml` builds GNU make 4.4.1 (pinned checksum) as the oracle, runs build, tests, clippy and the
harness (`--oracle PATH`), then the upstream suite. `tools/upstream/run.sh [PROGRAM]` runs GNU make's own test suite
as a black box against PROGRAM and writes `upstream-results.json` (per-test `ok`/`FAILED`); `tools/upstream/summarize`
renders it as a markdown table. The tarball is never read, only the per-test result lines of the run.

## Clean-room

GNU make is GPL-licensed; this project is MIT. We work only from the GNU make manual, man pages and the
observed behaviour of the binary. No line of GNU make's source code (implementation or tests) is ever read by
a contributor or placed in an AI tool's context. Contributions that do not respect this cannot be accepted.

## AI

AI tools are used heavily, and openly. Each change says what was generated and how it was checked; a human
reviews and signs every commit.

## License

MIT, see [LICENSE](LICENSE).
