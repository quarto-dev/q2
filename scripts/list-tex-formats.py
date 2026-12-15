#!/usr/bin/env python3
"""List the TeX format files (`*.fmt`) and LuaLaTeX's font database (under `luatex-cache`)
under a directory, one per line:
`<UTC modification time> <bytes> <path>`, sorted by path.

CI runs it before and after the Rust tests (`.github/workflows/test-suite.yml`). A
"Could not undump" failure means an engine read a truncated format file; a format whose
modification time differs between the two listings, or falls inside the run, was rewritten
while the tests ran.

Usage: list-tex-formats.py DIR
"""

import datetime
import os
import sys


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    rows = []
    for directory, _, files in os.walk(sys.argv[1]):
        for name in files:
            path_has_cache = os.sep + "luatex-cache" + os.sep in os.path.join(directory, "")
            if name.endswith(".fmt") or (
                path_has_cache and name.endswith((".luc", ".lua", ".gz"))
            ):
                path = os.path.join(directory, name)
                st = os.stat(path)
                when = datetime.datetime.fromtimestamp(
                    st.st_mtime, datetime.timezone.utc
                ).isoformat(timespec="milliseconds")
                rows.append((path, f"{when} {st.st_size} {path}"))
    for _, line in sorted(rows):
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
