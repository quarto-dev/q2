# Brief: how good are q2's LaTeX tests? (read-only review)

Context. q2 (Rust Quarto) just gained LaTeX/PDF output on branch feature/tex-output (checkout: <CHECKOUT>, read-only for you). Its smoke-all tests live in crates/quarto/tests/smoke-all/tex/ (q1/ = documents ported from Quarto 1, new/ = written for the epic; each dir has manifest.toml). The harness evaluates each document's `_quarto.tests` block: `latex:` keys read the generated .tex (ensureFileRegexMatches, with two regex lists: must-match and must-not-match), `pdf:` keys compile and read the kept .tex (ensureLatexFileRegexMatches) or the PDF text. A document tagged `expect-fail` is known-failing.
Latest run (this branch tip, TinyTeX, 97 docs): 56 pass, 36 expected-fail, 5 skipped, 0 unexpected failures. Per-document status, expect-fail reasons, manifest feature and difference notes: docs.json (same directory as this brief).
Quarto 1 source for reference: /Users/gordon/src/quarto-cli (src/resources/filters/**, src/format/pdf/format-pdf.ts). Quarto 1 smoke tests: /Users/gordon/src/quarto-cli/tests/docs/smoke-all/. A prior survey of the Q1 LaTeX tests: <CHECKOUT>/claude-notes/research/2026-11-22-q1-latex-smoke-corpus/{survey.md,manifest.md}. The epic plans: claude-notes/plans/2026-11-18-tex-output-epic/ (index.md lists them).
The feature list to evaluate is the DeepWiki outline (Quarto 1 features implemented for LaTeX): data/deepwiki-features-2026-03-02.md (next to docs.json). You are assigned some of its numbered features (below).

Do NOT modify any file under /Users/gordon/src/q2 or /Users/gordon/src/quarto-cli. Do not run cargo, nextest or q2. Do not spawn sub-agents. Write only your output file.

For each assigned feature:
1. Find every test in smoke-all/tex/ (grep the documents; docs.json `feature` is only a hint) that exercises it. Also note any in crates/quarto-core/tests/fixtures/tex/ you happen across, but do not search exhaustively there.
2. Read each such document's predicates. Judge whether it EXERCISES the feature (input actually uses it) and MEASURES it (assertions would fail if the feature were broken or absent). Use Quarto 1's source to know what a correct .tex contains for the feature (environment names, packages, commands). Rubric:
   - strong: asserts feature-specific output markers (and ideally a must-not-match for the unsupported form); would fail if the feature broke.
   - adequate: asserts the feature's main marker but misses variants/options, or checks only presence.
   - weak: asserts generic text that appears without the feature (body text, noErrors, a preamble line present for other reasons), or the regex is loose enough to pass a broken implementation. Give the concrete example of how it could false-pass.
   - none: no test.
   Also say whether an `expect-fail` is legitimate (the reason correctly names a missing q2 behavior that Q1 has) or stale/suspicious, and whether passing tests could be passing for the wrong reason.
3. If a feature has none/weak coverage, list Quarto 1 smoke-all tests that cover it (path, formats declared, what they assert), and say whether they could be ported (assertions on .tex possible) or only exist for html/typst/etc. If none exist, say a new test is needed and give a short spec: input snippet idea, 3-6 regexes (must / must-not) a correct q2 .tex should satisfy, derived from Q1 source.
4. Record q2's apparent status for the feature from the test evidence only (implemented-and-verified / implemented-unverified / known-missing via expect-fail / unknown), without reading q2 implementation code.

Output: write JSON to the path given below: {"group": "...", "features": [{"deepwiki_no": n, "name": "...", "coverage": "strong|adequate|weak|none", "q2_status": "...", "tests": [{"path": "...", "run_status": "pass|expected-fail|skipped", "exercises": true|false, "measures": "strong|adequate|weak", "assessment": "1-3 sentences, with a concrete false-pass example when weak"}], "expect_fail_assessment": "...", "q1_candidates": [{"path": "...", "formats": [...], "portable": true|false, "note": "..."}], "new_test_spec": "... or null", "notes": "..."}], "cross_cutting": ["observations about test quality that span features, e.g. patterns of weak regexes, harness limits"]}.
Then reply with a short (<=250 words) summary: counts by coverage level, the 3 most important findings, and anything you could not determine.
