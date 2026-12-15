//! KNR-1 Phase 1D runner: for each corpus fixture, one capture-on R run gives knitr's markdown
//! (the oracle) and the chunks' pieces together; the baseline presents the pieces; both are
//! normalized and compared at three levels (`knitr_corpus_classify`).
//!
//! `corpus_report` is the entry point for the report: it does nothing unless
//! `KNR_REPORT=<file.json>` is set (a full run takes minutes), and then writes one JSON record
//! per (fixture, format).

#![cfg(not(target_arch = "wasm32"))]

use quarto_core::engine::{KnitrCapturedChunk, KnitrPiece};
use serde::Serialize;

use super::knitr_corpus_baseline::{Baseline, baseline};
use super::knitr_corpus_classify::{Class, classify};
use super::knitr_corpus_gate::{Allowlist, evaluate};
use super::knitr_corpus_normalizer::{normalize, normalize_figure_paths};
use super::knitr_corpus_q1::{q1_enabled, q1_markdown};
use super::knitr_corpus_record::{RecordRun, run_through_record};
use super::knitr_corpus_run::{
    Outcome as DirectOutcome, parallel, r_available, run_fixture_with_env,
};
use super::knitr_corpus_support::{CorpusManifest, Fixture, corpus_dir};

/// What one (fixture, format) case came to.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum CaseResult {
    /// Compared: its class and, unless identical, a short diff of the first difference.
    Compared {
        class: String,
        /// Some chunk has two or more source groups (a source run after an output): the S2
        /// divergence (one `render_cell` call per chunk puts all source first).
        multi_group: bool,
        diff: Option<String>,
        /// Quarto 1 against q2's current knitr output (`KNR_Q1=1`, html only): its class and
        /// first difference, or why Q1 could not render.
        #[serde(skip_serializing_if = "Option::is_none")]
        q1: Option<Q1Column>,
    },
    /// The baseline could not present the document chunk by chunk.
    Fallback { reason: String },
    /// knitr itself aborted (consistently with capture off, see the gates).
    Aborted { message: String },
    /// A package the fixture needs is not installed.
    Unavailable { package: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct Q1Column {
    pub class: Option<String>,
    pub diff: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CaseRecord {
    pub name: String,
    pub group: String,
    pub format: String,
    #[serde(flatten)]
    pub result: CaseResult,
    /// The normalized live markdown (the oracle), kept for freezing; not part of the report.
    #[serde(skip)]
    pub oracle: Option<String>,
}

/// The KNR-1 candidate: the capture's pieces presented chunk by chunk without the engine, the
/// record or the product path. `KNR_DIRECT=1` selects it, to tell a difference the record path
/// introduces from one the presenter has on its own.
fn run_case_direct(f: &Fixture, format: &str, env: &[(String, String)]) -> CaseRecord {
    let result = match DirectOutcome::from_run(run_fixture_with_env(f, format, true, env)) {
        DirectOutcome::Aborted(message) => CaseResult::Aborted { message },
        DirectOutcome::Unavailable(package) => CaseResult::Unavailable { package },
        DirectOutcome::Ran(run) => {
            let doc_path = run.doc_dir().join(format!("doc.{}", f.ext));
            match baseline(&f.text, &doc_path, &run.chunks) {
                Baseline::Fallback(reason) => CaseResult::Fallback { reason },
                Baseline::Candidate(candidate) => {
                    let oracle = normalize_figure_paths(&normalize(&run.markdown, run.doc_dir()));
                    let candidate = normalize_figure_paths(&normalize(&candidate, run.doc_dir()));
                    let class = classify(&oracle, &candidate);
                    CaseResult::Compared {
                        q1: None,
                        class: class.label().to_string(),
                        multi_group: run.chunks.iter().any(|c| source_groups(c) > 1),
                        diff: (class != Class::Identical)
                            .then(|| first_difference(&oracle, &candidate)),
                    }
                }
            }
        }
    };
    CaseRecord {
        name: f.name.clone(),
        group: f.group.clone(),
        format: format.to_string(),
        result,
        oracle: None,
    }
}

/// Run one case. `env` pins knitr (see `run_fixture_with_env`).
pub fn run_case(f: &Fixture, format: &str, env: &[(String, String)]) -> CaseRecord {
    if std::env::var_os("KNR_DIRECT").is_some() {
        return run_case_direct(f, format, env);
    }
    // KNR-3 slice 4: the candidate is the engine's record, written, read back and presented
    // through the product path (`knitr_corpus_record`). `KNR_R_LIBS` still pins knitr, through
    // the process environment (`R_LIBS`), which the engine's R child inherits.
    enum Outcome {
        Ran(RecordRun),
        Aborted(String),
        Unavailable(String),
    }
    use Outcome::{Aborted, Ran, Unavailable};
    let outcome = match run_through_record(f, format) {
        Ok(run) => Ran(run),
        Err(e) => match e.strip_prefix("Missing package: ") {
            Some(pkg) => Unavailable(pkg.trim().to_string()),
            None => Aborted(e),
        },
    };
    let mut frozen = None;
    let result = match outcome {
        Aborted(message) => CaseResult::Aborted { message },
        Unavailable(package) => CaseResult::Unavailable { package },
        Ran(run) => match run.candidate {
            Baseline::Fallback(reason) => CaseResult::Fallback { reason },
            Baseline::Candidate(candidate) => {
                let oracle = normalize_figure_paths(&normalize(&run.markdown, run.live_dir.path()));
                frozen = Some(oracle.clone());
                let candidate = normalize_figure_paths(&normalize(&candidate, run.dir.path()));
                let class = classify(&oracle, &candidate);
                let q1 = (format == "html" && q1_enabled()).then(|| match q1_markdown(f) {
                    Err(error) => Q1Column {
                        class: None,
                        diff: None,
                        error: Some(error),
                    },
                    Ok(q1_md) => {
                        let q1_md = normalize_figure_paths(&q1_md);
                        let c = classify(&q1_md, &oracle);
                        Q1Column {
                            class: Some(c.label().to_string()),
                            diff: (c != Class::Identical)
                                .then(|| first_difference(&q1_md, &oracle)),
                            error: None,
                        }
                    }
                });
                CaseResult::Compared {
                    q1,
                    class: class.label().to_string(),
                    multi_group: false,
                    diff: (class != Class::Identical)
                        .then(|| first_difference(&oracle, &candidate)),
                }
            }
        },
    };
    CaseRecord {
        name: f.name.clone(),
        group: f.group.clone(),
        format: format.to_string(),
        result,
        oracle: frozen,
    }
}

/// The report's counts: per class and group, the fallback and abort lists, and the Quarto 1
/// column. Plain text, stable order, so two runs diff.
pub fn summarize(records: &[CaseRecord]) -> String {
    use std::collections::BTreeMap;
    let mut by_group: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    let mut q1: BTreeMap<String, usize> = BTreeMap::new();
    let (mut fallbacks, mut aborts, mut missing) = (Vec::new(), Vec::new(), Vec::new());
    for r in records {
        let label = match &r.result {
            CaseResult::Compared {
                class,
                multi_group,
                q1: q1c,
                ..
            } => {
                if let Some(c) = q1c {
                    *q1.entry(c.class.clone().unwrap_or_else(|| "q1 failed".into()))
                        .or_default() += 1;
                }
                format!(
                    "{class}{}",
                    if *multi_group { " (multi-group)" } else { "" }
                )
            }
            CaseResult::Fallback { reason } => {
                fallbacks.push(format!("{} [{}]: {reason}", r.name, r.format));
                "fallback".to_string()
            }
            CaseResult::Aborted { .. } => {
                aborts.push(format!("{} [{}]", r.name, r.format));
                "aborted".to_string()
            }
            CaseResult::Unavailable { package } => {
                missing.push(format!("{} [{}]: {package}", r.name, r.format));
                "unavailable".to_string()
            }
        };
        *by_group
            .entry(r.group.as_str())
            .or_default()
            .entry(label)
            .or_default() += 1;
    }
    let mut out = format!("{} cases\n\nby group:\n", records.len());
    for (group, counts) in &by_group {
        let line: Vec<String> = counts.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        out.push_str(&format!("  {group}: {}\n", line.join(", ")));
    }
    if !q1.is_empty() {
        let line: Vec<String> = q1.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        out.push_str(&format!("\nquarto 1 vs q2 live: {}\n", line.join(", ")));
    }
    for (title, list) in [
        ("fallback", fallbacks),
        ("aborted", aborts),
        ("unavailable", missing),
    ] {
        out.push_str(&format!("\n{title} ({}):\n", list.len()));
        for l in list {
            out.push_str(&format!("  {l}\n"));
        }
    }
    out
}

/// How many runs of consecutive `source` pieces a chunk has.
pub fn source_groups(chunk: &KnitrCapturedChunk) -> usize {
    let mut groups = 0;
    let mut prev_source = false;
    for p in &chunk.pieces {
        let is_source = matches!(p, KnitrPiece::Source { .. });
        if is_source && !prev_source {
            groups += 1;
        }
        prev_source = is_source;
    }
    groups
}

/// The lines between the common prefix and the common suffix, oracle then candidate, each
/// capped so a report stays readable.
pub fn first_difference(oracle: &str, candidate: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (oracle.lines().collect(), candidate.lines().collect());
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    // `KNR_DIFF_LINES=<n>` raises the per-side cap (default 12) to read a whole difference.
    let cap: usize = std::env::var("KNR_DIFF_LINES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(12);
    let show = |lines: &[&str], sign: char| -> String {
        let mid = &lines[prefix..lines.len() - suffix];
        let mut s: String = mid
            .iter()
            .take(cap)
            .map(|l| format!("{sign}{}\n", l.chars().take(160).collect::<String>()))
            .collect();
        if mid.len() > cap {
            s.push_str(&format!("{sign}... {} more lines\n", mid.len() - cap));
        }
        s
    };
    format!(
        "@@ line {} @@\n{}{}",
        prefix + 1,
        show(&a, '-'),
        show(&b, '+')
    )
}

/// Every (fixture, format) pair, or the seeded subset when `KNR_SAMPLE=<n>` is set.
pub fn corpus_jobs() -> Vec<(Fixture, String)> {
    let m = CorpusManifest::load(&corpus_dir()).unwrap();
    let seed = 1;
    let fixtures = match std::env::var("KNR_SAMPLE")
        .ok()
        .and_then(|n| n.parse().ok())
    {
        Some(n) => m.sample(seed, n),
        None => m.generate(seed),
    };
    // `KNR_ONLY=<substring>` narrows the run to fixtures whose name contains it.
    let only = std::env::var("KNR_ONLY").ok();
    fixtures
        .into_iter()
        .filter(|f| only.as_ref().is_none_or(|o| f.name.contains(o.as_str())))
        .flat_map(|f| {
            // EXPERIMENT: `KNR_FORMAT=<fmt>` runs every fixture under that one format.
            let formats = match std::env::var("KNR_FORMAT") {
                Ok(fmt) => vec![fmt],
                Err(_) => f.formats.clone(),
            };
            formats.into_iter().map(move |fmt| (f.clone(), fmt))
        })
        .collect()
}

/// `R_LIBS` for a pinned knitr (`KNR_R_LIBS=<scratch lib dir>`, built by `scratch-libs.R`).
pub fn env_from_process() -> Vec<(String, String)> {
    std::env::var("KNR_R_LIBS")
        .map(|v| vec![("R_LIBS".to_string(), v)])
        .unwrap_or_default()
}

/// Where a case's frozen live markdown lives: `live/<name>.<format>.md` in the corpus.
fn frozen_path(r: &CaseRecord) -> std::path::PathBuf {
    corpus_dir()
        .join("live")
        .join(format!("{}.{}.md", r.name, r.format))
}

/// The frozen oracle (KNR-3 slice 4): the live markdown of each compared case, normalized.
/// `KNR_FREEZE=1` writes the files; otherwise each is compared with its file, so a change in
/// what knitr (or the engine's live path) writes shows up as a difference, not as a silent new
/// oracle. Returns the report lines.
fn freeze_or_compare(records: &[CaseRecord]) -> String {
    let freeze = std::env::var_os("KNR_FREEZE").is_some();
    let (mut same, mut differ, mut missing, mut written) = (0, Vec::new(), 0, 0);
    for r in records {
        let Some(live) = &r.oracle else { continue };
        let path = frozen_path(r);
        if freeze {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, live).unwrap();
            written += 1;
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(old) if old == *live => same += 1,
            Ok(_) => differ.push(format!("{} [{}]", r.name, r.format)),
            Err(_) => missing += 1,
        }
    }
    if freeze {
        return format!("frozen oracle: wrote {written} files\n");
    }
    let mut out = format!(
        "frozen oracle: {same} match, {} differ, {missing} missing\n",
        differ.len()
    );
    for d in differ {
        out.push_str(&format!("  differs: {d}\n"));
    }
    out
}

#[test]
fn corpus_report() {
    let Ok(path) = std::env::var("KNR_REPORT") else {
        return;
    };
    if !r_available() {
        quarto_test::skip_allowed("r-knitr", "SKIP: R with knitr not available");
        return;
    }
    let jobs = corpus_jobs();
    let env = env_from_process();
    let records = parallel(jobs.len(), |i| run_case(&jobs[i].0, &jobs[i].1, &env));
    std::fs::write(&path, serde_json::to_string_pretty(&records).unwrap()).unwrap();
    let allowlist = Allowlist::load(&corpus_dir()).unwrap();
    let gate = evaluate(&records, &allowlist);
    let frozen = freeze_or_compare(&records);
    let summary = format!("{}\n{}\n{frozen}", summarize(&records), gate.render());
    std::fs::write(format!("{path}.summary.txt"), summary).unwrap();
    // The flip gate (epic decision 26), asserted after the report is written so a failing run
    // still leaves the files to read.
    assert_gate(&gate);
}

/// Fail on a gate that does not pass: a difference with no allowlist entry, or an entry gone
/// stale. KNR-6 Phase 6A promotes this one harness.
fn assert_gate(gate: &super::knitr_corpus_gate::Gate) {
    assert!(
        gate.passes(),
        "the knitr corpus gate failed:\n{}",
        gate.render()
    );
}

#[test]
#[should_panic(expected = "the knitr corpus gate failed")]
fn a_failed_gate_fails_the_report() {
    let rec = |name: &str, class: &str| CaseRecord {
        name: name.into(),
        group: "g".into(),
        format: "html".into(),
        result: CaseResult::Compared {
            class: class.into(),
            multi_group: false,
            diff: None,
            q1: None,
        },
        oracle: None,
    };
    let gate = evaluate(&[rec("x/1", "blocker")], &Allowlist::parse("").unwrap());
    assert_gate(&gate);
}

#[test]
fn a_passing_gate_is_not_an_error() {
    assert_gate(&super::knitr_corpus_gate::Gate::default());
}

#[test]
fn summary_counts_by_group_and_lists_the_unusual_cases() {
    let rec = |name: &str, group: &str, result: CaseResult| CaseRecord {
        name: name.into(),
        group: group.into(),
        format: "html".into(),
        result,
        oracle: None,
    };
    let compared = |class: &str, multi: bool| CaseResult::Compared {
        class: class.into(),
        multi_group: multi,
        diff: None,
        q1: None,
    };
    let text = summarize(&[
        rec("a/1", "a", compared("blocker", true)),
        rec("a/2", "a", compared("syntax-level", false)),
        rec("a/3", "a", compared("blocker", true)),
        rec(
            "b/1",
            "b",
            CaseResult::Fallback {
                reason: "child".into(),
            },
        ),
        rec(
            "b/2",
            "b",
            CaseResult::Aborted {
                message: "x".into(),
            },
        ),
        rec(
            "b/3",
            "b",
            CaseResult::Unavailable {
                package: "gifski".into(),
            },
        ),
    ]);
    assert!(text.starts_with("6 cases"), "{text}");
    assert!(
        text.contains("a: blocker (multi-group): 2, syntax-level: 1"),
        "{text}"
    );
    assert!(text.contains("b/1 [html]: child"), "{text}");
    assert!(text.contains("b/3 [html]: gifski"), "{text}");
}

#[test]
fn run_case_classifies_a_plain_chunk() {
    if !r_available() {
        quarto_test::skip_allowed("r-knitr", "SKIP: R with knitr not available");
        return;
    }
    let m = CorpusManifest::load(&corpus_dir()).unwrap();
    let f = m
        .generate(1)
        .into_iter()
        .find(|f| f.name == "s1/01_plain")
        .unwrap();
    let rec = run_case(&f, "html", &[]);
    assert!(
        matches!(rec.result, CaseResult::Compared { .. }),
        "{:?}",
        rec.result
    );
}

fn fixture_named(name: &str) -> Fixture {
    CorpusManifest::load(&corpus_dir())
        .unwrap()
        .generate(1)
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no fixture {name}"))
}

/// The chunk label as the header spells it: the first token of the text after the language.
fn scanner_label(attr_tail: &str) -> String {
    attr_tail
        .split([',', ' '])
        .next()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn capture_one_unit_per_chunk_in_order() {
    if !r_available() {
        quarto_test::skip_allowed("r-knitr", "SKIP: R with knitr not available");
        return;
    }
    // nested (blockquote), list-nested and include=FALSE chunks, adjacent and first/last
    for name in ["s7/01_structure", "s1/02b_include_false_in_list"] {
        let f = fixture_named(name);
        let run = run_fixture_with_env(&f, "html", true, &[]).expect("run");
        let cells: Vec<String> = quarto_core::engine::units::scan_units(&f.text)
            .into_iter()
            .filter_map(|u| match u {
                quarto_core::engine::units::Unit::Cell(c) => Some(scanner_label(&c.attr_tail)),
                quarto_core::engine::units::Unit::Inline(_) => None,
            })
            .collect();
        let ordinals: Vec<u32> = run.chunks.iter().map(|c| c.ordinal).collect();
        let labels: Vec<&str> = run.chunks.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            ordinals,
            (1..=cells.len() as u32).collect::<Vec<_>>(),
            "{name}: ordinals are 1..n"
        );
        assert_eq!(
            labels, cells,
            "{name}: knitr\'s chunk order is the scanner\'s"
        );
    }
}

#[test]
fn capture_include_false_and_cache_hit_shapes() {
    if !r_available() {
        quarto_test::skip_allowed("r-knitr", "SKIP: R with knitr not available");
        return;
    }
    // S1: include=FALSE still yields the chunk\'s pieces (the presenter applies the switch).
    let run = run_fixture_with_env(&fixture_named("s1/02_include_false"), "html", true, &[])
        .expect("run");
    let hidden = run
        .chunks
        .iter()
        .find(|c| c.options.get("include").and_then(|v| v.as_bool()) == Some(false))
        .expect("an include=FALSE chunk is recorded");
    assert!(!hidden.pieces.is_empty());
    // OPR-7b (reverses S4): capture no longer turns the cache off, so the recorded option is the
    // chunk\'s own level (3). This harness gives no unit ids, so the chunk is still captured on
    // the miss; with ids (the engine\'s path) it is noted as cached and left out of the record
    // (`capture_tests`, `gating_tests`).
    let run =
        run_fixture_with_env(&fixture_named("s1/14_cache_level3"), "html", true, &[]).expect("run");
    let cached = run
        .chunks
        .iter()
        .find(|c| c.options.get("cache").is_some())
        .expect("a chunk records its cache option");
    assert_eq!(cached.options["cache"], serde_json::json!(3));
    assert!(!cached.pieces.is_empty());
}

// === Plan 9.4: the two copies of the `fig-pos` rule ===

/// A one-chunk fixture, `pdf` target, for the `fig-pos` drift test.
fn fig_pos_fixture(header_options: &str) -> Fixture {
    Fixture {
        name: "drift/fig_pos".into(),
        group: "drift".into(),
        ext: "qmd",
        text: format!("---\nfig-format: pdf\n---\n\n```{{r}}\n{header_options}\nplot(1:3)\n```\n"),
        formats: vec!["pdf".into()],
        sibling_dir: None,
        expect_abort: false,
    }
}

/// Every `fig-pos='..'` attribute in `md`, in order.
fn fig_pos_attrs(md: &str) -> Vec<String> {
    md.split("fig-pos='")
        .skip(1)
        .filter_map(|rest| rest.split('\'').next())
        .map(|v| format!("fig-pos='{v}'"))
        .collect()
}

/// The `fig-pos` rule lives in the presenter (structured chunks) and in `hooks.R`
/// (`knitr_plot_hook`, for chunks left on the finished-markdown path). The same chunk options
/// must give the same `fig-pos` through both; the failure names the option that disagrees.
#[test]
fn fig_pos_agrees_between_the_structured_and_the_finished_markdown_routes() {
    if !r_available() {
        quarto_test::skip_allowed("r-knitr", "SKIP: R with knitr not available");
        return;
    }
    for options in [
        "",
        "#| echo: false",
        "#| fig.pos: htbp",
        "#| fig-pos: h",
        "#| layout-ncol: 1",
        "#| fig-align: center",
    ] {
        let f = fig_pos_fixture(options);
        // Structured: the engine's record, presented the way the product presents it.
        let run = run_through_record(&f, "pdf").expect("run");
        let Baseline::Candidate(structured) = run.candidate else {
            panic!("`{options}`: no record for `pdf` ({:?})", run.candidate);
        };
        // Finished markdown: the same chunk kept off the structured route by `cache: 2`,
        // whose live markdown is what `hooks.R` writes.
        let cached = fig_pos_fixture(&format!("{options}\n#| cache: 2"));
        let live = run_through_record(&cached, "pdf").expect("run");
        assert_eq!(
            fig_pos_attrs(&structured),
            fig_pos_attrs(&live.markdown),
            "fig-pos differs between the routes for chunk options `{options}`\n\
             structured:\n{structured}\nfinished markdown:\n{}",
            live.markdown
        );
    }
}

// === Plan 9.4: cache levels under a LaTeX target ===

/// The same cached document rendered under `html`, then `pdf`, then each again: knitr keeps one
/// cache directory per output format (OPR-7e), so each format runs the chunk once and then
/// hits its own cache, and every run still yields an ordinary record cell. The chunk appends a
/// line to `ran.log` each time it really runs, which counts the cache misses.
#[test]
fn a_cached_document_hits_one_cache_per_output_format() {
    use quarto_core::engine::units::scan_units;
    use quarto_core::engine::{ExecutionContext, ExecutionEngine, KnitrEngine};
    use quarto_core::record::{AuthorTexts, fill_ids};

    if !r_available() {
        quarto_test::skip_allowed("r-knitr", "SKIP: R with knitr not available");
        return;
    }
    let text = "```{r c1}\n#| cache: true\ncat(\"x\\n\", file = \"ran.log\", append = TRUE)\nplot(1:3)\n```\n";
    let dir = tempfile::tempdir().unwrap();
    let doc = dir.path().join("doc.qmd");
    std::fs::write(&doc, text).unwrap();
    let runs = |format: &str| -> usize {
        let mut units = scan_units(text);
        let texts = AuthorTexts::from_scanned(&units);
        fill_ids(&mut units, &texts).unwrap();
        let ctx = ExecutionContext::new(
            dir.path().to_path_buf(),
            dir.path().to_path_buf(),
            doc.clone(),
            format,
        )
        .with_owned_languages(vec!["r".to_string()])
        .with_units(units)
        .with_author_texts(texts)
        .with_want_record(true)
        .with_quiet(true);
        let result = KnitrEngine::new().execute(text, &ctx).expect("execute");
        assert!(
            result.record.is_some(),
            "{format}: a cached chunk still gives a record"
        );
        std::fs::read_to_string(dir.path().join("ran.log")).map_or(0, |s| s.lines().count())
    };
    assert_eq!(runs("html"), 1, "html: the first run is a miss");
    assert_eq!(runs("pdf"), 2, "pdf: its own cache, so a miss");
    assert_eq!(runs("html"), 2, "html again: a hit");
    assert_eq!(runs("pdf"), 2, "pdf again: a hit");
}
