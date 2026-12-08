#!/usr/bin/env python3
"""Plan 3.2: split documents that bundle live assertions with failing ones.

Input: the log of a tex-tier run made with every `expect-fail` line removed
(`SMOKE_FILTER=tex/ cargo nextest run ... --no-capture`), which lists each
failing assertion of each document. For every document whose failing
assertions share a spec with live ones, this script

  * rewrites the original: drops the failing items and the `expect-fail` line;
  * writes `<stem>-xfail.qmd` (or `<dir>-xfail/index.qmd`): the same input,
    one spec, only the failing items, still tagged.

Usage: split_xfail.py <untagged.log> <smoke-all-dir> <data-dir>

It writes data/untagged-run.json (the evidence) and prints the manifest
changes it needs. Run it once; it is not idempotent.
"""
import json
import re
import shutil
import sys
from pathlib import Path

REGEX_PREDS = ("ensureFileRegexMatches", "ensureLatexFileRegexMatches", "ensurePdfRegexMatches")


# ---------------------------------------------------------------- the log
def parse_log(path):
    docs = {}
    cur = None
    spec = None
    for line in Path(path).read_text().split("\n"):
        if docs and re.match(r"  \S+\.qmd:\s*$", line):
            break  # the failure summary after the first run's document list
        m = re.match(r"  (✓|✗|⊘|~) (\S+)", line)
        if m:
            cur = None
            if m.group(1) == "✗":
                cur = docs.setdefault(m.group(2), {})
            continue
        if cur is None:
            continue
        m = re.match(r"    (\S+) \[(\w+)\]: (.*)", line)
        if m:
            spec = (m.group(1), m.group(2))
            cur.setdefault(spec[0], {}).setdefault(spec[1], {"must": [], "mustnot": [], "msg": m.group(3)})
            continue
        m = re.match(r"\s*- Required pattern not found: (.*)", line)
        if m and spec:
            cur[spec[0]][spec[1]]["must"].append(m.group(1))
            continue
        m = re.match(r"\s*- Illegal pattern found: (.*)", line)
        if m and spec:
            cur[spec[0]][spec[1]]["mustnot"].append(m.group(1))
    return docs


# ------------------------------------------------------- scalar handling
def split_flow(s):
    """Split the inside of a flow list at top-level commas, keeping raw tokens."""
    out, buf, q, i = [], "", None, 0
    while i < len(s):
        c = s[i]
        if q == "'":
            buf += c
            if c == "'":
                if s[i + 1 : i + 2] == "'":
                    buf += "'"
                    i += 1
                else:
                    q = None
        elif q == '"':
            buf += c
            if c == "\\":
                buf += s[i + 1]
                i += 1
            elif c == '"':
                q = None
        elif c in "'\"":
            q = c
            buf += c
        elif c == ",":
            out.append(buf.strip())
            buf = ""
        else:
            buf += c
        i += 1
    if buf.strip():
        out.append(buf.strip())
    return out


def decode(tok):
    if tok.startswith("'"):
        return tok[1:-1].replace("''", "'")
    if tok.startswith('"'):
        body = tok[1:-1]
        res, i = "", 0
        while i < len(body):
            if body[i] == "\\" and i + 1 < len(body):
                n = body[i + 1]
                res += {"\\": "\\", '"': '"', "n": "\n", "t": "\t"}.get(n, "\\" + n)
                i += 2
            else:
                res += body[i]
                i += 1
        return res
    return tok


# ----------------------------------------------------------- the document
def indent(l):
    return len(l) - len(l.lstrip(" "))


def is_blank_or_comment(l):
    return not l.strip() or l.strip().startswith("#")


def find_tests(lines):
    q = next(i for i, l in enumerate(lines) if l.startswith("_quarto:"))
    t = next(i for i in range(q, len(lines)) if lines[i] == "  tests:")
    end = len(lines)
    for i in range(t + 1, len(lines)):
        if lines[i].startswith("---") or (lines[i] and not lines[i].startswith(" ") and not lines[i].startswith("#")):
            end = i
            break
    return t, end


def split_keys(lines, lo, hi, ind):
    """Chunks [(key, start, end)] of the mapping keys at indent `ind` in lines[lo:hi]."""
    keys = [
        i for i in range(lo, hi) if indent(lines[i]) == ind and re.match(r" *[\w+-]+:", lines[i])
    ]
    chunks = []
    for n, k in enumerate(keys):
        start = k
        while start > lo and is_blank_or_comment(lines[start - 1]) and (not lines[start - 1].strip() or indent(lines[start - 1]) == ind):
            start -= 1
        if n > 0:
            prev_end = chunks[-1][2]
            start = max(start, chunks[-1][1] + 1)
        chunks.append([re.match(r" *([\w+-]+):", lines[k]).group(1), start, None, k])
    for n, c in enumerate(chunks):
        c[2] = chunks[n + 1][1] if n + 1 < len(chunks) else hi
    return chunks


def parse_lists(body):
    """body: lines under a regex predicate. Returns [[tokens], [tokens]] (raw)."""
    items, cur = [], None
    for l in body:
        if is_blank_or_comment(l):
            continue
        st = l.strip()
        if indent(l) <= 8 and st.startswith("-"):
            rest = st[1:].strip()
            if rest.startswith("#"):
                rest = ""
            cur = []
            items.append(cur)
            if rest.startswith("["):
                cur.extend(split_flow(rest[1:rest.rindex("]")]))
            elif rest:
                raise ValueError("unexpected item: " + l)
        elif st.startswith("["):
            cur.extend(split_flow(st[1 : st.rindex("]")]))
        elif st.startswith("-"):
            cur.append(st[1:].strip().split(" #")[0].strip() if not st[2:].lstrip().startswith(("'", '"')) else st[1:].strip())
        else:
            raise ValueError("unexpected line: " + l)
    while len(items) < 2:
        items.append([])
    return items


def emit_lists(lists):
    out = []
    for toks in lists:
        if not toks:
            out.append("        - []")
        else:
            out.append("        -")
            out.extend("          - " + t for t in toks)
    return out


def trailing_comment(tok):
    return tok


def transform(text, failures, fmt):
    """Return (original_text, twin_text) for the spec `fmt`; None if pure/unsplittable."""
    lines = text.split("\n")
    t, end = find_tests(lines)
    fmt_chunks = split_keys(lines, t + 1, end, 4)
    spec = next((c for c in fmt_chunks if c[0] == fmt), None)
    if spec is None:
        return None
    pred_chunks = split_keys(lines, spec[3] + 1, spec[2], 6)
    fails = failures[fmt]
    live_orig, live_twin = [], []
    pure = True
    for name, s, e, k in pred_chunks:
        chunk = lines[s:e]
        if name == "expect-fail":
            continue
        if name in REGEX_PREDS:
            f = fails.get(name, {"must": [], "mustnot": []})
            lists = parse_lists(lines[k + 1 : e])
            bad = [set(f["must"]), set(f["mustnot"])]
            keep_o = [[t_ for t_ in lists[i] if decode(t_) not in bad[i]] for i in range(2)]
            keep_t = [[t_ for t_ in lists[i] if decode(t_) in bad[i]] for i in range(2)]
            for i in range(2):
                missing = bad[i] - {decode(t_) for t_ in lists[i]}
                if missing:
                    raise ValueError(f"{name}: log pattern not found in document: {missing}")
            head = lines[s:k + 1]
            head = [h for h in head]  # comments + key line
            if any(keep_o):
                live_orig.extend(head + emit_lists(keep_o))
                pure = False
            if any(keep_t):
                live_twin.extend(head + emit_lists(keep_t))
        elif name in fails:
            live_twin.extend(chunk)
        else:
            live_orig.extend(chunk)
            pure = False
    if pure and not any(n in REGEX_PREDS for n, *_ in pred_chunks):
        pass
    if pure:
        return None
    tag = next(lines[c[3]] for c in pred_chunks if c[0] == "expect-fail")
    key_line = lines[spec[3]]
    pre = lines[: t + 1]
    post = lines[end:]
    others = [c for c in fmt_chunks if c[0] != fmt]

    def other_chunks():
        res = []
        for n, s, e, k in others:
            res.extend(lines[s:e])
        return res

    # original: all format chunks in order, this one rewritten without the tag
    orig = list(pre)
    for c in fmt_chunks:
        if c[0] == fmt:
            orig.append(lines[c[3]])
            orig.extend(live_orig)
        else:
            orig.extend(lines[c[1] : c[2]])
    orig += post
    # twin: only this spec, with the tag; keep a leading `run:` chunk if any
    run = [c for c in fmt_chunks if c[0] == "run"]
    twin = list(pre)
    for c in run:
        twin.extend(lines[c[1] : c[2]])
    twin.append(key_line)
    twin.append(tag)
    twin.extend(live_twin)
    twin += post
    return "\n".join(orig), "\n".join(twin)


def main():
    log, root, data = sys.argv[1:4]
    root, data = Path(root), Path(data)
    docs = parse_log(log)
    (data / "untagged-run.json").write_text(json.dumps(docs, indent=1, ensure_ascii=False))
    skip = set(json.loads((data / "split-skip.json").read_text())) if (data / "split-skip.json").exists() else set()
    done = {}
    for rel, failures in sorted(docs.items()):
        if rel in skip:
            continue
        p = root / rel
        text = p.read_text()
        if "expect-fail:" not in text:
            continue
        lines = text.split("\n")
        t, end = find_tests(lines)
        tagged = [
            c[0]
            for c in split_keys(lines, t + 1, end, 4)
            if c[0] in failures and any("expect-fail:" in lines[i] for i in range(c[1], c[2]))
        ]
        if len(tagged) != 1:
            print("SKIP (specs tagged: %s): %s" % (tagged, rel))
            continue
        res = transform(text, failures, tagged[0])
        if res is None:
            print("PURE (no split): " + rel)
            continue
        orig, twin = res
        if rel.endswith("/index.qmd"):
            d = p.parent
            tw = d.parent / (d.name + "-xfail")
            shutil.copytree(d, tw)
            twp = tw / "index.qmd"
            twrel = str(twp.relative_to(root))
        else:
            twp = p.with_name(p.stem + "-xfail.qmd")
            twrel = str(twp.relative_to(root))
        p.write_text(orig)
        twp.write_text(twin)
        done[rel] = twrel
        print("SPLIT: %s -> %s" % (rel, twrel))
    (data / "split-result.json").write_text(json.dumps(done, indent=1))


if __name__ == "__main__":
    main()
