//! `cargo xtask capture-pandoc-recordings` — dev-only capture of the exact
//! inputs of real native pandoc runs (pandoc.wasm epic, phase R0).
//!
//! Builds `q2`, renders every fixture in [`FIXTURES`] to every format in
//! [`FORMATS`] with `QUARTO_PANDOC` pointed at `scripts/pandoc-capture.sh`
//! (which logs argv, env, the input JSON, the share tree and every file the
//! argv names, then execs the real pandoc), and normalizes each raw capture
//! into a committed recording with `quarto-pandoc-recording`. Unix only (the
//! wrapper is a POSIX shell script). Never invoked from `cargo xtask verify`
//! or CI.
//!
//! Recordings land in `crates/quarto-core/tests/fixtures/pandoc-recordings/recordings/`;
//! consumers (R1, R4, R5, H0, H1, H3) all read that directory.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::switch_task::current_worktree_root;
use quarto_pandoc_recording::{corpus, rewrite};

/// Fixed so captures are reproducible; the production host pins it at click time.
pub const SOURCE_DATE_EPOCH: &str = "1700000000";

const FIXTURES_ROOT: &str = "crates/quarto-core/tests/fixtures";
const RECORDINGS_DIR: &str = "crates/quarto-core/tests/fixtures/pandoc-recordings/recordings";
const CONSTANTS: &str = "resources/pandoc-wasm.json";

/// Every format a recording can be captured in. A fixture lists the subset it
/// records in [`Fixture::formats`]. `pdf` shares `latex`'s pandoc leg and has
/// no recording of its own.
pub const FORMATS: &[&str] = &[
    "docx", "pptx", "epub", "typst", "latex", "beamer", "gfm", "odt",
];

/// The formats of the baseline fixtures (plans 00 and 04a). Adding `gfm` and
/// `odt` to them would re-capture the baseline.
pub const BASELINE_FORMATS: &[&str] = &["docx", "pptx", "epub", "typst", "latex", "beamer"];

/// Whether a recording's input came from q2 as rendered, or was edited by hand
/// to reach Lua that Rust pre-empts (QPR plan 4b, "Fixture classes").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Q2Reachable,
    Synthetic,
}

impl Class {
    pub fn as_str(self) -> &'static str {
        match self {
            Class::Q2Reachable => "q2-reachable",
            Class::Synthetic => "synthetic",
        }
    }
}

/// A fixture: a recording name, the directory (relative to
/// `crates/quarto-core/tests/fixtures`) its files live under, its `.qmd`, and
/// the resources it references. Layout under that directory is preserved.
pub struct Fixture {
    pub name: &'static str,
    pub root: &'static str,
    pub qmd: &'static str,
    pub resources: &'static [&'static str],
    /// The formats this fixture is captured in (a subset of [`FORMATS`]).
    pub formats: &'static [&'static str],
    /// A project render (`q2 render --to X` in the staged root); `qmd` names
    /// the project's index.
    pub project: bool,
    /// The fixture exercises HTML that the filters hand to `q2 call
    /// inline-css`: the recording pins a stand-in for the q2 binary.
    pub cli_stub: bool,
    /// Appended to the `--to` value (`+without`, a format modifier that never
    /// reaches pandoc).
    pub modifier: &'static str,
}

const FIX: Fixture = Fixture {
    name: "",
    root: "",
    qmd: "",
    resources: &[],
    formats: BASELINE_FORMATS,
    project: false,
    cli_stub: false,
    modifier: "",
};

/// A recording whose pandoc input was edited after the capture: native pandoc
/// runs the edited input at the baseline tree, so the reference is still frozen.
pub struct Synthetic {
    pub fixture: Fixture,
    pub edit: fn(&mut serde_json::Value) -> Result<()>,
}

const EVERY_FORMAT: &[&str] = FORMATS;
const TEX: &[&str] = &["latex", "beamer"];
const PRINT: &[&str] = &["docx", "typst", "latex"];
const BOOK: &[&str] = &["epub", "typst", "latex"];
const Q1_SMOKE: &str = "../../../quarto/tests/smoke-all/tex/q1";

pub const FIXTURES: &[Fixture] = &[
    Fixture {
        name: "callouts",
        root: "pandoc-goldens",
        qmd: "callouts.qmd",
        resources: &[],
        ..FIX
    },
    Fixture {
        name: "crossrefs",
        root: "pandoc-goldens",
        qmd: "crossrefs/all-docx.qmd",
        resources: &["crossrefs/img/thinker.jpg"],
        ..FIX
    },
    Fixture {
        name: "citations",
        root: "pandoc-recordings/sources/citations",
        qmd: "citations.qmd",
        resources: &["refs.bib"],
        ..FIX
    },
    Fixture {
        name: "tables",
        root: "pandoc-recordings/sources/tables",
        qmd: "tables.qmd",
        resources: &[],
        ..FIX
    },
    Fixture {
        name: "shortcodes",
        root: "pandoc-recordings/sources/shortcodes",
        qmd: "shortcodes.qmd",
        resources: &[],
        ..FIX
    },
    Fixture {
        name: "images",
        root: "pandoc-recordings/sources/images",
        qmd: "images.qmd",
        resources: &["img/square.png"],
        ..FIX
    },
    Fixture {
        name: "floats",
        root: "pandoc-recordings/sources/floats",
        qmd: "floats.qmd",
        resources: &["img/square.png"],
        formats: EVERY_FORMAT,
        ..FIX
    },
    Fixture {
        name: "features",
        root: "pandoc-recordings/sources/features",
        qmd: "features.qmd",
        resources: &["img/square.png"],
        formats: EVERY_FORMAT,
        ..FIX
    },
    Fixture {
        name: "callout-table",
        root: "pandoc-recordings/sources/callout-table",
        qmd: "callout-table.qmd",
        resources: &["img/square.png"],
        formats: &["docx", "odt", "gfm"],
        ..FIX
    },
    Fixture {
        name: "annotations",
        root: "pandoc-recordings/sources/annotations",
        qmd: "annotations.qmd",
        formats: EVERY_FORMAT,
        ..FIX
    },
    Fixture {
        name: "doubled-brace",
        root: "pandoc-recordings/sources/doubled-brace",
        qmd: "doubled-brace.qmd",
        formats: &["docx", "typst", "gfm"],
        ..FIX
    },
    Fixture {
        name: "draft-epub",
        root: "pandoc-recordings/sources/draft-epub",
        qmd: "draft-epub.qmd",
        formats: &["epub"],
        ..FIX
    },
    Fixture {
        name: "book",
        root: "pandoc-recordings/sources/book",
        qmd: "index.qmd",
        resources: &[
            "_quarto.yml",
            "chapters/one.qmd",
            "chapters/deep/two.qmd",
            "chapters/deep/inner.png",
            "chapters/app.qmd",
            "img/square.png",
        ],
        formats: BOOK,
        project: true,
        ..FIX
    },
    Fixture {
        name: "margin-table",
        root: "pandoc-recordings/sources/margin-table",
        qmd: "margin-table.qmd",
        formats: PRINT,
        ..FIX
    },
    Fixture {
        name: "alt-caption",
        root: "pandoc-recordings/sources/alt-caption",
        qmd: "alt-caption.qmd",
        resources: &["img/square.png"],
        formats: PRINT,
        ..FIX
    },
    Fixture {
        name: "numbered-callouts",
        root: "pandoc-recordings/sources/numbered-callouts",
        qmd: "numbered-callouts.qmd",
        formats: &["latex"],
        ..FIX
    },
    Fixture {
        name: "numbered-callouts-fr",
        root: "pandoc-recordings/sources/numbered-callouts-fr",
        qmd: "numbered-callouts-fr.qmd",
        formats: &["latex"],
        ..FIX
    },
    Fixture {
        name: "typst-footer",
        root: "pandoc-recordings/sources/typst-footer",
        qmd: "typst-footer.qmd",
        formats: &["typst"],
        ..FIX
    },
    Fixture {
        name: "authors",
        root: "pandoc-recordings/sources/authors",
        qmd: "authors.qmd",
        formats: TEX,
        ..FIX
    },
    Fixture {
        name: "smart",
        root: "pandoc-recordings/sources/smart",
        qmd: "smart.qmd",
        formats: TEX,
        ..FIX
    },
    Fixture {
        name: "modifier",
        root: "pandoc-recordings/sources/smart",
        qmd: "smart.qmd",
        formats: &["beamer"],
        modifier: "+without",
        ..FIX
    },
    Fixture {
        name: "includes",
        root: "pandoc-recordings/sources/includes",
        qmd: "includes.qmd",
        formats: TEX,
        ..FIX
    },
    Fixture {
        name: "highlight-named",
        root: "pandoc-recordings/sources/highlight-named",
        qmd: "highlight-named.qmd",
        formats: &["latex"],
        ..FIX
    },
    Fixture {
        name: "highlight-none",
        root: "pandoc-recordings/sources/highlight-none",
        qmd: "highlight-none.qmd",
        formats: &["latex"],
        ..FIX
    },
    Fixture {
        name: "toc-docx",
        root: "pandoc-recordings/sources/toc-docx",
        qmd: "toc-docx.qmd",
        formats: &["docx"],
        ..FIX
    },
    Fixture {
        name: "css-epub",
        root: "pandoc-recordings/sources/css-epub",
        qmd: "css-epub.qmd",
        resources: &["style.css"],
        formats: &["epub"],
        ..FIX
    },
    Fixture {
        name: "raw-html-typst",
        root: "pandoc-recordings/sources/raw-html-typst",
        qmd: "raw-html-typst.qmd",
        formats: &["typst"],
        cli_stub: true,
        ..FIX
    },
    Fixture {
        name: "margin-cites",
        root: "pandoc-recordings/sources/margin-cites",
        qmd: "margin-cites.qmd",
        resources: &["refs.bib"],
        formats: &["typst", "latex", "beamer"],
        ..FIX
    },
    Fixture {
        name: "q1-code-annotations",
        root: Q1_SMOKE,
        qmd: "2023/01/03/code-annote-latex.qmd",
        formats: &["latex"],
        ..FIX
    },
    Fixture {
        name: "q1-margin-citations",
        root: Q1_SMOKE,
        qmd: "article-layout/margin-citations/citation-margin-citeproc.qmd",
        resources: &["article-layout/margin-citations/borges-refs.bib"],
        formats: TEX,
        ..FIX
    },
];

const SYNTHETIC_BASE: Fixture = Fixture {
    name: "",
    root: "pandoc-recordings/sources/synthetic-base",
    qmd: "synthetic-base.qmd",
    resources: &[],
    formats: &["docx", "typst"],
    project: false,
    cli_stub: false,
    modifier: "",
};

/// Recordings whose input is edited by hand: the Lua they reach is pre-empted
/// by Rust, so no `.qmd` produces its shape.
pub const SYNTHETIC: &[Synthetic] = &[
    Synthetic {
        fixture: Fixture {
            name: "synthetic-contents-shortcode",
            ..SYNTHETIC_BASE
        },
        edit: add_contents_shortcode,
    },
    Synthetic {
        fixture: Fixture {
            name: "synthetic-combined-hidden",
            ..SYNTHETIC_BASE
        },
        edit: add_content_hidden_span,
    },
];

fn blocks(doc: &mut serde_json::Value) -> Result<&mut Vec<serde_json::Value>> {
    doc["blocks"]
        .as_array_mut()
        .context("pandoc JSON has no blocks")
}

/// A target span and a `quarto-internal` `contents` shortcode that moves it.
fn add_contents_shortcode(doc: &mut serde_json::Value) -> Result<()> {
    use serde_json::json;
    let payload = json!({"type": "contents-shortcode", "payload": {"id": "moved-target"}});
    let blocks = blocks(doc)?;
    blocks.push(json!({"t": "Para", "c": [{"t": "Span", "c": [
        ["moved-target", [], []],
        [{"t": "Str", "c": "MOVED-CONTENT"}]
    ]}]}));
    blocks.push(json!({"t": "Para", "c": [{"t": "Str", "c": "Between."}]}));
    blocks.push(json!({"t": "Para", "c": [
        {"t": "RawInline", "c": ["quarto-internal", payload.to_string()]}
    ]}));
    Ok(())
}

/// A `content-hidden` span that is hidden in docx and typst.
fn add_content_hidden_span(doc: &mut serde_json::Value) -> Result<()> {
    use serde_json::json;
    let blocks = blocks(doc)?;
    for format in ["docx", "typst"] {
        blocks.push(json!({"t": "Para", "c": [
            {"t": "Str", "c": "Kept."},
            {"t": "Space"},
            {"t": "Span", "c": [
                ["", ["content-hidden"], [["when-format", format]]],
                [{"t": "Str", "c": "HIDDEN-SPAN"}]
            ]}
        ]}));
    }
    Ok(())
}

/// The manifest rows of every fixture's recording present under `set_root`.
pub fn corpus_rows(set_root: &Path) -> Result<Vec<corpus::Row>> {
    let all = FIXTURES
        .iter()
        .map(|f| (f, Class::Q2Reachable))
        .chain(SYNTHETIC.iter().map(|s| (&s.fixture, Class::Synthetic)));
    let mut rows = Vec::new();
    for (fixture, class) in all {
        for format in fixture.formats {
            let recording = recording_name(fixture, format);
            let meta_path = set_root.join(&recording).join("meta.json");
            if !meta_path.is_file() {
                continue;
            }
            let meta: rewrite::Meta = serde_json::from_slice(&std::fs::read(meta_path)?)?;
            rows.push(corpus::Row {
                class: class.as_str().to_string(),
                fixture: fixture.name.to_string(),
                format: format.to_string(),
                recording,
                share_tree: meta.share_tree,
            });
        }
    }
    Ok(rows)
}

pub fn recording_name(fixture: &Fixture, format: &str) -> String {
    format!("{}-{format}", fixture.name)
}

/// The pandoc version pinned by `resources/pandoc-wasm.json`'s `version`.
pub(crate) fn pinned_version(worktree_root: &Path) -> Result<String> {
    let text = std::fs::read_to_string(worktree_root.join(CONSTANTS))?;
    let json: serde_json::Value = serde_json::from_str(&text)?;
    json["version"]
        .as_str()
        .map(str::to_string)
        .context("resources/pandoc-wasm.json has no string `version`")
}

pub(crate) fn check_pandoc(pinned: &str) -> Result<PathBuf> {
    let out = Command::new("pandoc").arg("--version").output().context(
        "could not run `pandoc --version`; capture needs the pinned native pandoc on PATH",
    )?;
    let first = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    if first.trim() != format!("pandoc {pinned}") {
        bail!("found `{first}`, but recordings are captured with exactly pandoc {pinned}");
    }
    let path = std::env::var_os("PATH")
        .and_then(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join("pandoc"))
                .find(|c| c.is_file())
        })
        .context("pandoc not found on PATH")?;
    Ok(path)
}

fn stage(fixture: &Fixture, work: &Path) -> Result<PathBuf> {
    let src_root = Path::new(FIXTURES_ROOT).join(fixture.root);
    for rel in std::iter::once(&fixture.qmd).chain(fixture.resources.iter()) {
        let dst = work.join(rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src_root.join(rel), &dst)
            .with_context(|| format!("staging {rel} for {}", fixture.name))?;
        // A constant mtime: q2 records it as `listing-item.date-modified`, so
        // the checkout time would otherwise differ on every capture.
        std::fs::File::options()
            .write(true)
            .open(&dst)?
            .set_modified(
                std::time::UNIX_EPOCH
                    + std::time::Duration::from_secs(SOURCE_DATE_EPOCH.parse::<u64>()?),
            )?;
    }
    Ok(work.join(fixture.qmd))
}

pub fn run(out_dir: Option<PathBuf>, only: Option<String>) -> Result<()> {
    // Runtime guard, not #[cfg]: keeps the helpers (and their portable
    // unit tests) compiled and used on every platform.
    if !cfg!(unix) {
        bail!(
            "capture-pandoc-recordings is Unix-only (the capture wrapper is a POSIX shell script)"
        );
    }
    let root = current_worktree_root()?;
    std::env::set_current_dir(&root)?;
    let pandoc = check_pandoc(&pinned_version(&root)?)?;

    let status = Command::new("cargo")
        .args(["build", "--bin", "q2"])
        .status()?;
    if !status.success() {
        bail!("cargo build --bin q2 failed");
    }
    let q2 = root.join("target/debug/q2");
    let wrapper = root.join("scripts/pandoc-capture.sh");
    let recordings = match out_dir {
        Some(dir) => std::path::absolute(dir)?,
        None => root.join(RECORDINGS_DIR),
    };
    let selected = |f: &Fixture| only.as_deref().is_none_or(|o| o == f.name);
    let all: Vec<(&Fixture, Option<&Synthetic>)> = FIXTURES
        .iter()
        .map(|f| (f, None))
        .chain(SYNTHETIC.iter().map(|s| (&s.fixture, Some(s))))
        .collect();
    if let Some(name) = &only
        && !all.iter().any(|(f, _)| f.name == name)
    {
        bail!("--only {name}: no such fixture");
    }

    let scratch = tempfile::tempdir()?;
    for (fixture, synthetic) in all.into_iter().filter(|(f, _)| selected(f)) {
        for format in fixture.formats {
            let name = recording_name(fixture, format);
            println!("Capturing {name}");
            let work = scratch.path().join("docs").join(&name);
            let qmd = stage(fixture, &work)?;
            let cap = scratch.path().join("cap").join(&name);
            let mut render = Command::new(&q2);
            render.arg("render");
            if fixture.project {
                render.current_dir(&work);
            } else {
                render
                    .current_dir(qmd.parent().expect("staged qmd has a parent"))
                    .arg(qmd.file_name().expect("file name"));
            }
            let status = render
                .args(["--to", &format!("{format}{}", fixture.modifier)])
                .env("QUARTO_PANDOC", &wrapper)
                .env("PANDOC_CAPTURE_DIR", &cap)
                .env("PANDOC_CAPTURE_REAL", &pandoc)
                .env("SOURCE_DATE_EPOCH", SOURCE_DATE_EPOCH)
                .status()
                .with_context(|| format!("spawning q2 render for {name}"))?;
            if !status.success() {
                // The recording is the pandoc leg. A later failure (the TeX
                // compile of a PDF target) leaves a complete capture.
                let pandoc_ok = std::fs::read_to_string(cap.join("run-1/status.txt"))
                    .is_ok_and(|s| s.trim() == "0");
                if !pandoc_ok {
                    bail!("`q2 render {} --to {format}` failed", fixture.qmd);
                }
                eprintln!("warning: {name}: q2 failed after pandoc succeeded; recorded anyway");
            }
            if cap.join("run-2").exists() {
                bail!("{name}: more than one pandoc run; a recording holds one");
            }
            rewrite::rewrite_run(&cap.join("run-1"), &recordings, &name, Some(&pandoc))
                .with_context(|| format!("rewriting {name}"))?;
            if fixture.cli_stub {
                rewrite::pin_cli_stub(&recordings, &name, &pandoc)?;
            }
            if let Some(synthetic) = synthetic {
                rewrite::edit_input(&recordings, &name, &pandoc, synthetic.edit)
                    .with_context(|| format!("editing {name}"))?;
            }
        }
    }
    corpus::write(&recordings, &corpus_rows(&recordings)?)?;
    println!("Wrote recordings to {}", recordings.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fixture_file_exists() {
        let root = current_worktree_root().expect("worktree root");
        for fixture in FIXTURES {
            let base = root.join(FIXTURES_ROOT).join(fixture.root);
            for rel in std::iter::once(&fixture.qmd).chain(fixture.resources.iter()) {
                assert!(base.join(rel).exists(), "{} missing {rel}", fixture.name);
            }
        }
    }

    #[test]
    fn recording_names_are_unique() {
        let mut names: Vec<_> = FIXTURES
            .iter()
            .flat_map(|f| f.formats.iter().map(move |fmt| recording_name(f, fmt)))
            .collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n);
    }

    #[test]
    fn fixture_formats_are_known_formats() {
        for fixture in FIXTURES {
            for fmt in fixture.formats {
                assert!(
                    FORMATS.contains(fmt),
                    "{}: unknown format {fmt}",
                    fixture.name
                );
            }
        }
    }

    /// Like the goldens capture, this is a dev command: nothing automated runs it.
    #[test]
    fn verify_does_not_invoke_the_capture() {
        let verify = include_str!("verify.rs");
        assert!(!verify.contains("capture_pandoc_recordings"));
    }

    /// Per-format recording counts of the corpus (decision 109). A smaller but
    /// internally consistent corpus, which would silently move `corpus_id`,
    /// fails here.
    const FLOORS: &[(&str, usize)] = &[
        ("docx", 16),
        ("pptx", 9),
        ("epub", 12),
        ("typst", 18),
        ("latex", 22),
        ("beamer", 15),
        ("gfm", 5),
        ("odt", 4),
    ];

    fn recordings_root() -> PathBuf {
        current_worktree_root()
            .expect("worktree root")
            .join(RECORDINGS_DIR)
    }

    /// Every format of [`FORMATS`] and of any fixture has a row, and no format
    /// is below its floor.
    fn check_floor(rows: &[corpus::Row]) -> Result<(), String> {
        let named = FORMATS
            .iter()
            .chain(FIXTURES.iter().flat_map(|f| f.formats))
            .chain(SYNTHETIC.iter().flat_map(|s| s.fixture.formats));
        for format in named {
            if !FLOORS.iter().any(|(f, _)| f == format) {
                return Err(format!("{format}: no floor row"));
            }
        }
        for (format, floor) in FLOORS {
            let have = rows.iter().filter(|r| r.format == *format).count();
            if have < *floor {
                return Err(format!("{format}: {have} recordings, floor {floor}"));
            }
        }
        Ok(())
    }

    #[test]
    fn corpus_meets_its_floor() {
        let rows = corpus::read(&recordings_root()).unwrap();
        check_floor(&rows).unwrap();
    }

    #[test]
    fn dropping_one_recording_of_any_format_fails_the_floor() {
        let rows = corpus::read(&recordings_root()).unwrap();
        for (format, floor) in FLOORS {
            assert_eq!(
                rows.iter().filter(|r| r.format == *format).count(),
                *floor,
                "{format}: the floor is the built count; raise it with the corpus"
            );
            let mut smaller = rows.clone();
            let i = smaller.iter().position(|r| r.format == *format).unwrap();
            smaller.remove(i);
            assert_ne!(corpus::corpus_id(&smaller), corpus::corpus_id(&rows));
            assert!(check_floor(&smaller).is_err(), "{format}");
        }
    }

    /// The committed manifest lists the committed recordings, all captured
    /// against one share tree (the baseline).
    #[test]
    fn corpus_manifest_matches_the_recordings() {
        let root = recordings_root();
        let rows = corpus::read(&root).unwrap();
        let mut expected = corpus_rows(&root).unwrap();
        expected.sort_by(|a, b| a.recording.cmp(&b.recording));
        assert_eq!(rows, expected);
        let on_disk = rewrite::list_recordings(&root).unwrap();
        assert_eq!(rows.len(), on_disk.len(), "a recording has no fixture");
        let mut trees: Vec<_> = rows.iter().map(|r| r.share_tree.as_str()).collect();
        trees.sort_unstable();
        trees.dedup();
        assert_eq!(trees, ["266a70096c3b7ca1"]);
    }
}
