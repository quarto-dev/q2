#!/usr/bin/env python3
"""Summarize test times from a nextest JUnit report as Markdown.

usage: test-timing-summary.py <junit.xml> [--top N]

Prints the slowest tests and the time per test binary, for the GitHub job
summary (`>> "$GITHUB_STEP_SUMMARY"`). The report is written by nextest to
`target/nextest/default/junit.xml` (`[profile.default.junit]` in
`.config/nextest.toml`). Standard library only.

A test's time is its own wall time. Tests run in parallel, so the sum over a
binary is CPU-like time, not how long the run waited for that binary.
"""

import argparse
import sys
import xml.etree.ElementTree as ET
from collections import defaultdict


def load(path):
    """Return [(seconds, binary, test)] for every test case in the report."""
    cases = []
    for suite in ET.parse(path).getroot().iter("testsuite"):
        binary = suite.get("name", "?")
        for case in suite.iter("testcase"):
            cases.append((float(case.get("time", 0)), binary, case.get("name", "?")))
    return cases


def render(cases, top):
    total = sum(seconds for seconds, _, _ in cases)
    lines = [
        "### Test times",
        "",
        f"{len(cases)} tests, {total:,.0f} s summed over tests "
        "(tests run in parallel; this is not wall time).",
        "",
        f"#### Slowest {min(top, len(cases))} tests",
        "",
        "| Seconds | Binary | Test |",
        "| ---: | --- | --- |",
    ]
    for seconds, binary, test in sorted(cases, reverse=True)[:top]:
        lines.append(f"| {seconds:,.1f} | `{binary}` | `{test}` |")

    per_binary = defaultdict(lambda: [0.0, 0])
    for seconds, binary, _ in cases:
        per_binary[binary][0] += seconds
        per_binary[binary][1] += 1
    lines += [
        "",
        "#### Time per test binary",
        "",
        "| Seconds | Share | Tests | Binary |",
        "| ---: | ---: | ---: | --- |",
    ]
    ranked = sorted(per_binary.items(), key=lambda item: item[1][0], reverse=True)
    for binary, (seconds, count) in ranked[:15]:
        share = 100 * seconds / total if total else 0
        lines.append(f"| {seconds:,.0f} | {share:.0f}% | {count} | `{binary}` |")
    return "\n".join(lines) + "\n"


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("junit", help="path of the JUnit report")
    parser.add_argument("--top", type=int, default=25, help="how many tests to list")
    args = parser.parse_args(argv[1:])
    try:
        cases = load(args.junit)
    except (OSError, ET.ParseError) as error:
        # A missing report (the build failed before any test ran) is not this
        # step's failure to report.
        print(f"No test timing summary: {error}")
        return 0
    print(render(cases, args.top), end="")
    # The table goes to the job summary, so say in the log that it was written.
    print(f"summarized {len(cases)} tests from {args.junit}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
