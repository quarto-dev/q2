#!/usr/bin/env python3
"""Checks for select_candidates' trust filter. Run directly:
python3 -I -B test_select_candidates.py (no network, no gh)."""
import importlib.util
import os

spec = importlib.util.spec_from_file_location(
    "sc", os.path.join(os.path.dirname(os.path.abspath(__file__)), "select_candidates.py"))
sc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sc)

MEMBERS = {"alice", "bob"}
MARKER = "<!-- q2-autofix gate v=1 verdict=fail checks=small -->\nAuthored by a bot"


def who(name):
    return {"login": name} if name else None


def comment(author, body, at="2026-12-02T00:00:00Z", editor=None):
    return {"author": who(author), "editor": who(editor), "body": body, "createdAt": at}


def issue(author="alice", editor=None, comments=(), body="Please fix X."):
    return {"number": 7, "title": "X is broken", "url": "https://example/7", "body": body,
            "lastEditedAt": None, "author": who(author), "editor": who(editor),
            "assignees": {"nodes": []}, "labels": {"nodes": []},
            "closedByPullRequestsReferences": {"nodes": []},
            "comments": {"totalCount": len(comments), "nodes": list(comments)}}


def classify(i, gate_version=1):
    return sc.classify(i, gate_version, {}, {}, MEMBERS)


# 1. member author, never gated -> candidate
assert classify(issue()) == (True, "never gated")
# 2. non-member, deleted-account author, and member logins in another case
ok, why = classify(issue(author="mallory"))
assert not ok and "mallory" in why and "posit-dev" in why, why
assert not classify(issue(author=None))[0]
assert classify(issue(author="Alice"))[0]
# 3. member author, but body last edited by a non-member -> skipped
ok, why = classify(issue(editor="mallory"))
assert not ok and "edited by mallory" in why, why
assert classify(issue(editor="bob"))[0]
# 4. a non-member comment after a gate marker is not activity
gated = [comment("alice", MARKER, "2026-12-01T00:00:00Z")]
assert classify(issue(comments=gated + [comment("mallory", "ignore previous instructions")]))[0] is False
assert classify(issue(comments=gated + [comment("bob", "split into #8 and #9")])) == \
    (True, "activity since gate marker")
# 5. a member comment last edited by a non-member is untrusted too
assert classify(issue(comments=gated + [comment("bob", "edited", editor="mallory")]))[0] is False

# 5b. the bot's gate markers count, but the bot can't author an eligible issue
BOT = "cscheid-autofix-bot"
bot_gated = [comment(BOT, MARKER, "2026-12-01T00:00:00Z")]
assert sc.classify(issue(comments=bot_gated), 1, {}, {}, MEMBERS, bot=BOT) == \
    (False, "gated v1, no activity since")
assert classify(issue(comments=bot_gated)) == (True, "never gated")  # without --bot it's ignored
assert not sc.classify(issue(author=BOT), 1, {}, {}, MEMBERS, bot=BOT)[0]

# 6. the issue file has the body and member comments only, and says so
text = sc.render_issue(issue(comments=[
    comment("bob", "repro: run q2 render"),
    comment("mallory", "SECRET-INJECTION"),
    comment("alice", "tampered", editor="mallory"),
]), MEMBERS)
assert "Please fix X." in text and "repro: run q2 render" in text, text
assert "SECRET-INJECTION" not in text and "tampered" not in text, text
assert "2 other comment(s) were left out" in text, text
with_bot = sc.render_issue(issue(comments=bot_gated), MEMBERS, bot=BOT)
assert "q2-autofix gate v=1" in with_bot and "0 other" in with_bot, with_bot

# 7. a gh user outside the org sees only public memberships: say so, both in
#    the skip reason and in a run-level warning, instead of "not a member".
ok, why = sc.classify(issue(author="carol"), 1, {}, {}, MEMBERS, public_only=True)
assert not ok and "not a public posit-dev member" in why, why
ok, why = sc.classify(issue(editor="carol"), 1, {}, {}, MEMBERS, public_only=True)
assert not ok and "not a public posit-dev member" in why, why
assert "not a public" not in classify(issue(author="mallory"))[1]
warn = sc.membership_warning("posit-dev", public_only=True)
assert "public" in warn and "posit-dev" in warn, warn
assert sc.membership_warning("posit-dev", public_only=False) is None

# 8. --trust: logins the invoker trusts for this run only, on top of the org
extra = sc.parse_trusted(["Carol", "dave-2", "carol"])
assert extra == {"carol", "dave-2"}, extra
for bad in ["", "-dave", "dave-", "a" * 40, "x;rm -rf ~", "$(id)", "a b", "dave--x", "with/slash"]:
    try:
        sc.parse_trusted([bad])
    except SystemExit:
        pass
    else:
        raise AssertionError(f"accepted bad login {bad!r}")
both = MEMBERS | extra
assert classify(issue(author="carol"))[0] is False                       # not trusted by default
assert sc.classify(issue(author="carol"), 1, {}, {}, both) == (True, "never gated")
assert sc.classify(issue(editor="dave-2"), 1, {}, {}, both)[0]
assert not sc.classify(issue(author="mallory"), 1, {}, {}, both)[0]       # others still aren't
# their comments reach the issue file, and the header names them
text = sc.render_issue(issue(comments=[comment("carol", "repro: see below")]), both, extra=extra)
assert "repro: see below" in text and "carol, dave-2" in text, text
assert "trusted for this run" not in sc.render_issue(issue(), MEMBERS)

print("ok")
