/*
 * tests/integration/book_multifile_html.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * book-projects P4: multi-file HTML books. Each chapter renders
 * independently (ordinary Pass 2) with one injected fact — its book
 * chapter number / appendix flag — so display numbers are chapter-local
 * ("Figure 2.1", "Figure A.1") while the per-file counter stays flat.
 *
 * The numbering contract is the one observed against real Q1 renders
 * (plan appendix: `scratchpad/minibook` + the unnumbered-interlude
 * experiment): chapter 1 → 1.1, chapter 2 → 2.1, appendix → A.1; an
 * unnumbered chapter consumes no slot and numbers its own figures flat.
 * Cross-chapter `@ref`s resolve through P5's project-wide registry
 * (ch2 shows ch1's "Figure 1.1" as a link into ch1.html); an id no
 * chapter defines keeps P4's visible unresolved placeholder.
 */

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;

use quarto_core::format::Format;
use quarto_core::project::ProjectContext;
use quarto_core::project::orchestrator::{ProjectPipeline, project_type_for};
use quarto_core::render_to_file::RenderToFileOptions;
use quarto_system_runtime::{NativeRuntime, SystemRuntime};

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

/// Count rendered .html outputs under the book's output directory.
fn count_html_outputs(project_dir: &Path) -> usize {
    let mut n = 0;
    let out = project_dir.join("_book");
    let mut stack = vec![out];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|e| e == "html") {
                n += 1;
            }
        }
    }
    n
}

/// A chapter file with an H1, a captioned figure (code-block shorthand —
/// the div + `#| fig-cap` shape does not attach captions in q2's render
/// path today, verified against a standalone non-book render), and prose
/// around it.
fn chapter_source(title: &str, fig_id: &str, fig_cap: &str, refs: &str) -> String {
    format!(
        "# {title}\n\n{refs}\n\n```{{.python}}\n#| label: {fig_id}\n#| fig-cap: {fig_cap}\nx = 1\n```\n"
    )
}

fn write_minibook(project_dir: &Path) {
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Minibook"
  author: "Test Author"
  chapters:
    - index.qmd
    - ch1.qmd
    - ch2.qmd
  appendices:
    - app-a.qmd
"#,
    );
    // Q1's book template shape: the home page is an unnumbered H1 —
    // `chapter_is_numbered` treats a string front-matter title as
    // numbered, which would consume chapter slot 1 and push every
    // chapter's number up (Q1-faithful, but not the experiment's book).
    write(
        &project_dir.join("index.qmd"),
        "# Welcome {.unnumbered}\n\nWelcome to the book.\n",
    );
    write(
        &project_dir.join("ch1.qmd"),
        &chapter_source(
            "Chapter One",
            "fig-one",
            "A figure in chapter one",
            "Chapter one's own figure is @fig-one.",
        ),
    );
    write(
        &project_dir.join("ch2.qmd"),
        &chapter_source(
            "Chapter Two",
            "fig-two",
            "A figure in chapter two",
            "Chapter two references @fig-two only; @fig-one is cross-chapter (P5).",
        ),
    );
    write(
        &project_dir.join("app-a.qmd"),
        &chapter_source(
            "Appendix Alpha",
            "fig-app",
            "A figure in the appendix",
            "The appendix references @fig-app.",
        ),
    );
}

/// Render `project_dir` as a multi-file HTML book and return the rendered
/// HTML text of one output file, found by its stem (e.g. `"ch2"`).
fn render_and_read(project_dir: &Path, stem: &str) -> String {
    let outputs = render_book_with_options(project_dir, RenderToFileOptions::default());
    read_output(&outputs, stem)
}

/// Render the book once and return every output path, so a test can read
/// several chapters' files from a single render (a second render would
/// clobber the first's outputs).
fn render_book_with_options(project_dir: &Path, options: RenderToFileOptions) -> Vec<PathBuf> {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(project_dir, runtime.as_ref()).unwrap();
    let project_type = project_type_for(&project);
    let format = Format::resolve("html", &quarto_core::early::EarlySettings::default()).unwrap();
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        format,
        "html",
        &options,
        runtime,
    );
    let summary = pollster::block_on(pipeline.run_with_book_support())
        .unwrap_or_else(|e| panic!("run_with_book_support failed: {e}"));
    assert!(
        !summary.outputs.is_empty(),
        "expected at least one output, got {:?}",
        summary.outputs
    );
    summary.outputs.into_iter().map(|o| o.output_path).collect()
}

/// Read the rendered HTML of one output, found by its stem (e.g. `"ch2"`).
fn read_output(outputs: &[PathBuf], stem: &str) -> String {
    let output_path = outputs
        .iter()
        .find(|p| {
            p.file_stem().is_some_and(|s| s == stem) && p.extension().is_some_and(|e| e == "html")
        })
        .unwrap_or_else(|| panic!("no html output with stem {stem} in {outputs:?}"));
    std::fs::read_to_string(output_path).unwrap()
}

/// P4 checklist: a 3-chapter + 1-appendix book renders N separate files
/// with per-chapter-local numbers, matching the `scratchpad/minibook`
/// experiment's observed Q1 output exactly: chapter 1 → 1.1, chapter 2 →
/// 2.1, appendix → A.1 (a separate letter sequence, not "4").
#[test]
fn three_chapter_book_renders_separate_files_with_chapter_local_numbers() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);

    let ch1 = render_and_read(&project_dir, "ch1");
    let ch2 = render_and_read(&project_dir, "ch2");
    let app_a = render_and_read(&project_dir, "app-a");

    // One output per chapter file (the multi-file-ness itself).
    assert_eq!(count_html_outputs(&project_dir), 4, "index + 3 chapters");

    // Chapter 1: H1 numbers "1"; its own figure and in-text ref are 1.1.
    assert!(
        ch1.contains("<span class=\"chapter-number\">1</span>"),
        "ch1's title must number 1: {}",
        ch1
    );
    assert!(
        ch1.contains("Figure\u{a0}1.1: A figure in chapter one"),
        "ch1 caption must be chapter-scoped 1.1: {}",
        ch1
    );
    assert!(
        ch1.contains(">Figure\u{a0}1.1</a>"),
        "ch1's same-chapter ref must show 1.1: {}",
        ch1
    );

    // Chapter 2: H1 numbers "2" — this is the assertion the flat counter
    // fails (today it renders "1"); its figure is 2.1, not 1.1 or 2.2.
    assert!(
        ch2.contains("<span class=\"chapter-number\">2</span>"),
        "ch2's title must number 2 (seeded chapter number): {}",
        ch2
    );
    assert!(
        ch2.contains("Figure\u{a0}2.1: A figure in chapter two"),
        "ch2 caption must be chapter-scoped 2.1: {}",
        ch2
    );
    // The flat-counter failure mode renders ch2's own caption with
    // chapter 1's counter — pin the exact caption string, not a bare
    // "Figure 1" prefix: ch2 legitimately carries a resolved
    // cross-chapter link reading "Figure 1.1" (P5 registry), which the
    // broader form would false-positive on.
    assert!(
        !ch2.contains("Figure\u{a0}1.1: A figure in chapter two"),
        "ch2's own figure must not use chapter 1's counter: {}",
        ch2
    );

    // Appendix: "Appendix A —" H1 shape; the figure letters A.1 —
    // a separate sequence from the numeric chapters, not "3.1"/"4.1".
    assert!(
        app_a.contains("<h1 class=\"title\">") && app_a.contains(">Appendix A — "),
        "the appendix title must carry the 'Appendix A —' prefix: {}",
        app_a
    );
    assert!(
        app_a.contains("Figure\u{a0}A.1: A figure in the appendix"),
        "appendix caption must be letter-scoped A.1: {}",
        app_a
    );
}

/// P4 checklist: an unnumbered chapter between two numbered ones (a)
/// consumes no chapter-number slot — chapter 2's numbers stay 2/2.1, not
/// 3/3.1 — and (b) numbers its own figures flat, plain `Figure 1`
/// (observed against the real unnumbered-interlude experiment; not
/// `Figure 0.1`, not chapter-scoped in any form).
#[test]
fn unnumbered_chapter_consumes_no_slot_and_numbers_flat() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    // Insert the unnumbered interlude between ch1 and ch2.
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Minibook"
  author: "Test Author"
  chapters:
    - index.qmd
    - ch1.qmd
    - ch1b.qmd
    - ch2.qmd
  appendices:
    - app-a.qmd
"#,
    );
    write(
        &project_dir.join("ch1b.qmd"),
        &chapter_source(
            "Interlude {.unnumbered}",
            "fig-interlude",
            "A figure in the interlude",
            "The interlude references @fig-interlude.",
        ),
    );

    let ch1b = render_and_read(&project_dir, "ch1b");
    let ch2 = render_and_read(&project_dir, "ch2");

    // (a) The unnumbered chapter is invisible to the chapter sequence:
    // chapter 2 still numbers 2 / 2.1.
    assert!(
        ch2.contains("<span class=\"chapter-number\">2</span>"),
        "ch2's title must still number 2 — the unnumbered interlude consumed no slot: {}",
        ch2
    );
    assert!(
        ch2.contains("Figure\u{a0}2.1: A figure in chapter two"),
        "ch2 caption must stay 2.1, not 3.1: {}",
        ch2
    );

    // (b) The interlude's own figure is flat "Figure 1" — no seed, no
    // chapter scoping of any kind.
    assert!(
        !ch1b.contains("header-section-number"),
        "the unnumbered chapter's H1 must carry no number: {}",
        ch1b
    );
    assert!(
        ch1b.contains("Figure\u{a0}1: A figure in the interlude"),
        "the interlude's own figure must number flat 1: {}",
        ch1b
    );
}

/// Every "unresolved crossref" warning a whole-book render reports, on
/// any chapter.
fn unresolved_crossref_warnings(project_dir: &Path) -> Vec<String> {
    let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
    let mut project = ProjectContext::discover(project_dir, runtime.as_ref()).unwrap();
    let project_type = project_type_for(&project);
    let format = Format::from_format_string("html").unwrap();
    let options = RenderToFileOptions::default();
    let mut pipeline = ProjectPipeline::new(
        &mut project,
        project_type,
        format,
        "html",
        &options,
        runtime,
    );
    let summary = pollster::block_on(pipeline.run_with_book_support())
        .unwrap_or_else(|e| panic!("run_with_book_support failed: {e}"));
    summary
        .outputs
        .iter()
        .flat_map(|o| o.render_output.diagnostics.iter())
        .chain(summary.project_diagnostics.iter())
        .map(|d| d.title.clone())
        .filter(|t| t.contains("unresolved crossref"))
        .collect()
}

/// bd-e4bgx1r0: a reference to a target in another chapter resolves on
/// the resume leg, from the book-wide registry. The chapter's own pass
/// cannot see that target, and used to warn "unresolved crossref" for
/// every such reference although the written link was correct. Only a
/// reference no chapter defines may warn, and it warns once.
#[test]
fn cross_chapter_references_do_not_warn_unresolved() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    write(
        &project_dir.join("ch1.qmd"),
        &chapter_source(
            "Chapter One",
            "fig-one",
            "A figure in chapter one",
            "Forward to @fig-two, and own @fig-one.",
        ),
    );
    assert_eq!(
        unresolved_crossref_warnings(&project_dir),
        Vec::<String>::new(),
        "every reference in the book has a target"
    );

    write(
        &project_dir.join("ch1.qmd"),
        &chapter_source(
            "Chapter One",
            "fig-one",
            "A figure in chapter one",
            "Forward to @fig-two, and a missing @fig-nope.",
        ),
    );
    let warnings = unresolved_crossref_warnings(&project_dir);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("@fig-nope"), "{warnings:?}");
}

/// A chapter page's `<title>` is its numbered chapter title and the book
/// title, as in Quarto 1; the home page keeps the book title alone. Every
/// page carries `book.description` as its meta description.
#[test]
fn chapter_pages_are_titled_with_their_numbered_chapter_title() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Title Book"
  description: "A book about titles."
  chapters:
    - index.qmd
    - one.qmd
    - two.qmd
    - refs.qmd
  appendices:
    - extra.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nHello.\n",
    );
    write(&project_dir.join("one.qmd"), "# First *Chapter*\n\nText.\n");
    write(
        &project_dir.join("two.qmd"),
        "---\ntitle: \"Second Chapter\"\n---\n\nText.\n",
    );
    write(
        &project_dir.join("refs.qmd"),
        "# References {.unnumbered}\n\nNone.\n",
    );
    write(
        &project_dir.join("extra.qmd"),
        "# Extra Material\n\nText.\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());

    let title_of = |stem: &str| {
        let html = read_output(&outputs, stem);
        let start = html.find("<title>").expect("page has a <title>") + "<title>".len();
        let end = html[start..].find("</title>").unwrap() + start;
        html[start..end].replace("&nbsp;", "\u{a0}")
    };
    assert_eq!(title_of("index"), "Title Book");
    assert_eq!(title_of("one"), "1\u{a0} First Chapter – Title Book");
    assert_eq!(title_of("two"), "2\u{a0} Second Chapter – Title Book");
    assert_eq!(title_of("refs"), "References – Title Book");
    assert_eq!(
        title_of("extra"),
        "Appendix A — Extra Material – Title Book"
    );

    for stem in ["index", "one", "extra"] {
        let html = read_output(&outputs, stem);
        assert!(
            html.contains(r#"<meta name="description" content="A book about titles.">"#),
            "{stem} must carry the book description"
        );
    }
}

/// bd-d8hb5zh1: `part: file.qmd` makes the part a page, as in Quarto 1.
/// The sidebar section takes the file's title and links to the page, the
/// page sits between the chapters around it in the prev/next chain, and
/// it carries no chapter number.
#[test]
fn part_naming_a_file_renders_a_part_page() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Parts Book"
  chapters:
    - index.qmd
    - one.qmd
    - part: parts/second.qmd
      chapters:
        - two.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nHello.\n",
    );
    write(&project_dir.join("one.qmd"), "# One\n\nText.\n");
    write(
        &project_dir.join("parts").join("second.qmd"),
        "# The Second Part\n\nPART-PAGE-TEXT about this part.\n\n## A part section\n\nText.\n",
    );
    write(&project_dir.join("two.qmd"), "# Two\n\nText.\n");
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());

    let part = read_output(&outputs, "second");
    assert!(part.contains("PART-PAGE-TEXT"), "{part}");
    assert!(
        part.contains("<title>The Second Part – Parts Book</title>"),
        "{part}"
    );
    assert!(
        !part.contains("header-section-number"),
        "a part page takes no chapter or section number: {part}"
    );

    let index = read_output(&outputs, "index");
    assert!(
        index.contains("The Second Part") && !index.contains("parts/second.qmd"),
        "the sidebar section must show the part's title, not its path: {index}"
    );
    assert!(
        index.contains(r#"href="parts/second.html""#),
        "the sidebar section must link to the part page: {index}"
    );

    // one -> part page -> two.
    let next_of = |html: &str| {
        let at = html.find("nav-page-next").expect("page has a next slot");
        let rest = &html[at..];
        let href = rest.find("href=\"").map(|i| i + 6).expect("next link");
        rest[href..].split('"').next().unwrap().to_string()
    };
    assert_eq!(next_of(&read_output(&outputs, "one")), "parts/second.html");
    assert_eq!(next_of(&part), "../two.html");
    // The chapter after the part still counts 2.
    assert!(
        read_output(&outputs, "two").contains("<span class=\"chapter-number\">2</span>"),
        "the part page must not take a chapter number"
    );
}

/// bd-tqeeqx1c: the home page opens with the book's title block (title,
/// subtitle, description, authors, date), and the page's own first
/// heading stays in the body under it. No other page gets the block.
#[test]
fn home_page_opens_with_the_book_title_block() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Home Book"
  subtitle: "A subtitle for the book"
  author:
    - "Ada Example"
    - "Grace Sample"
  date: "2026-11-20"
  description: "What the book is about."
  chapters:
    - index.qmd
    - one.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nHello.\n",
    );
    write(&project_dir.join("one.qmd"), "# One\n\nText.\n");
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let index = read_output(&outputs, "index");
    let one = read_output(&outputs, "one");

    let header_start = index
        .find("<header id=\"title-block-header\"")
        .unwrap_or_else(|| panic!("home page has no title block: {index}"));
    let header_end = index[header_start..].find("</header>").unwrap() + header_start;
    let block = &index[header_start..header_end];
    assert!(
        block.contains("<h1 class=\"title\">Home Book</h1>"),
        "{block}"
    );
    assert!(block.contains("A subtitle for the book"), "{block}");
    assert!(block.contains("What the book is about."), "{block}");
    assert!(
        block.contains("Ada Example") && block.contains("Grace Sample"),
        "{block}"
    );
    assert!(block.contains("November 20, 2026"), "{block}");

    assert!(
        index[header_end..].contains("Preface</h1>"),
        "the page's own heading stays in the body, after the title block"
    );
    assert!(index.contains("<title>Home Book</title>"), "{index}");
    assert!(
        !one.contains("Ada Example") && !one.contains("A subtitle for the book"),
        "a chapter page must not show the book's title block: {one}"
    );
}

/// A book page uses Bootstrap Icons for the sidebar's section chevrons,
/// the prev/next arrows and the repository icon, so the icon stylesheet
/// and its font must ship with the book. Without them those icons are
/// empty boxes of zero width.
#[test]
fn book_pages_ship_the_icon_font() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let ch1 = read_output(&outputs, "ch1");

    assert!(
        ch1.contains("bi-arrow-"),
        "the page nav uses icon classes: {ch1}"
    );
    let href = ch1
        .split("href=\"")
        .skip(1)
        // The path without its `?v=` cache-busting version (GH #1608).
        .map(|rest| rest.split('"').next().unwrap().split('?').next().unwrap())
        .find(|url| url.ends_with("bootstrap-icons.css"))
        .unwrap_or_else(|| panic!("no icon stylesheet link: {ch1}"));
    let css = project_dir.join("_book").join(href);
    assert!(css.exists(), "linked icon stylesheet {href} is not on disk");
    assert!(
        css.with_file_name("bootstrap-icons.woff").exists(),
        "the icon font must sit beside its stylesheet"
    );
}

/// bd-fod3: a book's `repo-url`, `downloads` and `sharing` show as
/// sidebar tools beside the title, in Quarto 1's order: a repository
/// icon, a download link relative to the page, and a share menu.
#[test]
fn book_sidebar_shows_repository_download_and_share_tools() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Tools Book"
  repo-url: https://github.com/example/tools-book
  downloads: [epub]
  sharing: [twitter, facebook]
  chapters:
    - index.qmd
    - part/deep.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nHello.\n",
    );
    write(
        &project_dir.join("part").join("deep.qmd"),
        "# Deep\n\nText.\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let index = read_output(&outputs, "index");
    let deep = read_output(&outputs, "deep");

    let at = |html: &str, needle: &str| {
        html.find(needle)
            .unwrap_or_else(|| panic!("`{needle}` not found in: {html}"))
    };
    let repo = at(
        &index,
        "href=\"https://github.com/example/tools-book\" title=\"Source Code\"",
    );
    let download = at(&index, "href=\"Tools-Book.epub\" title=\"Download ePub\"");
    let share = at(&index, "title=\"Share\"");
    assert!(repo < download && download < share, "Quarto 1's tool order");
    assert!(index.contains("bi bi-github"), "{index}");
    assert!(
        index.contains("href=\"https://twitter.com/intent/tweet?url=|url|\"")
            && index.contains("href=\"https://www.facebook.com/sharer/sharer.php?u=|url|\""),
        "share links keep the |url| placeholder for quarto-nav.js: {index}"
    );
    assert!(index.contains("sidebar-tools-main tools-wide"), "{index}");

    // From a subfolder the download link climbs to the book root.
    at(&deep, "href=\"../Tools-Book.epub\" title=\"Download ePub\"");
}

/// bd-jib92bnc: a chapter's title is the page's `h1.title`, numbered,
/// whether the author wrote it as a first heading or as front matter
/// `title:`. The heading leaves the body, its id moves onto the title so
/// `page.html#sec-id` still works, and sections number inside the chapter
/// in both forms. Markup verified against Quarto 1.9.38.
#[test]
fn chapter_title_is_the_numbered_title_block_heading() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Title Forms"
  chapters:
    - index.qmd
    - heading.qmd
    - frontmatter.qmd
    - late.qmd
    - plain.qmd
  appendices:
    - extra.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nSee @sec-heading, @sec-late and @sec-extra.\n",
    );
    write(
        &project_dir.join("heading.qmd"),
        "---\nsubtitle: \"A subtitle\"\n---\n\n# Heading *Form* {#sec-heading}\n\nText.\n\n## First\n\nx\n",
    );
    write(
        &project_dir.join("frontmatter.qmd"),
        "---\ntitle: \"Front Matter Form\"\n---\n\nText.\n\n## First\n\nx\n\n## Second\n\nx\n",
    );
    // Quarto 1 takes the first heading of any level, wherever it sits.
    write(
        &project_dir.join("late.qmd"),
        "Words before any heading.\n\n## Late Heading {#sec-late}\n\nText.\n\n## Sub\n\nx\n",
    );
    write(
        &project_dir.join("plain.qmd"),
        "# Plain {.unnumbered}\n\nText.\n\n## Sub\n\nx\n",
    );
    write(
        &project_dir.join("extra.qmd"),
        "# Extra Material {#sec-extra}\n\nText.\n\n## Sub\n\nx\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let page = |stem: &str| read_output(&outputs, stem);
    let h1s = |html: &str| html.matches("<h1").count();

    // Heading form: numbered h1.title carrying the id; nothing left in the body.
    let heading = page("heading");
    assert!(
        heading.contains(
            "<h1 class=\"title\"><span id=\"sec-heading\" class=\"quarto-section-identifier\">\
             <span class=\"chapter-number\">1</span>\u{a0} \
             <span class=\"chapter-title\">Heading <em>Form</em></span></span></h1>"
        ),
        "{heading}"
    );
    assert_eq!(
        h1s(&heading),
        1,
        "the heading must leave the body: {heading}"
    );
    assert!(
        heading.find("<h1 class=\"title\">").unwrap() < heading.find("A subtitle").unwrap(),
        "the title comes before the subtitle"
    );
    assert!(
        heading.contains("header-section-number\">1.1<"),
        "{heading}"
    );
    assert!(
        heading.contains("<title>1\u{a0} Heading Form – Title Forms</title>"),
        "{heading}"
    );

    // Front matter form: same numbered title, and sections 2.1, 2.2.
    let frontmatter = page("frontmatter");
    assert!(
        frontmatter.contains(
            "<h1 class=\"title\"><span class=\"chapter-number\">2</span>\u{a0} \
             <span class=\"chapter-title\">Front Matter Form</span></h1>"
        ),
        "{frontmatter}"
    );
    assert!(
        frontmatter.contains("header-section-number\">2.1<")
            && frontmatter.contains("header-section-number\">2.2<"),
        "sections number inside chapter 2: {frontmatter}"
    );

    // A first heading that is neither level 1 nor the first block.
    let late = page("late");
    assert!(
        late.contains("<span class=\"chapter-number\">3</span>")
            && late.contains("<span class=\"chapter-title\">Late Heading</span>"),
        "{late}"
    );
    assert!(late.contains("Words before any heading."), "{late}");
    assert!(late.contains("header-section-number\">3.1<"), "{late}");

    // An unnumbered chapter: bare title, no numbers anywhere.
    let plain = page("plain");
    let plain_title = &plain[plain.find("<h1 class=\"title\">").unwrap()..];
    let plain_title = &plain_title[..plain_title.find("</h1>").unwrap()];
    assert!(plain_title.ends_with(">Plain</span>"), "{plain_title}");
    assert!(!plain_title.contains("chapter-number"), "{plain_title}");
    assert!(!plain.contains("header-section-number"), "{plain}");

    // An appendix: "Appendix A — Title", sections A.1.
    let extra = page("extra");
    assert!(
        extra.contains(
            "<h1 class=\"title\"><span id=\"sec-extra\" class=\"quarto-section-identifier\">\
             Appendix A — Extra Material</span></h1>"
        ),
        "{extra}"
    );
    assert!(extra.contains("header-section-number\">A.1<"), "{extra}");

    // Cross-references to the lifted headings still resolve and land.
    let index = page("index");
    assert!(
        index.contains("href=\"heading.html#sec-heading\""),
        "{index}"
    );
    assert!(
        index.contains(">Chapter\u{a0}1</a>") || index.contains(">Chapter 1</a>"),
        "{index}"
    );
    assert!(index.contains("href=\"late.html#sec-late\""), "{index}");
    assert!(index.contains("href=\"extra.html#sec-extra\""), "{index}");
    assert!(!index.contains("quarto-unresolved-ref"), "{index}");
    // The home page keeps its own heading in the body.
    assert!(index.contains("Preface</h1>"), "{index}");
}

/// Quarto 1 does no appendix processing on a book page: footnotes stay a
/// plain list at the end of the chapter, with no "Footnotes" heading and
/// no `#quarto-appendix` container. A chapter's own section that happens
/// to be titled "Footnotes" must survive: the appendix step used to take
/// it for the generated footnote list and remove it from the page.
#[test]
fn book_pages_get_no_appendix_processing() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    write(
        &project_dir.join("ch1.qmd"),
        "# Chapter One\n\nText.\n\n## Footnotes\n\nSECTION-BODY has a note.[^1]\n\n[^1]: NOTE-TEXT here.\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let ch1 = read_output(&outputs, "ch1");

    assert!(
        ch1.contains("SECTION-BODY"),
        "the author's section must stay: {ch1}"
    );
    assert!(ch1.contains("NOTE-TEXT"), "{ch1}");
    assert!(
        ch1.contains("id=\"fnref1\""),
        "the note's back-link target must exist: {ch1}"
    );
    assert!(!ch1.contains("quarto-appendix"), "{ch1}");
}

/// `Q-5-62`: a book that offers a download warns when the linked file is
/// not in the output directory, and names the command that writes it.
/// Once the file is there, the warning is gone.
#[test]
fn missing_book_download_warns_with_the_command_to_render_it() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Download Book"
  downloads: [epub]
  chapters:
    - index.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nHello.\n",
    );
    let warnings = |project_dir: &Path| -> Vec<String> {
        let runtime: Arc<dyn SystemRuntime> = Arc::new(NativeRuntime::new());
        let mut project = ProjectContext::discover(project_dir, runtime.as_ref()).unwrap();
        let project_type = project_type_for(&project);
        let format = Format::from_format_string("html").unwrap();
        let options = RenderToFileOptions::default();
        let mut pipeline = ProjectPipeline::new(
            &mut project,
            project_type,
            format,
            "html",
            &options,
            runtime,
        );
        let summary = pollster::block_on(pipeline.run_with_book_support()).unwrap();
        summary
            .project_diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("Q-5-62"))
            .map(|d| format!("{d:?}"))
            .collect()
    };

    let first = warnings(&project_dir);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("Download-Book.epub"), "{first:?}");
    assert!(first[0].contains("q2 render --to epub"), "{first:?}");

    std::fs::write(
        project_dir.join("_book").join("Download-Book.epub"),
        b"epub",
    )
    .unwrap();
    assert_eq!(warnings(&project_dir), Vec::<String>::new());
}

/// Sections of an unnumbered chapter (a preface, say) carry no number.
/// Quarto 1 turns section numbering off for such a chapter; without that
/// the sections count from an unset chapter slot and read "0.1", "0.2".
/// A numbered chapter in the same book still numbers its sections.
#[test]
fn sections_of_an_unnumbered_chapter_are_not_numbered() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    write(
        &project_dir.join("index.qmd"),
        "# Welcome {.unnumbered}\n\nWelcome.\n\n## Preface section\n\nText.\n\n### Deeper\n\nText.\n",
    );
    write(
        &project_dir.join("ch1.qmd"),
        "# Chapter One\n\nText.\n\n## First section\n\nText.\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let index = read_output(&outputs, "index");
    let ch1 = read_output(&outputs, "ch1");

    assert!(index.contains("Preface section"), "{index}");
    assert!(
        !index.contains("header-section-number"),
        "an unnumbered chapter's sections must carry no number: {index}"
    );
    assert!(
        ch1.contains("header-section-number\">1.1<"),
        "a numbered chapter still numbers its sections: {ch1}"
    );
}

/// P4 checklist: a same-chapter `@ref` resolves to a working link with
/// the correct (chapter-scoped) number.
#[test]
fn same_chapter_ref_resolves_to_working_link() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    let ch2 = render_and_read(&project_dir, "ch2");

    // The link to the same chapter's figure carries the scoped number
    // and a working in-page anchor target. (The minibook's ch2 also
    // holds a deliberate cross-chapter ref — `@fig-one`, resolved to
    // "Figure 1.1" — whose registry resolution is pinned by the next
    // test, so the "not unresolved" check here is scoped to the
    // same-chapter link.)
    assert!(
        ch2.contains("href=\"#fig-two\""),
        "the same-chapter ref must link to the figure anchor: {}",
        ch2
    );
    assert!(
        ch2.contains(">Figure\u{a0}2.1</a>"),
        "the same-chapter ref must show the scoped number: {}",
        ch2
    );
    assert!(
        ch2.contains("<a href=\"#fig-two\" class=\"quarto-xref\">"),
        "the same-chapter link must not carry the unresolved-ref class: {}",
        ch2
    );
}

/// P4 checklist: sidebar navigation generated from P1's config
/// translation renders correctly for a real multi-chapter book — the
/// sidebar itself, the book title, one decorated link per chapter
/// (Q1's `numberChapterHtmlNav` spans, labels sourced from each page's
/// front-matter title), the active state on the current page, and the
/// Appendices collapsible section. Navbar: books are sidebar-style in
/// Q1 too — nothing to assert. Download-tools: P1's `download_tools`
/// entries are inert config until a sidebar-tools renderer exists
/// (bd-fod3), so they have no HTML surface to assert here.
#[test]
fn sidebar_renders_decorated_chapter_links_for_multichapter_book() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    // Front-matter titles give the sidebar labels to decorate (without
    // one, an entry stays a bare-href link — the documented fallback the
    // other tests render).
    write(
        &project_dir.join("ch1.qmd"),
        &format!(
            "---\ntitle: \"Chapter One\"\n---\n\n{}",
            chapter_source(
                "Chapter One",
                "fig-one",
                "A figure in chapter one",
                "Chapter one's own figure is @fig-one.",
            )
        ),
    );
    write(
        &project_dir.join("ch2.qmd"),
        &format!(
            "---\ntitle: \"Chapter Two\"\n---\n\n{}",
            chapter_source(
                "Chapter Two",
                "fig-two",
                "A figure in chapter two",
                "Chapter two references @fig-two only; @fig-one is cross-chapter (P5).",
            )
        ),
    );
    write(
        &project_dir.join("app-a.qmd"),
        &format!(
            "---\ntitle: \"Appendix Alpha\"\n---\n\n{}",
            chapter_source(
                "Appendix Alpha",
                "fig-app",
                "A figure in the appendix",
                "The appendix references @fig-app.",
            )
        ),
    );

    let ch1 = render_and_read(&project_dir, "ch1");

    // The sidebar exists and carries the book title.
    assert!(
        ch1.contains("id=\"quarto-sidebar\""),
        "the sidebar must render: {}",
        ch1
    );
    assert!(
        ch1.contains("sidebar-title"),
        "the sidebar title block must render: {}",
        ch1
    );
    assert!(
        ch1.contains(">Minibook</a>"),
        "the sidebar must show the book title: {}",
        ch1
    );

    // One link per chapter, the current page's marked active.
    assert!(
        ch1.contains("href=\"ch1.html\" class=\"sidebar-item-text sidebar-link active\""),
        "the current chapter's sidebar link must be active: {}",
        ch1
    );
    assert!(
        ch1.contains("href=\"ch2.html\" class=\"sidebar-item-text sidebar-link\""),
        "the other chapter's sidebar link must render non-active: {}",
        ch1
    );

    // Decorated labels: Q1's numberChapterHtmlNav spans, chapter 1
    // numeric and the appendix letter-scoped inside its section.
    assert!(
        ch1.contains("<span class=\"chapter-number\">1</span>\u{a0} <span class=\"chapter-title\">Chapter One</span>"),
        "chapter 1's sidebar label must be decorated '1 Chapter One': {}",
        ch1
    );
    assert!(
        ch1.contains("<span class=\"chapter-number\">A</span>\u{a0} <span class=\"chapter-title\">Appendix Alpha</span>"),
        "the appendix's sidebar label must be letter-decorated: {}",
        ch1
    );
    assert!(
        ch1.contains("href=\"app-a.html\"") && ch1.contains("Appendices"),
        "the appendix must appear under an Appendices section: {}",
        ch1
    );
}

/// P4 checklist: Q1's `book.scss` (shipped by `bookScssBundle()`) appears
/// in the rendered page's compiled CSS — the single rule that colors the
/// decorated sidebar chapter numbers, `.sidebar-item .chapter-number {
/// color: $body-color; }`, with `$body-color` resolved to a concrete
/// value by the Bootstrap compile.
#[test]
fn book_scss_rules_appear_in_compiled_theme_css() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    let ch1 = render_and_read(&project_dir, "ch1");

    // The page links the fingerprinted theme CSS...
    assert!(
        ch1.contains("quarto-theme-"),
        "ch1 must link its compiled theme CSS: {}",
        ch1
    );

    // ...and that compiled file — a book project publishes the theme as
    // `quarto/quarto-theme-<fp>.css` under the output dir's `site_libs` —
    // carries the book rule with `$body-color` resolved to a concrete
    // color declaration.
    let quarto_lib = project_dir.join("_book").join("site_libs").join("quarto");
    let mut found = false;
    let mut snippet = String::new();
    for entry in std::fs::read_dir(&quarto_lib).unwrap().flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "css")
            && let Ok(css) = std::fs::read_to_string(&p)
            && let Some(idx) = css.find(".sidebar-item .chapter-number")
        {
            found = true;
            let window_end = (idx + 200).min(css.len());
            snippet = css[idx..window_end].to_string();
        }
    }
    assert!(
        found,
        "the compiled theme CSS must carry the book.scss rule; looked in {}",
        quarto_lib.display()
    );
    assert!(
        snippet.contains("color:"),
        "the book rule must compile with $body-color resolved to a color declaration: {snippet}"
    );
}

/// A real (1×1 transparent) PNG, so every consumer of the file — the
/// resource copier, anything that sniffs bytes — sees a valid image.
const COVER_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x62, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// P4 checklist: the book's cover image renders on the index page, inside
/// the first `<section>` right after its header — Q1's net shape after its
/// DOM postprocessor moves the prepended `<p>` into place — but achieved
/// purely by AST insertion ahead of `SectionizeTransform`, with no
/// DOM-level fixup. The file itself must be copied into the output tree
/// (via the ordinary resource-collector, since the Image is now in the
/// AST), so the `src` resolves without any special-casing.
/// Every local stylesheet and script a chapter page links must exist on
/// disk, for a chapter at the book root and for one in a subfolder. The
/// shared assets live under `_book/site_libs/`, so a root page links
/// `site_libs/...` and a subfolder page `../site_libs/...`. Before the
/// fix the resume leg linked bare `quarto/...` paths, which do not exist,
/// and every book page loaded without CSS or JavaScript.
#[test]
fn chapter_pages_link_assets_that_exist_under_site_libs() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Asset Book"
  chapters:
    - index.qmd
    - part1/deep.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Welcome {.unnumbered}\n\nWelcome.\n",
    );
    write(
        &project_dir.join("part1").join("deep.qmd"),
        "# Deep\n\nA chapter in a subfolder.\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());

    for (stem, prefix) in [("index", "site_libs/"), ("deep", "../site_libs/")] {
        let page = outputs
            .iter()
            .find(|p| p.file_stem().is_some_and(|s| s == stem))
            .unwrap_or_else(|| panic!("no output for {stem}: {outputs:?}"));
        let html = std::fs::read_to_string(page).unwrap();
        let page_dir = page.parent().unwrap();

        let mut local_assets = Vec::new();
        for attr in ["href=\"", "src=\""] {
            for chunk in html.split(attr).skip(1) {
                // The path without its `?v=` cache-busting version (GH #1608).
                let url = chunk.split('"').next().unwrap().split('?').next().unwrap();
                let is_asset = url.ends_with(".css") || url.ends_with(".js");
                let is_remote = url.contains("://") || url.starts_with("//");
                if is_asset && !is_remote {
                    local_assets.push(url.to_string());
                }
            }
        }
        assert!(
            local_assets.iter().any(|u| u.contains("quarto-theme-")),
            "{stem}: expected a theme stylesheet link, got {local_assets:?}"
        );
        for url in &local_assets {
            assert!(
                url.starts_with(prefix),
                "{stem}: asset `{url}` must be linked under `{prefix}`"
            );
            assert!(
                page_dir.join(url).exists(),
                "{stem}: linked asset `{url}` does not exist on disk"
            );
        }
    }
}

#[test]
fn cover_image_renders_inside_preface_first_section() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    std::fs::write(project_dir.join("cover.png"), COVER_PNG).unwrap();
    // Q1's primary source: `book.cover-image` in `_quarto.yml`, with an
    // accessible-name override in `book.cover-image-alt`.
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Minibook"
  author: "Test Author"
  cover-image: cover.png
  cover-image-alt: "Book cover"
  chapters:
    - index.qmd
    - ch1.qmd
    - ch2.qmd
  appendices:
    - app-a.qmd
"#,
    );

    let index = render_and_read(&project_dir, "index");

    // The image is present, carrying Q1's classes, the config path as
    // src, and the book title as the img title.
    let img_pos = index
        .find("quarto-cover-image")
        .unwrap_or_else(|| panic!("the cover image must render on the index page: {index}"));
    let tag_start = index[..img_pos]
        .rfind("<img")
        .unwrap_or_else(|| panic!("quarto-cover-image must sit inside an <img> tag: {index}"));
    let tag_end = tag_start
        + index[tag_start..]
            .find('>')
            .unwrap_or_else(|| panic!("unterminated <img> tag: {index}"));
    let tag = &index[tag_start..=tag_end];
    assert!(
        tag.contains("src=\"cover.png\""),
        "the cover img must use the configured path as src: {tag}"
    );
    assert!(
        tag.contains("nolightbox"),
        "the cover img must carry Q1's nolightbox class: {tag}"
    );
    assert!(
        tag.contains("title=\"Minibook\""),
        "the cover img must carry the book title as its title attribute: {tag}"
    );
    // `cover-image-alt` is the img's alt text, as in Q1 (bd-ykjwiqcc,
    // GH #877 — it used to ship as `data-fig-alt`).
    assert!(
        tag.contains(" alt=\"Book cover\""),
        "the cover img must carry the configured alt text: {tag}"
    );
    assert!(
        !tag.contains("data-fig-alt"),
        "the alt text must not be parked in a data- attribute: {tag}"
    );

    // Placement: inside the first content <section>, after its header.
    let sec_start = index[..img_pos]
        .rfind("<section")
        .unwrap_or_else(|| panic!("the cover must sit inside a <section>: {index}"));
    assert!(
        index[sec_start..img_pos].contains("<h1"),
        "the cover must come after the section's header (Q1's post-fixup shape): {}",
        &index[sec_start..img_pos]
    );
    assert!(
        index[img_pos..].contains("</section>"),
        "the section holding the cover must close after it: {}",
        &index[img_pos..]
    );

    // And the file itself lands in the output tree so src="cover.png"
    // resolves from the rendered page.
    assert!(
        project_dir.join("_book").join("cover.png").exists(),
        "cover.png must be copied into the book output tree"
    );
}

/// P5 checklist: the cross-chapter `@ref` P4 pinned as an unresolved
/// indicator now resolves through the project-wide registry — the owning
/// chapter's scoped number and a working relative link into its output
/// file, no `quarto-unresolved-ref` marker left behind.
#[test]
fn cross_chapter_ref_renders_visible_unresolved_indicator() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    let ch2 = render_and_read(&project_dir, "ch2");

    // ch2 references ch1's `@fig-one`: ch1's scoped number (1.1) and a
    // page-relative link into ch1's actual output file.
    assert!(
        ch2.contains(">Figure\u{a0}1.1</a>"),
        "the cross-chapter ref must show ch1's scoped number 1.1: {}",
        ch2
    );
    assert!(
        ch2.contains("href=\"ch1.html#fig-one\""),
        "the cross-chapter ref must link into ch1's output file: {}",
        ch2
    );
    assert!(
        !ch2.contains("quarto-unresolved-ref"),
        "a registry-resolved ref must drop the unresolved marker class: {}",
        ch2
    );
}

/// P4 checklist item — **premise corrected empirically.** The item asked
/// to pin a silent drop of chapter `subtitle`/`date`/`abstract` "for
/// multi-file mode too", assuming P2's merge drop applied equally here.
/// It does not: multi-file HTML renders each chapter with its own front
/// matter, and q2's HTML title-block partial (template.rs) renders all
/// three fields whenever present — **matching Q1**, where a chapter's
/// front-matter subtitle/date/abstract flow into `format.metadata` and
/// render in the chapter page's title block (only `description` is
/// suppressed, via `kHideDescription`). P2's drop is a *merge* artifact —
/// non-first chapters' meta cannot survive the single-file merge — not a
/// render-mode rule. This test pins the real (Q1-faithful) behavior so a
/// future bd-ock6cyiy decision (per-chapter subtitle/date/abstract) starts
/// from the truth: multi-file mode already shows these fields; single-file
/// mode (P2's test) does not.
#[test]
fn chapter_front_matter_subtitle_date_abstract_render_on_chapter_pages() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    write(
        &project_dir.join("ch1.qmd"),
        "---\ntitle: \"Chapter One\"\nsubtitle: Chapter One Subtitle\ndate: 2021-02-02\nabstract: Chapter one abstract text.\n---\n\nChapter one's own figure is @fig-one.\n\n```{.python}\n#| label: fig-one\n#| fig-cap: A figure in chapter one\nx = 1\n```\n",
    );

    let ch1 = render_and_read(&project_dir, "ch1");

    assert!(
        ch1.contains("<p class=\"subtitle lead\">Chapter One Subtitle</p>"),
        "chapter front-matter subtitle renders in the title block: {ch1}"
    );
    assert!(
        ch1.contains("<p class=\"date\">February 2, 2021</p>"),
        "chapter front-matter date renders (normalized by normalize_dates): {ch1}"
    );
    assert!(
        ch1.contains("Chapter one abstract text"),
        "chapter front-matter abstract renders in the title block: {ch1}"
    );
}

/// P4 checklist regression pin: a non-book render — a default project,
/// where no seed map is ever installed (`book_render_items` stays
/// `None`) — shows exactly the pre-P4 output: no H1 number of any kind,
/// flat `Figure 1` caption and ref. The `format_crossref_number` unit
/// tests pin `None`-seed → old bytes at the transform level; this pins
/// the same contract end-to-end through the project pipeline, where a
/// leak would mean the book seed machinery reached a non-book render.
/// (Documenting/pinning — it passed before and after the seed work.)
#[test]
fn non_book_render_numbers_stay_flat() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        "project:\n  type: default\n",
    );
    write(
        &project_dir.join("doc.qmd"),
        &chapter_source(
            "Standalone Doc",
            "fig-solo",
            "A solo figure",
            "See @fig-solo.",
        ),
    );

    let html = render_and_read(&project_dir, "doc");

    assert!(
        !html.contains("header-section-number"),
        "non-book H1 must carry no section number: {}",
        html
    );
    assert!(
        !html.contains("data-number"),
        "non-book H1 must carry no data-number: {}",
        html
    );
    assert!(
        html.contains("Figure\u{a0}1: A solo figure"),
        "non-book caption must stay flat 1: {}",
        html
    );
    assert!(
        html.contains(">Figure\u{a0}1</a>"),
        "non-book ref must stay flat 1: {}",
        html
    );
}

// ---------------------------------------------------------------------------
// P5 — pass-3 project-wide crossref registry (pause / aggregate / resume).
// ---------------------------------------------------------------------------

/// P5 checklist: chapter 1 references `@fig-two` (defined in chapter 2)
/// and `@fig-app` (defined in the appendix) — both *forward* references
/// into later files. After the full pause/aggregate/resume render,
/// chapter 1's HTML carries the owning chapter's number and a working
/// relative link into each owning chapter's actual output file. Verified
/// by reading the rendered HTML from disk, per the end-to-end
/// verification rule.
#[test]
fn cross_chapter_forward_reference_resolves_with_number_and_link() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    write(
        &project_dir.join("ch1.qmd"),
        &chapter_source(
            "Chapter One",
            "fig-one",
            "A figure in chapter one",
            "Chapter one references forward to @fig-two and @fig-app; its own figure is @fig-one.",
        ),
    );

    let ch1 = render_and_read(&project_dir, "ch1");

    // Forward ref into chapter 2: the owning chapter's scoped number
    // (2.1) and a relative link into ch2's actual output file.
    assert!(
        ch1.contains("href=\"ch2.html#fig-two\""),
        "the forward ref into ch2 must link to ch2's file: {}",
        ch1
    );
    assert!(
        ch1.contains(">Figure\u{a0}2.1</a>"),
        "the forward ref into ch2 must show ch2's scoped number 2.1: {}",
        ch1
    );

    // Forward ref into the appendix: letter-scoped A.1, link into
    // app-a's output file.
    assert!(
        ch1.contains("href=\"app-a.html#fig-app\""),
        "the forward ref into the appendix must link to app-a's file: {}",
        ch1
    );
    assert!(
        ch1.contains(">Figure\u{a0}A.1</a>"),
        "the forward ref into the appendix must show A.1: {}",
        ch1
    );
}

/// P5 checklist: an id that exists in *no* chapter keeps the P4
/// unresolved placeholder — P5 is additive over P4's error handling, not
/// a replacement. (Documenting/pinning for the P5 change: passes against
/// P4 today; its job is to still pass once the registry transform
/// lands — the transform must only touch ids the registry knows.)
#[test]
fn unknown_ref_still_shows_unresolved_placeholder() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    write(
        &project_dir.join("ch1.qmd"),
        &chapter_source(
            "Chapter One",
            "fig-one",
            "A figure in chapter one",
            "Chapter one references @fig-nowhere, which no chapter defines.",
        ),
    );

    let ch1 = render_and_read(&project_dir, "ch1");

    assert!(
        ch1.contains("?fig-nowhere?"),
        "an id no chapter defines must keep the literal ?id? placeholder: {}",
        ch1
    );
    assert!(
        ch1.contains("quarto-unresolved-ref"),
        "an unknown id must keep the unresolved marker class: {}",
        ch1
    );
    assert!(
        ch1.contains("href=\"#fig-nowhere\""),
        "an unknown id keeps its dangling in-page anchor: {}",
        ch1
    );
}

/// P5 checklist: the pause/resume round-trip must not re-run engine
/// execution — the expensive part of rendering happens exactly once per
/// chapter. A `fixture-a` cell in each of ch1 and ch2, with the engine's
/// shared `received_inputs` handle counting every `execute` call across
/// the whole book render: exactly two (one per chapter). A second
/// execution pass (the failure mode the pause/resume shape invites)
/// would make it four.
#[test]
fn engine_executes_exactly_once_per_chapter_across_pause_resume() {
    use quarto_core::engine::{EngineRegistry, FixtureEngine};

    let engine = FixtureEngine::with_results("fixture-a", vec!["EXECUTED-ONCE-MARKER".to_string()]);
    let received = engine.received_inputs();
    let mut registry = EngineRegistry::new();
    registry.register(Arc::new(engine));

    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    // ch1 and ch2 each declare `engine: fixture-a` and carry one
    // executable cell; index/app-a execute nothing.
    write(
        &project_dir.join("ch1.qmd"),
        "---\nengine: fixture-a\n---\n\n# Chapter One\n\nBefore.\n\n```{fixture-a}\nonce\n```\n",
    );
    write(
        &project_dir.join("ch2.qmd"),
        "---\nengine: fixture-a\n---\n\n# Chapter Two\n\nBefore.\n\n```{fixture-a}\nonce\n```\n",
    );

    let options = RenderToFileOptions {
        engine_registry_override: Some(Arc::new(registry)),
        ..Default::default()
    };
    let outputs = render_book_with_options(&project_dir, options);
    let ch1 = read_output(&outputs, "ch1");
    let ch2 = read_output(&outputs, "ch2");

    // The spliced result feeds each chapter's page exactly once.
    assert!(
        ch1.contains("EXECUTED-ONCE-MARKER"),
        "ch1's executed result must appear: {}",
        ch1
    );
    assert!(
        ch2.contains("EXECUTED-ONCE-MARKER"),
        "ch2's executed result must appear: {}",
        ch2
    );

    // Exactly one execute() call per chapter across the whole book.
    let count = received.lock().unwrap().len();
    assert_eq!(
        count, 2,
        "each chapter's engine must run exactly once (got {count} calls)"
    );
}

/// P5 checklist: Navigation-phase output (the sidebar, generated before
/// the pause) is unaffected by the aggregation or the resumed
/// Finalization phase — the phase split must not leak Navigation work
/// across the boundary. (Documenting/pinning for the P5 change: passes
/// against P4 today; its job is to still pass once resume lands — a
/// finishing-stage range accidentally starting at Navigation would
/// regenerate or drop this markup.)
#[test]
fn navigation_phase_output_survives_cross_chapter_resolution() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write_minibook(&project_dir);
    // Front-matter titles so the sidebar labels are decorated.
    for (file, title, fig, cap) in [
        (
            "ch1.qmd",
            "Chapter One",
            "fig-one",
            "A figure in chapter one",
        ),
        (
            "ch2.qmd",
            "Chapter Two",
            "fig-two",
            "A figure in chapter two",
        ),
    ] {
        write(
            &project_dir.join(file),
            &format!(
                "---\ntitle: \"{title}\"\n---\n\n{}",
                chapter_source(title, fig, cap, &format!("See @{fig}."))
            ),
        );
    }

    let ch1 = render_and_read(&project_dir, "ch1");
    let ch2 = render_and_read(&project_dir, "ch2");

    for (stem, html) in [("ch1", &ch1), ("ch2", &ch2)] {
        assert!(
            html.contains("id=\"quarto-sidebar\""),
            "{stem}: the sidebar must survive the render: {html}"
        );
        assert!(
            html.contains("<span class=\"chapter-number\">"),
            "{stem}: decorated sidebar labels must survive: {html}"
        );
    }
    assert!(
        ch1.contains("href=\"ch1.html\" class=\"sidebar-item-text sidebar-link active\""),
        "ch1: the active-page state must survive: {ch1}"
    );
    assert!(
        ch2.contains("href=\"ch2.html\" class=\"sidebar-item-text sidebar-link active\""),
        "ch2: the active-page state must survive: {ch2}"
    );
}

/// P5 checklist: a non-book render never populates
/// `cross_chapter_crossref_registry`, and the registry transform is a
/// true no-op there — every crossref anchor on the page keeps exactly
/// its pre-P5 shape. This is the guard that makes registering
/// `CrossChapterCrossrefResolveTransform` in the *shared*
/// `build_transform_pipeline` safe. (Documenting/pinning for the P5
/// change: passes against P4 today; the pins are the complete set of
/// xref markup on the page, so any registry leak shows up as a pin
/// miss.)
#[test]
fn non_book_render_is_byte_identical_without_the_registry() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        "project:\n  type: default\n",
    );
    write(
        &project_dir.join("doc.qmd"),
        &chapter_source(
            "Standalone Doc",
            "fig-solo",
            "A solo figure",
            "See @fig-solo.",
        ),
    );

    let html = render_and_read(&project_dir, "doc");

    // The complete xref markup on the page, pinned exactly: flat
    // numbering, in-page anchor, no unresolved marker, no registry-side
    // link rewriting.
    assert!(
        html.contains("<a href=\"#fig-solo\" class=\"quarto-xref\">Figure\u{a0}1</a>"),
        "the ref anchor must keep its exact pre-P5 shape: {}",
        html
    );
    assert!(
        html.contains("Figure\u{a0}1: A solo figure"),
        "the caption must keep its exact pre-P5 shape: {}",
        html
    );
    assert!(
        !html.contains("quarto-unresolved-ref"),
        "a same-chapter ref must not be marked unresolved: {}",
        html
    );
}

/// A book's references page is the chapter's own title over the `#refs`
/// div, as in Quarto 1: no appendix container and no second "References"
/// heading (the late bibliography pass of GH #1221 is for single
/// documents). The list carries the style's hanging indent, and a DOI is
/// a link.
#[test]
fn references_page_has_one_heading_a_hanging_indent_and_linked_dois() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Refs Book"
  chapters:
    - index.qmd
    - references.qmd

bibliography: refs.bib
"#,
    );
    write(
        &project_dir.join("refs.bib"),
        r#"@article{knuth84,
  author = {Knuth, Donald E.},
  title = {Literate Programming},
  journal = {The Computer Journal},
  year = {1984},
  volume = {27},
  number = {2},
  pages = {97--111},
  doi = {10.1093/comjnl/27.2.97}
}
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nSee @knuth84.\n",
    );
    write(
        &project_dir.join("references.qmd"),
        "# References {.unnumbered}\n\n::: {#refs}\n:::\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let references = read_output(&outputs, "references");

    assert!(
        !references.contains("quarto-appendix") && !references.contains("quarto-bibliography"),
        "a book page gets no appendix container: {references}"
    );
    assert!(
        !references.contains("quarto-appendix-heading") && !references.contains("<h2"),
        "the chapter title is the only References heading: {references}"
    );
    assert!(
        references.contains("class=\"references csl-bib-body hanging-indent\""),
        "{references}"
    );
    assert!(
        references.contains(
            "97–111. <a href=\"https://doi.org/10.1093/comjnl/27.2.97\">https://doi.org/10.1093/comjnl/27.2.97</a>."
        ),
        "the DOI is a link, with the delimiter's space before it: {references}"
    );
}

/// An HTML book page has a table of contents by default (Quarto 1's book
/// default). A chapter with no headings keeps the margin column its
/// neighbours use for theirs, so the text column does not move as the
/// reader pages through the book. Quarto 1 does the same: no
/// `fullcontent` on `<body>`.
#[test]
fn chapter_without_headings_keeps_the_margin_column() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Margin Book"
  chapters:
    - index.qmd
    - sections.qmd
    - flat.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nHello.\n",
    );
    write(
        &project_dir.join("sections.qmd"),
        "# Sections\n\n## One\n\nText.\n\n## Two\n\nText.\n",
    );
    write(&project_dir.join("flat.qmd"), "# Flat\n\nOnly text.\n");
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());

    let body_class = |stem: &str| {
        let html = read_output(&outputs, stem);
        let start = html.find("<body class=\"").expect("body class") + "<body class=\"".len();
        let end = start + html[start..].find('"').unwrap();
        html[start..end].to_string()
    };
    let sections = body_class("sections");
    let flat = body_class("flat");
    assert!(!sections.contains("fullcontent"), "{sections}");
    assert!(
        read_output(&outputs, "sections").contains("id=\"TOC\""),
        "an HTML book page has a table of contents by default"
    );
    assert!(
        !flat.contains("fullcontent"),
        "a chapter with no headings must not widen: {flat}"
    );
    assert_eq!(sections, flat, "both chapters share one page shell");
}

/// A book with a navbar shows its repository, download and share tools in
/// the navbar's tools slot, and the sidebar shows none, as in Quarto 1.
#[test]
fn book_with_a_navbar_shows_its_tools_in_the_navbar() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Navbar Book"
  repo-url: https://github.com/example/navbar-book
  downloads: [epub]
  sharing: [twitter, facebook]
  navbar:
    left:
      - text: Home
        href: index.qmd
  chapters:
    - index.qmd
    - part/deep.qmd
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nHello.\n",
    );
    write(
        &project_dir.join("part").join("deep.qmd"),
        "# Deep\n\nText.\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let index = read_output(&outputs, "index");
    let deep = read_output(&outputs, "deep");

    let at = |html: &str, needle: &str| {
        html.find(needle)
            .unwrap_or_else(|| panic!("`{needle}` not found in: {html}"))
    };
    let slot = at(&index, "<div class=\"quarto-navbar-tools tools-wide\">");
    let repo = at(
        &index,
        "href=\"https://github.com/example/navbar-book\" title=\"Source Code\"",
    );
    let download = at(&index, "href=\"Navbar-Book.epub\" title=\"Download ePub\"");
    let share = at(&index, "title=\"Share\"");
    assert!(
        slot < repo && repo < download && download < share,
        "Quarto 1's tool order, inside the navbar slot"
    );
    assert!(
        index.contains(
            "<a class=\"dropdown-item quarto-navbar-tools-item\" \
             href=\"https://twitter.com/intent/tweet?url=|url|\""
        ),
        "{index}"
    );
    assert!(
        !index.contains("sidebar-tools-main tools-wide"),
        "the tools are not repeated in the sidebar: {index}"
    );
    // From a subfolder the download link climbs to the book root.
    at(
        &deep,
        "href=\"../Navbar-Book.epub\" title=\"Download ePub\"",
    );
}

/// The prev/next strip follows `<main>` as its own child of
/// `#quarto-content`, as in Quarto 1. The page grid then puts it in the
/// row under the content, so on a short page it sits at the bottom of the
/// text column. A table of contents entry repeats its section's number.
#[test]
fn page_navigation_follows_main_and_toc_entries_are_numbered() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Layout Book"
  chapters:
    - index.qmd
    - one.qmd

toc: true
"#,
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nHello.\n",
    );
    write(
        &project_dir.join("one.qmd"),
        "# One\n\n## First\n\nText.\n\n## Second {.unnumbered}\n\nText.\n\n## Third\n\nText.\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let one = read_output(&outputs, "one");

    let main_end = one.find("</main>").expect("main closes");
    let nav = one
        .find("<nav class=\"page-navigation\"")
        .expect("page navigation");
    let content_end = main_end + one[main_end..].find("</div>").expect("content closes");
    assert!(
        main_end < nav && nav < content_end,
        "the strip is the next child of #quarto-content after main: {one}"
    );

    let toc = &one[one.find("id=\"TOC\"").expect("toc")..];
    let toc = &toc[..toc.find("</nav>").unwrap()];
    assert!(
        toc.contains("<span class=\"header-section-number\">1.1</span> First"),
        "{toc}"
    );
    assert!(
        toc.contains("<span class=\"header-section-number\">1.2</span> Third"),
        "{toc}"
    );
    assert_eq!(
        toc.matches("header-section-number").count(),
        2,
        "the unnumbered section's entry has no number: {toc}"
    );
}

/// Citations read as they do in Quarto 1 (Pandoc's citeproc): an
/// author-in-text cite links only its year, a page in the brackets is a
/// locator the style formats, a prefix and a suffix stay outside the
/// link, `[-@key]` drops the author, and American English puts the
/// period inside a title's closing quote.
#[test]
fn citations_link_format_locators_and_punctuate_as_pandoc_does() {
    let temp = TempDir::new().unwrap();
    let project_dir = canonical(temp.path());
    write(
        &project_dir.join("_quarto.yml"),
        r#"project:
  type: book

book:
  title: "Cite Book"
  chapters:
    - index.qmd
    - references.qmd

bibliography: refs.bib
"#,
    );
    write(
        &project_dir.join("refs.bib"),
        "@article{knuth84, author={Knuth, Donald E.}, title={Literate Programming}, \
         journal={The Computer Journal}, volume={27}, year={1984}}\n",
    );
    write(
        &project_dir.join("index.qmd"),
        "# Preface {.unnumbered}\n\nA @knuth84 end.\n\nB [@knuth84, p. 33] end.\n\n\
         C [see @knuth84, pp. 97-99, and elsewhere] end.\n\nD [-@knuth84] end.\n\n\
         E [@knuth84, sec. 3.1] end.\n\nF @knuth84 [emphasis added] end.\n",
    );
    write(
        &project_dir.join("references.qmd"),
        "# References {.unnumbered}\n\n::: {#refs}\n:::\n",
    );
    let outputs = render_book_with_options(&project_dir, RenderToFileOptions::default());
    let index = read_output(&outputs, "index");
    let link = "<a href=\"references.html#ref-knuth84\" role=\"doc-biblioref\">";
    for expected in [
        format!(
            "A <span class=\"citation\" data-cites=\"knuth84\">Knuth ({link}1984</a>)</span> end."
        ),
        format!("({link}Knuth 1984, 33</a>)"),
        format!("(see {link}Knuth 1984, 97–99</a>, and elsewhere)"),
        format!("D <span class=\"citation\" data-cites=\"knuth84\">({link}1984</a>)</span> end."),
        format!("({link}Knuth 1984, sec. 3.1</a>)"),
        format!("Knuth ({link}1984</a>, emphasis added)"),
    ] {
        assert!(index.contains(&expected), "missing {expected} in {index}");
    }

    let references = read_output(&outputs, "references");
    assert!(
        references.contains("“Literate Programming.”"),
        "the period sits inside the closing quote: {references}"
    );
}
