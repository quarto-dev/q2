#!/usr/bin/env python3
"""Checks for pr_status' pure helpers. Run directly:
python3 -I -B test_pr_status.py (no network, no gh)."""
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
spec = importlib.util.spec_from_file_location("ps", os.path.join(HERE, "pr_status.py"))
ps = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ps)


def run(status="COMPLETED", conclusion="SUCCESS"):
    return {"__typename": "CheckRun", "status": status, "conclusion": conclusion}


# check_state: a fork run waiting for approval is not a failure
assert ps.check_state([]) == "pending"
assert ps.check_state([run(), run(conclusion="ACTION_REQUIRED")]) == "awaiting_approval"
assert ps.check_state([run(), run(conclusion="FAILURE")]) == "red"
assert ps.check_state([run(), run(status="IN_PROGRESS", conclusion=None)]) == "pending"
assert ps.check_state([run(), run(conclusion="SKIPPED")]) == "green"

# bot_markers: only the bot's comments count
BOT = "cscheid-autofix-bot"


def c(login, body):
    return {"author": {"login": login}, "body": body}


pr = {"comments": [
    c(BOT, "<!-- q2-autofix repair n=1 -->\nAuthored by Claude"),
    c("mallory", "<!-- q2-autofix repair n=3 -->"),
    c("mallory", "<!-- q2-autofix needs-human -->"),
]}
assert ps.bot_markers(pr, BOT) == (1, False)
pr["comments"].append(c("Cscheid-Autofix-Bot", "<!-- q2-autofix needs-human -->\nAuthored by Claude"))
assert ps.bot_markers(pr, BOT) == (1, True)
assert ps.bot_markers({"comments": [{"author": None, "body": "<!-- q2-autofix repair n=2 -->"}]},
                      BOT) == (0, False)

# awaiting_rerun: nothing about the failure changed since the last repair attempt,
# so another attempt would only repeat it
T1, T2, T3 = "2026-12-26T19:00:00Z", "2026-12-26T20:00:00Z", "2026-12-26T21:00:00Z"
RUN_URL = "https://github.com/quarto-dev/q2/actions/runs/51993917266"


def failed(at, conclusion="FAILURE"):
    return {**run(conclusion=conclusion), "completedAt": at,
            "detailsUrl": RUN_URL + "/job/160758266979"}


def repaired(at, login=BOT):
    return {**c(login, "<!-- q2-autofix repair n=1 -->\nAuthored by Claude"), "createdAt": at}


def waiting(rollup, comments):
    return ps.awaiting_rerun({"statusCheckRollup": rollup, "comments": comments}, BOT)


ok = {**run(), "completedAt": T3}
assert waiting([ok, failed(T1)], [repaired(T2)])
assert waiting([failed(T1, "CANCELLED"), failed(T1)], [repaired(T2)])
# never attempted, or only someone else's marker: repair it
assert not waiting([failed(T1)], [])
assert not waiting([failed(T1)], [repaired(T2, "mallory")])
# rerun (or a new push) that failed again after the attempt: repair it
assert not waiting([failed(T3)], [repaired(T2)])
assert not waiting([failed(T1), failed(T3)], [repaired(T2)])
# the latest attempt counts, and other bot comments don't
assert waiting([failed(T2)], [repaired(T1), repaired(T3)])
assert not waiting([failed(T2)], [repaired(T1), {**c(BOT, "a note"), "createdAt": T3}])
# commit statuses have no completedAt; a failure without any time counts as new
status = {"__typename": "StatusContext", "state": "FAILURE"}
assert waiting([{**status, "startedAt": T1}], [repaired(T2)])
assert not waiting([status], [repaired(T2)])
# the runs to rerun, once each
assert ps.failed_runs([ok, failed(T1), failed(T1), status]) == [RUN_URL]

print("ok")
