/*
 * stage/stages/tex_compile/config_map.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.6 of the TeX output epic: the Quarto configuration keys, mapped onto the compile request.
 */

//! One function, [`build`], turns merged metadata into the `tinytex` [`CompileRequest`] and
//! [`Config`] (D30), and fixes in one place every crate option where Quarto 1's behavior is q2's
//! default and R's is the crate's.
//!
//! Document keys: `latex-auto-install`, `latex-min-runs`, `latex-max-runs`, `latex-makeindex`,
//! `latex-makeindex-opts`, `latex-tlmgr-opts`, `latex-tinytex`, `latex-input-paths`,
//! `pdf-engine-opt`, `pdf-engine-opts` and `cite-method`. `keep-tex`, `latex-clean` and
//! `latex-output-dir` are plan 6.5b's ([`super::output::OptIns`]), applied on top.
//!
//! No document key, `-M` flag or command-line flag reaches `driver`, `recover`, `output` or
//! `tlmgr_update`: Quarto 1 has no key for them, and `latex-auto-mk: false` is plan 6.9's
//! Pandoc-built route, not `Driver::Latexmk`. `on_bib_failure` is `Warn` because Quarto 1
//! continues when a bibliography tool fails (`pdf.ts:427-453` at `v1.12.3`).

use quarto_error_reporting::DiagnosticMessage;
use quarto_pandoc_types::ConfigValue;
use tinytex::compile::IndexEngine;
use tinytex::{
    Bib, Clean, CompileRequest, Config, Driver, Engine, KeepLog, OnBibFailure, Output, Prefer,
    Recover, TlmgrUpdate,
};

use crate::config_paths::PathCtx;
use crate::stage::TexJob;

/// The strings of a metadata key that holds one string or a list of them.
pub(super) fn string_list(meta: &ConfigValue, key: &str) -> Vec<String> {
    let Some(value) = meta.get(key) else {
        return Vec::new();
    };
    match value.as_array() {
        Some(items) => items.iter().filter_map(|v| v.as_plain_text()).collect(),
        None => value
            .as_plain_text()
            .filter(|s| !s.is_empty())
            .into_iter()
            .collect(),
    }
}

/// Quarto 1's `pdfEngine()` options: the `pdf-engine-opts` array, then the singular
/// `pdf-engine-opt`. The command-line `--pdf-engine-opt` values arrive in the array through the
/// CLI's runtime layer (the metadata merge concatenates arrays), so they follow the document's.
pub(super) fn engine_args(meta: &ConfigValue) -> Vec<String> {
    let mut args = string_list(meta, "pdf-engine-opts");
    args.extend(string_list(meta, "pdf-engine-opt"));
    args
}

/// A positive integer key (`latex-min-runs`, `latex-max-runs`), `None` when unset or invalid.
fn run_count(meta: &ConfigValue, key: &str) -> Option<u32> {
    meta.get(key)
        .and_then(|v| v.as_int_lenient())
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n >= 1)
}

fn flag(meta: &ConfigValue, key: &str) -> Option<bool> {
    meta.get(key).and_then(|v| v.as_bool())
}

/// The explicit bibliography engine the document asks for: `natbib` is `bibtex`, `biblatex` is
/// `biber` (D24). `citeproc` and no method at all are not an engine. The method is the shared
/// [`crate::cite_method::cite_method`] (plan 5.3), so a document with no bibliography names none.
fn explicit_bib_engine(meta: &ConfigValue) -> Option<Bib> {
    match crate::cite_method::cite_method(meta, None).ok().flatten()? {
        crate::cite_method::CiteMethod::Natbib => Some(Bib::Bibtex),
        crate::cite_method::CiteMethod::Biblatex => Some(Bib::Biber),
        crate::cite_method::CiteMethod::Citeproc => None,
    }
}

/// Quarto 1's validation error: `citeproc: true` together with an explicit bibliography engine
/// (`citeMethod()` in `filters.ts:812-850` at `v1.12.3`), now raised from the shared function
/// for every format (`UserFiltersStage`); the TeX compile still checks, ahead of its build.
pub(super) fn check_cite_method(meta: &ConfigValue) -> Result<(), DiagnosticMessage> {
    crate::cite_method::cite_method(meta, None).map(|_| ())
}

/// Everything [`build`] reads besides the metadata.
pub(super) struct BuildInput<'a> {
    pub meta: &'a ConfigValue,
    pub engine: Engine,
    pub job: &'a TexJob,
    pub path_ctx: &'a PathCtx<'a>,
    /// Whether the distribution the crate would locate with this configuration can install
    /// packages (`Distribution::is_writable`): the default of `latex-auto-install` (D45). Called
    /// only when the document does not set the key, with the configuration the build will use.
    pub install_writable: &'a dyn Fn(&Config) -> bool,
}

/// The request and configuration for a first build, before [`super::output::OptIns::apply`]
/// (plan 6.5b) and [`super::TexPolicy::cap`] (plan 6.7).
pub(super) fn build(input: &BuildInput<'_>) -> (CompileRequest, Config) {
    let meta = input.meta;

    let engine_args = engine_args(meta);

    let bib = match explicit_bib_engine(meta) {
        Some(engine) => engine,
        None if input.job.citeproc_resolved => Bib::Skip,
        None => Bib::Infer,
    };

    let input_paths =
        super::super::pandoc_write::meta_path_files(meta, "latex-input-paths", input.path_ctx);

    let mut config = Config::from_env();
    config.tlmgr_opts = string_list(meta, "latex-tlmgr-opts");
    config.tlmgr_update = TlmgrUpdate::Auto;
    config.prefer = if flag(meta, "latex-tinytex") == Some(false) {
        Prefer::System
    } else {
        Prefer::TinyTeX
    };
    let auto_install =
        flag(meta, "latex-auto-install").unwrap_or_else(|| (input.install_writable)(&config));

    let defaults = CompileRequest::default();
    let mut request = CompileRequest::new()
        .engine(input.engine)
        .engine_args(engine_args)
        .bib(bib)
        .input_paths(input_paths)
        .auto_install(auto_install)
        .runs(
            run_count(meta, "latex-min-runs").unwrap_or(defaults.min_runs),
            run_count(meta, "latex-max-runs").unwrap_or(defaults.max_runs),
        )
        // Quarto 1's values where R's (the crate's) defaults differ, stated rather than inherited
        // (plan 6.5b then maps `latex-clean`, `--debug` and `latex-output-dir` over `clean` and
        // `keep_log`).
        .on_bib_failure(OnBibFailure::Warn)
        .clean(Clean::OnSuccess)
        .keep_log(KeepLog::OnFailure)
        // No document key reaches these three.
        .driver(Driver::Builtin)
        .recover(Recover::FirstRun)
        .output(Output::Pdf);

    let makeindex = meta
        .get("latex-makeindex")
        .and_then(|v| v.as_plain_text())
        .filter(|s| !s.is_empty());
    let makeindex_opts = string_list(meta, "latex-makeindex-opts");
    if makeindex.is_some() || !makeindex_opts.is_empty() {
        request = request.index(IndexEngine {
            command: makeindex.unwrap_or_else(|| "makeindex".to_string()),
            args: makeindex_opts,
        });
    }

    (request, config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata_flag::parse_metadata_flags;
    use crate::tex_dispatch::{TexDispatch, TexFamily, TexRoute, TexWriter};
    use serde_json::json;
    use std::path::Path;

    fn job(citeproc_resolved: bool) -> TexJob {
        TexJob {
            tex_path: "/doc/a.tex".into(),
            final_path: "/doc/a.pdf".into(),
            output_requested: false,
            citeproc_resolved,
            bibliography_files: vec![],
            selection: TexDispatch {
                family: TexFamily::Latex,
                route: TexRoute::Ours,
                writer: TexWriter::Latex,
                artifact_key: "latex-pdf",
            },
        }
    }

    fn meta(value: serde_json::Value) -> ConfigValue {
        crate::metadata_layers::json_to_config_value(&value)
    }

    /// Metadata as `-M` flags produce it, through the real parser.
    fn meta_from_flags(args: &[&str]) -> ConfigValue {
        let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        meta(parse_metadata_flags(&owned).unwrap().unwrap())
    }

    fn build_with(
        meta: &ConfigValue,
        citeproc_resolved: bool,
        install_writable: bool,
    ) -> (CompileRequest, Config) {
        let dir = Path::new("/doc");
        let ctx = PathCtx {
            source_context: None,
            project_dir: dir,
            document_dir: dir,
        };
        let job = job(citeproc_resolved);
        build(&BuildInput {
            meta,
            engine: Engine::LuaLatex,
            job: &job,
            path_ctx: &ctx,
            install_writable: &|_| install_writable,
        })
    }

    fn built(meta_json: serde_json::Value) -> (CompileRequest, Config) {
        build_with(&meta(meta_json), false, false)
    }

    #[test]
    fn min_and_max_runs_are_total_run_counts() {
        let (r, _) = built(json!({"latex-min-runs": 3, "latex-max-runs": 6}));
        assert_eq!((r.min_runs, r.max_runs), (3, 6));
        let (r, _) = built(json!({}));
        let d = CompileRequest::default();
        assert_eq!((r.min_runs, r.max_runs), (d.min_runs, d.max_runs));
    }

    #[test]
    fn makeindex_and_its_options_build_the_index_engine() {
        let (r, _) =
            built(json!({"latex-makeindex": "xindy", "latex-makeindex-opts": ["-q", "-s"]}));
        assert_eq!(
            r.index,
            Some(IndexEngine {
                command: "xindy".into(),
                args: vec!["-q".into(), "-s".into()]
            })
        );
        let (r, _) = built(json!({"latex-makeindex-opts": ["-q"]}));
        assert_eq!(r.index.unwrap().command, "makeindex");
        assert_eq!(built(json!({})).0.index, None);
    }

    #[test]
    fn tlmgr_options_reach_the_config() {
        let (_, c) = built(json!({"latex-tlmgr-opts": ["--verify-repo=none"]}));
        assert_eq!(c.tlmgr_opts, vec!["--verify-repo=none".to_string()]);
    }

    #[test]
    fn latex_tinytex_false_prefers_the_system_distribution() {
        assert_eq!(
            built(json!({"latex-tinytex": false})).1.prefer,
            Prefer::System
        );
        assert_eq!(built(json!({})).1.prefer, Prefer::TinyTeX);
        assert_eq!(
            built(json!({"latex-tinytex": true})).1.prefer,
            Prefer::TinyTeX
        );
    }

    #[test]
    fn latex_input_paths_resolve_and_reach_the_request() {
        let (r, _) = built(json!({"latex-input-paths": ["styles", "/abs/tex"]}));
        assert_eq!(r.input_paths.len(), 2);
        assert!(r.input_paths[0].ends_with("styles"), "{:?}", r.input_paths);
        assert!(r.input_paths[0].starts_with("/doc"), "{:?}", r.input_paths);
    }

    #[test]
    fn auto_install_defaults_to_the_distribution_being_writable() {
        let none = meta(json!({}));
        assert!(build_with(&none, false, true).0.auto_install);
        assert!(!build_with(&none, false, false).0.auto_install);
        let on = meta(json!({"latex-auto-install": true}));
        assert!(
            build_with(&on, false, false).0.auto_install,
            "an explicit true still tries"
        );
        let off = meta(json!({"latex-auto-install": false}));
        assert!(!build_with(&off, false, true).0.auto_install);
    }

    #[test]
    fn engine_options_are_the_array_then_the_singular() {
        let (r, _) =
            built(json!({"pdf-engine-opts": ["-shell-escape"], "pdf-engine-opt": "-synctex=1"}));
        assert_eq!(r.engine_args, vec!["-shell-escape", "-synctex=1"]);
    }

    #[test]
    fn dash_m_arrays_parse_through_the_real_parser() {
        let m = meta_from_flags(&["pdf-engine-opts:[-shell-escape,-synctex=1]"]);
        assert_eq!(
            build_with(&m, false, false).0.engine_args,
            vec!["-shell-escape", "-synctex=1"]
        );
        let m =
            meta_from_flags(&[r#"pdf-engine-opts:["-output-directory=my dir", -shell-escape]"#]);
        assert_eq!(
            build_with(&m, false, false).0.engine_args,
            vec!["-output-directory=my dir", "-shell-escape"]
        );
    }

    #[test]
    fn a_repeated_dash_m_key_keeps_only_the_last() {
        // Characterization of strand bd-k8ui7n5m.
        let m = meta_from_flags(&["pdf-engine-opt:-a", "pdf-engine-opt:-b"]);
        assert_eq!(build_with(&m, false, false).0.engine_args, vec!["-b"]);
    }

    #[test]
    fn cite_method_becomes_an_explicit_bib() {
        let bib = |m: serde_json::Value, resolved| build_with(&meta(m), resolved, false).0.bib;
        let with_bib = |engine: &str| json!({"bibliography": "r.bib", "cite-method": engine});
        assert_eq!(bib(with_bib("natbib"), false), Bib::Bibtex);
        assert_eq!(bib(with_bib("biblatex"), false), Bib::Biber);
        // Edge case 2 (plan 5.3): an engine with no bibliography is no method (Q1).
        assert_eq!(bib(json!({"cite-method": "natbib"}), false), Bib::Infer);
        assert_eq!(bib(json!({"cite-method": "citeproc"}), true), Bib::Skip);
        assert_eq!(bib(json!({}), true), Bib::Skip);
        assert_eq!(bib(json!({}), false), Bib::Infer);
        assert_eq!(bib(json!({"cite-method": "citeproc"}), false), Bib::Infer);
    }

    #[test]
    fn citeproc_with_an_explicit_engine_is_quarto_1s_error() {
        for engine in ["natbib", "biblatex"] {
            let m = meta(json!({"citeproc": true, "cite-method": engine}));
            let err = check_cite_method(&m).expect_err(engine);
            assert!(
                err.problem.as_ref().unwrap().as_str().contains(engine),
                "{err:?}"
            );
        }
        assert!(check_cite_method(&meta(json!({"citeproc": true}))).is_ok());
        assert!(check_cite_method(&meta(json!({"cite-method": "natbib"}))).is_ok());
        assert!(
            check_cite_method(&meta(json!({"citeproc": true, "cite-method": "citeproc"}))).is_ok()
        );
    }

    /// Quarto 1's options: with no `latex-*` keys the request and config equal the crate's
    /// defaults except for the values below. The crate's defaults are R's where R and Quarto 1
    /// differ, so this test keeps q2 on Quarto 1's side.
    #[test]
    fn quarto_1s_options_with_no_keys() {
        let (r, c) = build_with(&meta(json!({})), false, false);
        let mut expected = CompileRequest::default();
        // The engine is the caller's; the three below are what Quarto 1 does differently.
        expected.engine = Engine::LuaLatex;
        expected.on_bib_failure = OnBibFailure::Warn;
        expected.clean = Clean::OnSuccess;
        expected.keep_log = KeepLog::OnFailure;
        assert_eq!(r, expected);
        // Equal to the crate defaults, asserted so a crate default change is seen.
        assert_eq!(r.recover, Recover::FirstRun);
        assert_eq!(r.driver, Driver::Builtin);
        assert_eq!(r.output, Output::Pdf);
        assert_eq!(c.tlmgr_update, TlmgrUpdate::Auto);
        assert_eq!(c.prefer, Prefer::TinyTeX);
        // `Config::from_env` reads `TINYTEX_DIR`, which CI sets to its sandbox tree. That field
        // is the environment's, not the metadata's, so expect it as read and nothing else.
        let mut defaults = Config::default();
        defaults.install_dir = c.install_dir.clone();
        assert_eq!(c, defaults);
        assert_eq!(
            c.install_dir.as_deref(),
            std::env::var_os("TINYTEX_DIR")
                .filter(|v| !v.is_empty())
                .map(std::path::PathBuf::from)
                .as_deref()
        );
    }

    #[test]
    fn no_key_reaches_driver_recover_output_or_tlmgr_update() {
        let all = meta(json!({
            "driver": "latexmk", "recover": "never", "output": "dvi", "tlmgr-update": false,
            "latex-driver": "latexmk", "latex-recover": false, "latex-output": "xdv",
            "latex-tlmgr-update": false, "latex-auto-mk": false,
            "latex-min-runs": 2, "latex-max-runs": 4, "latex-makeindex": "makeindex",
            "latex-tlmgr-opts": ["--x"], "latex-tinytex": false,
            "pdf-engine-opts": ["-a"], "cite-method": "natbib"
        }));
        let (r, c) = build_with(&all, false, true);
        assert_eq!(r.driver, Driver::Builtin);
        assert_eq!(r.recover, Recover::FirstRun);
        assert_eq!(r.output, Output::Pdf);
        assert_eq!(c.tlmgr_update, TlmgrUpdate::Auto);
        let flags = meta_from_flags(&["driver:latexmk", "recover:never", "output:dvi"]);
        let (r, c) = build_with(&flags, false, false);
        assert_eq!(
            (r.driver, r.recover, r.output, c.tlmgr_update),
            (
                Driver::Builtin,
                Recover::FirstRun,
                Output::Pdf,
                TlmgrUpdate::Auto
            )
        );
    }
}
