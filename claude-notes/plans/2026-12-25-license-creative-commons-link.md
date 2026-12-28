---
title: 'Link Creative Commons licences in the Reuse section'
date: 2026-12-25
description: 'A Creative Commons short name in `license` renders as a link to the licence text, as in Quarto 1.'
status: done
braid:
  strand: bd-o5bxhu2z
---

Issue: [GH #1725](https://github.com/quarto-dev/q2/issues/1725)

## Overview

`create_license_section` (`crates/quarto-core/src/transforms/appendix.rs`) wrote
every string `license` as plain text. A Creative Commons short name now becomes
a `rel="license"` link: `license: CC BY` gives "CC BY 4.0", linked to
`https://creativecommons.org/licenses/by/4.0/`. The rules are Quarto 1's
(`creativeCommonsLicense` and `creativeCommonsUrl` in `format-html-appendix.ts`):

- The names are the six CC BY licences, in any case, and CC0.
- The version defaults to 4.0, or 1.0 for CC0.
- A `lang` other than `en` links to the translated deed (`deed.fr`), except for
  CC0.

There are two differences from Quarto 1:

- The whole string must name the licence. Quarto 1 matches inside a longer
  string and drops the rest, so "CC BY 4.0 except images" loses its exception.
  Here that string stays plain text.
- CC0 is accepted in any case and with a version, like the other names.

The `url` of a licence object is GH #1727 and is not part of this change.

## Work items

- [x] Failing unit tests and `render_to_file` test
- [x] Recognise the names and emit the link
- [x] Check the `deed` URL in the Spanish smoke-all fixture
- [x] Render the issue's example with `q2`
