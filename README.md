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

## Clean-room

GNU make is GPL-licensed; this project is MIT. We work only from the GNU make manual, man pages and the
observed behaviour of the binary. No line of GNU make's source code (implementation or tests) is ever read by
a contributor or placed in an AI tool's context. Contributions that do not respect this cannot be accepted.

## AI

AI tools are used heavily, and openly. Each change says what was generated and how it was checked; a human
reviews and signs every commit.

## License

MIT, see [LICENSE](LICENSE).
