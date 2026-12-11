#!/usr/bin/env python3
"""Turn the console output of the upstream suite into upstream-results.json.

Only per-test result lines (`<category>/<name> ..... <status>`) and the final count line are read; nothing
else of the run is looked at. Usage: parse_results.py CONSOLE_LOG OUT_JSON
"""
import json
import re
import sys

LINE = re.compile(r"^([a-z_]+/[A-Za-z0-9_.+-]+) \.+ (\S.*)$")
COUNTS = re.compile(r"^(\d+) Tests? in (\d+) Categor")


def main(log, out):
    per_test = {}
    summary = None
    with open(log, errors="replace") as f:
        for raw in f:
            line = raw.rstrip("\n")
            m = LINE.match(line)
            if m:
                name, rest = m.group(1), m.group(2).strip()
                if rest.startswith("N/A"):
                    continue  # not applicable on this platform
                per_test[name] = "ok" if rest.startswith("ok") else "FAILED"
                continue
            c = COUNTS.match(line)
            if c:
                summary = {"subtests_total": int(c.group(1)), "categories": int(c.group(2))}
    passed = sum(1 for v in per_test.values() if v == "ok")
    result = {
        "total": len(per_test),
        "passed": passed,
        "failed": len(per_test) - passed,
        "aborted": not per_test,
        "per_test": dict(sorted(per_test.items())),
    }
    if summary:
        result.update(summary)
    with open(out, "w") as f:
        json.dump(result, f, indent=1)
        f.write("\n")
    msg = f"upstream suite: {passed}/{len(per_test)} test files ok, {result['failed']} failed"
    if summary:
        msg += f" ({summary['subtests_total']} tests in {summary['categories']} categories reported by the driver)"
    if result["aborted"]:
        msg += " -- the driver reported no per-test line (aborted early)"
    print(msg)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
