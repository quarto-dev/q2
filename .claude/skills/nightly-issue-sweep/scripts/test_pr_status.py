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

print("ok")
