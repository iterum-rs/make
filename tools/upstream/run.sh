#!/bin/sh
# Run GNU make's own test suite (release tarball) as a black box against PROGRAM.
# Clean-room: the tarball is never read; only per-test result lines of the console output are parsed.
# Usage: tools/upstream/run.sh [PROGRAM]   (default: iterum-make debug build in this repo)
# Env: OUT (default: ./upstream-results.json); TARBALL (local copy of the pinned tarball, skips the
# download); WORKDIR (default: fresh mktemp dir); KEEP=1 keeps WORKDIR.
set -eu

# A runaway make (endless loop, memory blow-up) must not take the machine down: re-run this script
# inside a memory-capped cgroup with an overall timeout when systemd-run is available (skipped in CI).
if [ -z "${ITERUM_CAPPED:-}" ] && [ -z "${CI:-}" ] && command -v systemd-run >/dev/null 2>&1; then
  ITERUM_CAPPED=1 exec systemd-run --user --scope -q -p "MemoryMax=${MEM_MAX:-4G}" -p MemorySwapMax=0 \
    -- timeout "${RUN_TIMEOUT:-1800}" "$0" "$@"
fi

VERSION=4.4.1
URL="https://ftp.gnu.org/gnu/make/make-$VERSION.tar.gz"
SHA256=dd16fb1d67bfab79a72f5e8390735c49e3e8e70b4945a15ab1f81ddb78658fb3

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
program=${1:-$repo/target/debug/iterum-make}
[ -x "$program" ] || { echo "run.sh: $program is not executable" >&2; exit 2; }
program=$(cd "$(dirname "$program")" && pwd)/$(basename "$program")
out=${OUT:-$PWD/upstream-results.json}
case $out in /*) ;; *) out=$PWD/$out ;; esac
tarball=${TARBALL:-}
case $tarball in ''|/*) ;; *) tarball=$PWD/$tarball ;; esac

work=${WORKDIR:-$(mktemp -d)}
mkdir -p "$work"
[ "${KEEP:-0}" = 1 ] || trap 'rm -rf "$work"' EXIT
cd "$work"

if [ -n "$tarball" ]; then cp "$tarball" make.tar.gz; else curl -sSfL -o make.tar.gz "$URL"; fi
echo "$SHA256  make.tar.gz" | sha256sum -c --quiet - || { echo "run.sh: checksum mismatch" >&2; exit 2; }
mkdir src build
tar -xzf make.tar.gz -C src --strip-components=1

cd build
../src/configure >configure.log 2>&1 || { echo "run.sh: configure failed" >&2; exit 2; }
make -j"$(nproc)" >build.log 2>&1 || { echo "run.sh: build failed" >&2; exit 2; }
# The suite drives ./make of the build tree: swap in the program under test.
rm -f make
cp "$program" make

# Test failures make `make check` exit non-zero: that is a metric, not an error.
make check >check.log 2>&1 || true

python3 -I "$here/parse_results.py" check.log "$out"
