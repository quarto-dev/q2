# Writing notes and plans that render under q2

`claude-notes/` is a Quarto 2 website (`claude-notes/_quarto.yml`, strand
bd-uk8zgkha). Every `.md` under it is a qmd document: plans, research,
instructions, this file. Write them in qmd, not in the Markdown you would
write for GitHub or Pandoc.

The user-facing list of differences is the docs page "Migrating Markdown to
Quarto 2" (`docs/guides/authoring/migrating-markdown.qmd`;
`q2 agents-info guides/authoring/migrating-markdown.md` prints it). Read it once.
The habits that most often break a note here, in order of frequency:

1. A `$` that is not math: `$5 and $10`, `$ cargo run`. Write `\$`, or put the
   command in a code span or fence.
2. Underscore filenames in prose: `_quarto.yml and _brand.yml` pairs into
   emphasis. Write `\_quarto.yml`, or use code spans (better: they are filenames).
3. Braces in prose: `{ a, b }`, `{python}`. Code span or `\{ \}`.
4. A code block indented four spaces. Use a fence; q2 does not support indented
   code (Q-2-59).
5. A stray backtick, or a code span that contains a backtick with single-backtick
   delimiters. Use double backticks around a span that contains one.
6. Bare brackets as editorial marks: `[REVISED]`, `[sic]`, `**[Q-1]**`,
   `[[a-ref]]`. They become spans with a warning (Q-2-49); write `\[REVISED\]`.
   A code expression (`argv[1]`, `[2, 4]`, `["mermaid"]`) goes in a code span
   instead. A checkbox state q2 does not know, `- [~]` or `- [-]`, is the same
   warning; write `- \[\~\]`. And `- [x]**bold**` with no space after `]` is not
   a task item at all.
7. Reference-style links `[text][1]`. Only inline links work.
8. A heading underlined with `===` or `---`. It silently becomes a paragraph;
   use `#`.
9. A multi-paragraph footnote written Pandoc-style (`[^1]: First.` and an
   indented second paragraph). Write it as a block footnote: `::: ^1` on its
   own line, the paragraphs, `:::`.
10. Continuation lines of a `- [x]` item indented six spaces to sit under the
    text. The item's content column is 2 (`[x]` is content), so a paragraph after
    a blank line, a fenced block or a sub-list at column 6 is an *indented code
    block*. Indent continuations two spaces. `scripts/q2-dedent-task-items.py`
    re-indents an existing file.
11. A fenced block that contains another fence (a Rust raw string holding a
    ```` ```{r} ```` cell, a Markdown example with its own fences). Use four
    backticks for the outer fence. One diagnostic looks through it on purpose:
    an inner ```` ```{{r}} ```` opener (the Quarto 1 doubled-brace form) still
    reports Q-2-50, so a note that documents that idiom opts out in its front
    matter, `diagnostics: {Q-2-50: {level: off, reason: "..."}}`.
12. A shortcode quoted in a code span or a fenced code block. Shortcodes
    expand there on purpose (textual inclusion of snippets), so a quoted
    `{{< include "x.qmd" >}}` reports Q-17-2 and `{{{< meta title >}}}` reports
    Q-16-5 and renders as `?meta:title`. In a span or in prose write it with
    triple braces, `{{{< meta title >}}}` (renders with double); for a block,
    open the fence as `` ```{.yaml shortcodes="false"} `` and leave its content
    alone. A span that must show the triple-brace form takes the same
    attribute: `` `{{{< x >}}}`{shortcodes="false"} ``{shortcodes="false"}.
13. Angle brackets in prose (Q-2-9): q2 reads `<x>` as an HTML tag and passes it
    through, so the reader sees nothing. A generic type goes in a code span
    (`` `Vec<String>` ``, the whole expression). A placeholder escapes the `<`:
    `"Authenticated as \<email>"`. HTML you actually want rendered is a raw
    inline, `` `<br>`{=html} `` (with a space on each side when it sits between
    two code spans), or a tag-only line becomes a ```` ```{=html} ```` block.

Whitespace-flanked `*`, `~16`, `x^2` and a bare `@` (`` `main` @ `sha` ``) are
literal text and need nothing. `snake_case` is fine.

A backslash before any syntax character is always safe (`\A` is a literal `A`),
so when in doubt, escape.

## Front matter on plans

Every plan in `claude-notes/plans/` starts with front matter giving at least
`title:`, `date:` and `description:` (one sentence on what the work is, shown
in the plans table); the plans listing (`plans/index.md`) is built from them.
The title block renders the title, so do not repeat it as a `#` heading.

```yaml
---
title: 'Fix `_scope`: lexical regression (bd-XXXX)'
date: 2026-10-09
description: 'Restores `_scope: lexical` handling, which broke when metadata strings began parsing as markdown.'
date-modified: 2026-10-12  # optional
status: in-progress  # optional free-text detail goes in the comment
braid:
  strand: bd-XXXX
  priority: P2           # optional; copy from the strand
  labels: [parser]       # optional; copy from the strand
---
```

`status:` is what the plan claims, one of `draft`, `approved`, `in-progress`,
`blocked`, `done`, `superseded`, `abandoned`; put the detail in the YAML
comment, not in a `**Status:**` line. `braid.strand` is a bare strand id (the
key tools look the strand up by), never a formatted string; relationships to
other strands go in its comment or in the body. Dates are ISO `YYYY-MM-DD`.

Set `status: done` in the PR that finishes the plan's work, not in a commit
after it merges: the PR is merged only if the work is done, so the plan should
say so when it lands. A plan that spans several PRs stays `in-progress` until
the last one.

Single-quote the title (write a `'` inside it as `''`): in single quotes a
backslash escape such as `\@` reaches the markdown parser unchanged, while in
double quotes YAML rejects it. The title is markdown, so code spans work.
`scripts/claude-notes-plan-frontmatter.py` adds both keys to a plan that has
only a `#` heading and a dated filename.

**Front-matter strings are markdown by default, not just the title.** Like
Pandoc, q2 parses string-valued YAML entries — `title:`, `description:`, a
sidebar label, a nested mapping value — as markdown, so every rule in the
list above applies inside YAML too. The exceptions are machine-facing keys
kept as plain strings (`listing.contents`, the `brand` subtree,
`link-external-filter`; the table is `ANNOTATIONS` in
`crates/pampa/src/pandoc/meta_annotations.rs`): don't markdown-escape those,
the backslashes would stay in the value. The failure is Q-1-20 ("Failed to
parse metadata value as markdown") and carries the same span diagnostics a
body paragraph would: a possessive like `'connect-satellites'' build.sh'`
unescapes to apostrophe-plus-space, a close quote without an open (rule 2).
Plain values such as `status: in-progress` parse trivially; the rule bites on
punctuation. Rewording beats escaping, but when the text must stay verbatim,
tag the value `!str` (`description: !str "..."`) to skip the markdown parse —
YAML quoting still applies underneath the tag (`` `!str 'don''t'` ``). `!str`
does not protect presentation keys that are re-parsed later (`toc-title`,
website and sidebar titles, footer text: `MARKDOWN_CONFIG_PATHS` in
`crates/quarto-core/src/transforms/config_markdown.rs`); those still need
valid markdown. The user-facing reference is `docs/errors/yaml/Q-1-20.qmd`.

## Checking

Render the file you wrote:

```sh
q2 render --strict claude-notes/plans/2026-10-07-my-plan.md
```

It reports each problem with a location, and for "unclosed" errors the opening
delimiter. Rendering a plan also renders the plans listing; in a checkout where
the other plans have not been rendered yet, the listing reports
`Error [Q-12-13]: Listing item from plans/<other>.html produced no preview content`
for each of them and the command exits non-zero (bd-qpnuafn0). Those errors
name other plans: the note is clean when no reported problem names its file.
They stop once a full render has given the listing a preview for every plan. `--strict` makes warnings exit non-zero too, which is what CI does:
the test suite (`.github/workflows/test-suite.yml`, Linux leg) runs
`q2 render --strict claude-notes` with the `q2` it built from the branch, so a
note that fails to parse or warns fails the PR. `cargo xtask verify` runs the
same render right after its Rust build (`cargo run --bin q2 -- render --strict
claude-notes` on its own; it takes a few seconds). A
warning a note triggers on purpose
is switched off in that note's front matter, with a reason:
`diagnostics: {Q-2-50: {level: off, reason: "..."}}`. Errors cannot be switched off.

For the whole tree, `scripts/q2-render-tally.py claude-notes` tallies
diagnostics by code (`--list Q-2-7` shows each occurrence with its source line).
`scripts/claude-notes-escape-fixpoint.sh` applies the reviewed mechanical escapes
for the classes above; run it after merging a branch that added notes.

## A stubborn block

When a block fails and the cause is not obvious, let Pandoc read it and write it
back in qmd:

```sh
pandoc -f commonmark_x -t json block.md | cargo run -q --bin pampa -- -f json -t qmd
```

Pandoc treats every incomplete delimiter as literal text and the pampa writer
escapes it the way q2 wants. Splice the smallest block that still contains what
it references (a footnote definition, say), and diff before accepting: the
output is normalized (`__x__` becomes `**x**`, `-` list markers become `*`,
tables are re-padded, `—` becomes `---`). Use `commonmark_x`, not `markdown`:
Pandoc's `smart` extension rewrites "e.g. " into a non-breaking space.
