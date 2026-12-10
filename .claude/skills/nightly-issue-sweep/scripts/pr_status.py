#!/usr/bin/env python3
"""Classify the bot's open PRs for the Repair phase.

The sweep's PRs are the open PRs authored by the bot account (--bot), opened
from its fork. Prints one JSON object:

    {"needs_repair": [{"number", "title", "url", "head", "state", "attempts",
                       "ignore_failures"}],
     "blocked_shared": [...], "awaiting_approval": [...], "pending": [...],
     "green": [...], "needs_human": [...],
     "shared_failures": [...], "ci_notes": [...]}

`state` is one of: awaiting_approval, pending, green, red, conflicting.
Fork PRs from the bot need a maintainer to approve each CI run;
until then the PR is `awaiting_approval`, and the sweep leaves it alone.

A PR needs repair when it is red or conflicting, has fewer than
MAX_ATTEMPTS repair markers, and is parked by none of: the
`autofix:needs-human` label (a maintainer can add it), a needs-human marker
comment from the bot, or draft status. Parked PRs go to `needs_human`. The
bot leaves one marker comment per repair attempt, and one when it gives up:

    <!-- q2-autofix repair n=<K> -->
    <!-- q2-autofix needs-human -->

Only markers in comments written by the bot count, so nobody else can use
up a PR's attempts. Open PRs still labelled `autofix` but not authored by
the bot predate the bot account; they go to `needs_human` with a note, since
the bot can't push to them.

With --shared, CI failures are also compared across PRs and `main`
(ci_failures.py). `shared_failures` lists the suspect failures. A red PR
whose failures are *all* shared goes to `blocked_shared` instead: repairing
it can't help, and it doesn't use up an attempt. A red PR with some shared
failures gets them in `ignore_failures`, so the repair agent leaves them
alone.

Usage: pr_status.py --bot LOGIN [--max-attempts 3] [--shared]
"""

import argparse
import json
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ci_failures  # noqa: E402

REPO = "quarto-dev/q2"
REPAIR_RE = re.compile(r"<!--\s*q2-autofix repair n=(\d+)")
NEEDS_HUMAN_RE = re.compile(r"<!--\s*q2-autofix needs-human\b")
FAIL = {"FAILURE", "ERROR", "CANCELLED", "TIMED_OUT", "STARTUP_FAILURE"}
FIELDS = ("number,title,url,headRefName,headRefOid,labels,mergeable,"
          "statusCheckRollup,comments,isDraft,author")


def run(cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def check_state(rollup):
    """awaiting_approval / pending / green / red from statusCheckRollup
    (checks + statuses). ACTION_REQUIRED is a fork-PR run waiting for a
    maintainer's approval, not a failure."""
    if not rollup:
        return "pending"
    if any(c.get("conclusion") == "ACTION_REQUIRED" for c in rollup):
        return "awaiting_approval"
    states = []
    for c in rollup:
        if c.get("__typename") == "StatusContext":
            states.append({"SUCCESS": "ok", "PENDING": "run", "EXPECTED": "run"}
                          .get(c.get("state"), "fail"))
        elif c.get("status") != "COMPLETED":
            states.append("run")
        elif c.get("conclusion") in FAIL:
            states.append("fail")
        else:
            states.append("ok")  # SUCCESS, NEUTRAL, SKIPPED
    # Wait for every check to finish before calling a PR red: repair needs
    # `gh run rerun --failed` and `--log-failed`, which only work on a
    # finished run, and a merge-and-push mid-run wastes an attempt.
    if "run" in states:
        return "pending"
    return "red" if "fail" in states else "green"


def waiting_runs(sha):
    """Number of workflow runs for this commit that wait for approval. The
    rollup can be empty for these, so ask the runs API directly."""
    return json.loads(run(["gh", "api",
                           f"repos/{REPO}/actions/runs?head_sha={sha}&status=action_required",
                           "--jq", "{n: .total_count}"]))["n"]


def bot_markers(pr, bot):
    """(repair attempts, needs-human marker present), from the bot's comments only."""
    mine = [c["body"] or "" for c in pr["comments"]
            if ((c.get("author") or {}).get("login") or "").lower() == bot.lower()]
    attempts = max([int(m) for b in mine for m in REPAIR_RE.findall(b)] or [0])
    return attempts, any(NEEDS_HUMAN_RE.search(b) for b in mine)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bot", required=True, help="login of the sweep's bot account")
    ap.add_argument("--max-attempts", type=int, default=3)
    ap.add_argument("--shared", action="store_true",
                    help="detect failures shared across PRs and main (slower: reads CI logs)")
    args = ap.parse_args()

    prs = json.loads(run([
        "gh", "pr", "list", "--repo", REPO, "--state", "open", "--author", args.bot,
        "--limit", "100", "--json", FIELDS]))
    legacy = [p for p in json.loads(run([
        "gh", "pr", "list", "--repo", REPO, "--state", "open", "--label", "autofix",
        "--limit", "100", "--json", "number,title,url,headRefName,author"]))
        if (p["author"]["login"] or "").lower() != args.bot.lower()]
    out = {"needs_repair": [], "blocked_shared": [], "awaiting_approval": [], "pending": [],
           "green": [], "needs_human": [], "shared_failures": [], "ci_notes": []}
    for p in legacy:
        out["needs_human"].append({"number": p["number"], "title": p["title"], "url": p["url"],
                                   "head": p["headRefName"], "state": "unknown", "attempts": 0,
                                   "note": f"opened by {p['author']['login']} before the bot "
                                           "account; the bot can't push to it"})
    shared = {}
    if args.shared and any(check_state(p["statusCheckRollup"]) == "red" for p in prs):
        root = run(["git", "rev-parse", "--show-toplevel"]).strip()
        analysis = ci_failures.collect(root, args.bot)
        out["shared_failures"] = analysis["suspects"]
        out["ci_notes"] = analysis["notes"]
        shared = analysis["prs"]
    for pr in prs:
        labels = {l["name"] for l in pr["labels"]}
        attempts, gave_up = bot_markers(pr, args.bot)
        state = check_state(pr["statusCheckRollup"])
        if state == "pending" and waiting_runs(pr["headRefOid"]):
            state = "awaiting_approval"
        if pr["mergeable"] == "CONFLICTING":
            state = "conflicting"
        elif pr["mergeable"] == "UNKNOWN" and state == "green":
            state = "pending"  # GitHub hasn't computed mergeability yet
        entry = {"number": pr["number"], "title": pr["title"], "url": pr["url"],
                 "head": pr["headRefName"], "state": state, "attempts": attempts}
        if "autofix:needs-human" in labels:
            out["needs_human"].append({**entry, "note": "label"})
        elif gave_up:
            out["needs_human"].append({**entry, "note": "bot gave up (needs-human marker)"})
        elif pr.get("isDraft"):
            out["needs_human"].append({**entry, "note": "draft"})
        elif state in ("red", "conflicting"):
            ci = shared.get(str(pr["number"]), {})
            if ci.get("shared"):
                entry["ignore_failures"] = ci["shared"]
            if state == "red" and ci.get("shared") and not ci.get("own"):
                out["blocked_shared"].append(entry)
            elif attempts >= args.max_attempts:
                out["needs_human"].append({**entry, "note": "attempt cap reached"})
            else:
                out["needs_repair"].append(entry)
        else:
            out[state].append(entry)
    json.dump(out, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main()
