//! Plan 2.2: the splice derives inline head text from a record's `html_dependencies`, reading the
//! embedded bytes first and the host paths second, for HTML formats only.

use super::*;
use crate::record::{DependencyBytes, DependencyEncoding};
use std::collections::BTreeMap;

const SOURCE: &str = "```{python}\n1\n```\n";
const CSS_MARKER: &str = "/*DEPCSS-MARKER*/";
const JS_MARKER: &str = "/*DEPJS-MARKER*/";

/// A record whose engine entry names one dependency (a stylesheet and a script) in `dir`.
fn record_with_dependency(dir: &Path) -> Record {
    std::fs::write(dir.join("dep.css"), format!("{CSS_MARKER}body{{}}")).unwrap();
    std::fs::write(dir.join("dep.js"), format!("{JS_MARKER}run();")).unwrap();
    let mut record = record_of(SOURCE, |_| Some(stdout("x\n")));
    record.metadata.quarto_engines[0].html_dependencies = vec![json!({
        "name": "dep",
        "stylesheets": [{"path": dir.join("dep.css"), "name": "dep.css", "attribs": {}}],
        "scripts": [{"path": dir.join("dep.js"), "attribs": {}}],
    })];
    record
}

fn header_of(doc: &DocumentAst) -> Vec<String> {
    doc.ast
        .meta
        .get_path(&["rendered", "includes", "header"])
        .and_then(|v| v.as_array())
        .unwrap_or(&[])
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

fn splice_header(record: &Record, mut ctx: StageContext) -> Vec<String> {
    let (doc, _) = splice_record(parse(SOURCE), record, &mut ctx, Path::new("/project"));
    header_of(&doc)
}

fn ctx_for(format: Format) -> StageContext {
    let project = ProjectContext {
        dir: PathBuf::from("/project"),
        is_single_file: true,
        output_dir: PathBuf::from("/project"),
        ..Default::default()
    };
    StageContext::new(
        Arc::new(quarto_system_runtime::NativeRuntime::new()),
        format,
        project,
        DocumentInfo::from_path(PATH),
    )
    .unwrap()
}

#[test]
fn host_paths_are_read_into_the_head() {
    let dir = tempfile::tempdir().unwrap();
    let record = record_with_dependency(dir.path());
    let header = splice_header(&record, ctx());
    let all = header.join("\n");
    assert!(all.contains(CSS_MARKER), "{all}");
    assert!(all.contains(JS_MARKER), "{all}");
    // Stylesheets come before scripts.
    assert!(all.find(CSS_MARKER) < all.find(JS_MARKER), "{all}");
    assert!(header.iter().any(|b| b.starts_with("<style")), "{header:?}");
    assert!(
        header.iter().any(|b| b.starts_with("<script")),
        "{header:?}"
    );
}

#[test]
fn embedded_bytes_are_used_when_the_host_path_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let mut record = record_with_dependency(dir.path());
    std::fs::remove_file(dir.path().join("dep.css")).unwrap();
    std::fs::remove_file(dir.path().join("dep.js")).unwrap();
    record.metadata.quarto_engines[0].html_dependency_files = BTreeMap::from([
        (
            "libs/dep/dep.css".to_string(),
            DependencyBytes::from_bytes(b"/*EMBEDDED-CSS*/a{}"),
        ),
        (
            "libs/dep/dep.js".to_string(),
            DependencyBytes::from_bytes(b"/*EMBEDDED-JS*/go();"),
        ),
    ]);
    let all = splice_header(&record, ctx()).join("\n");
    assert!(all.contains("EMBEDDED-CSS"), "{all}");
    assert!(all.contains("EMBEDDED-JS"), "{all}");
}

#[test]
fn embedded_bytes_win_over_an_existing_host_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut record = record_with_dependency(dir.path());
    record.metadata.quarto_engines[0].html_dependency_files = BTreeMap::from([(
        "libs/dep/dep.css".to_string(),
        DependencyBytes {
            data: "/*EMBEDDED-WINS*/".to_string(),
            encoding: DependencyEncoding::Utf8,
        },
    )]);
    let all = splice_header(&record, ctx()).join("\n");
    assert!(all.contains("EMBEDDED-WINS"), "{all}");
    assert!(!all.contains(CSS_MARKER), "{all}");
    // The script has no embedded entry, so it falls back to the host path.
    assert!(all.contains(JS_MARKER), "{all}");
}

#[test]
fn a_non_html_format_adds_no_dependency_text() {
    let dir = tempfile::tempdir().unwrap();
    let record = record_with_dependency(dir.path());
    for format in [Format::docx(), Format::pdf()] {
        let header = splice_header(&record, ctx_for(format));
        assert!(
            !header.join("\n").contains("MARKER"),
            "non-HTML format got dependency text: {header:?}"
        );
    }
}

#[test]
fn dependency_text_follows_stored_includes_and_precedes_nothing_derived_later() {
    let dir = tempfile::tempdir().unwrap();
    let mut record = record_with_dependency(dir.path());
    record.metadata.quarto_engines[0].includes = Some(json!({
        "header_includes": ["<!--STORED-INCLUDE-->"],
        "include_before": [],
        "include_after": [],
    }));
    let header = splice_header(&record, ctx());
    let stored = header
        .iter()
        .position(|b| b.contains("STORED-INCLUDE"))
        .unwrap_or_else(|| panic!("{header:?}"));
    let css = header.iter().position(|b| b.contains(CSS_MARKER)).unwrap();
    assert!(stored < css, "{header:?}");
}

#[test]
fn an_unreadable_file_warns_and_never_fails_the_splice() {
    let dir = tempfile::tempdir().unwrap();
    let record = record_with_dependency(dir.path());
    std::fs::remove_file(dir.path().join("dep.js")).unwrap();
    let mut c = ctx();
    let (doc, _) = splice_record(parse(SOURCE), &record, &mut c, Path::new("/project"));
    let all = header_of(&doc).join("\n");
    assert!(all.contains(CSS_MARKER), "{all}");
    assert!(!all.contains(JS_MARKER), "{all}");
    assert!(
        c.diagnostics
            .iter()
            .any(|d| d.title.contains("Failed to read script")),
        "{:?}",
        c.diagnostics
    );
}

#[test]
fn derived_text_is_never_stored_in_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let record = record_with_dependency(dir.path());
    let before = record.clone();
    let _ = splice_header(&record, ctx());
    assert_eq!(record, before);
    assert!(record.metadata.quarto_engines[0].includes.is_none());
}
