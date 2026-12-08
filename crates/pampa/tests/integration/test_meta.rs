/*
 * test_meta.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Updated to use ConfigValue API (Phase 5 migration).
 */

use pampa::pandoc::Inline;
use pampa::readers;
use quarto_pandoc_types::{ConfigValue, ConfigValueKind};
use std::fs;

/// Read a whole `.qmd` document through the qmd reader and return its
/// document-level metadata. The frontmatter's extent is decided by the
/// grammar, exactly as it is for users; these tests used to hand the entire
/// file (delimiters, body and all) to `rawblock_to_config_value`, which only
/// worked because that function re-split the text on `---`.
fn read_document_meta(path: &str) -> ConfigValue {
    let content = fs::read_to_string(path).unwrap();
    let mut sink = std::io::sink();
    // Diagnostics are deliberately not asserted on: one fixture
    // (`yaml-markdown-parse-failure.qmd`) exists to exercise strings whose
    // markdown does not parse cleanly.
    let (doc, _context, _warnings) =
        readers::qmd::read(content.as_bytes(), false, path, &mut sink, true, None)
            .unwrap_or_else(|errors| panic!("failed to read {path}: {errors:#?}"));
    doc.meta
}

#[test]
fn test_metadata_parsing() {
    let config = read_document_meta("tests/features/metadata/metadata.qmd");

    // Extract entries from ConfigValue
    let entries = if let ConfigValueKind::Map(entries) = &config.value {
        entries
    } else {
        panic!("Expected Map");
    };

    println!("Parsed metadata:");
    for entry in entries {
        println!("  {}: {:?}", entry.key, entry.value.value);
    }

    // Verify expected keys exist
    let has_key = |key: &str| entries.iter().any(|e| e.key == key);
    assert!(has_key("hello"), "Expected 'hello' key");
    assert!(has_key("array"), "Expected 'array' key");
    assert!(has_key("array2"), "Expected 'array2' key");
    assert!(has_key("complicated"), "Expected 'complicated' key");
    assert!(has_key("typed_values"), "Expected 'typed_values' key");

    // Verify types
    let get_entry = |key: &str| entries.iter().find(|e| e.key == key);

    // hello should be PandocInlines (parsed from string)
    let hello = get_entry("hello").expect("hello not found");
    assert!(
        matches!(hello.value.value, ConfigValueKind::PandocInlines(_)),
        "hello should be PandocInlines, got {:?}",
        hello.value.value
    );

    // array should be Array
    let array = get_entry("array").expect("array not found");
    assert!(
        matches!(array.value.value, ConfigValueKind::Array(_)),
        "array should be Array, got {:?}",
        array.value.value
    );

    // array2 should be Array
    let array2 = get_entry("array2").expect("array2 not found");
    assert!(
        matches!(array2.value.value, ConfigValueKind::Array(_)),
        "array2 should be Array, got {:?}",
        array2.value.value
    );

    // complicated should be PandocInlines (parsed from string)
    let complicated = get_entry("complicated").expect("complicated not found");
    assert!(
        matches!(complicated.value.value, ConfigValueKind::PandocInlines(_)),
        "complicated should be PandocInlines, got {:?}",
        complicated.value.value
    );

    // typed_values should be Array
    let typed_values = get_entry("typed_values").expect("typed_values not found");
    assert!(
        matches!(typed_values.value.value, ConfigValueKind::Array(_)),
        "typed_values should be Array, got {:?}",
        typed_values.value.value
    );
}

#[test]
fn test_yaml_tagged_strings() {
    // Test that YAML tags (!path, !glob, !str) produce correct ConfigValue variants
    let config = read_document_meta("tests/yaml-tagged-strings.qmd");

    // Extract entries from ConfigValue
    let entries = if let ConfigValueKind::Map(entries) = &config.value {
        entries
    } else {
        panic!("Expected Map");
    };

    let get_entry = |key: &str| entries.iter().find(|e| e.key == key);

    // Check plain_path - should be Path variant
    let plain_path = get_entry("plain_path").expect("plain_path not found");
    if let ConfigValueKind::Path(path) = &plain_path.value.value {
        assert_eq!(path, "images/neovim-*.png");
    } else {
        panic!(
            "Expected Path for plain_path, got: {:?}",
            plain_path.value.value
        );
    }

    // Check glob_pattern - should be Glob variant
    let glob_pattern = get_entry("glob_pattern").expect("glob_pattern not found");
    if let ConfigValueKind::Glob(glob) = &glob_pattern.value.value {
        assert_eq!(glob, "posts/*/index.qmd");
    } else {
        panic!(
            "Expected Glob for glob_pattern, got: {:?}",
            glob_pattern.value.value
        );
    }

    // Check literal_string - should be Scalar(String), not parsed as markdown
    let literal_string = get_entry("literal_string").expect("literal_string not found");
    if let ConfigValueKind::Scalar {
        yaml: yaml_rust2::Yaml::String(s),
        ..
    } = &literal_string.value.value
    {
        assert_eq!(s, "_foo_.py");
    } else {
        panic!(
            "Expected Scalar(String) for literal_string, got: {:?}",
            literal_string.value.value
        );
    }

    // Check regular_markdown - should be PandocInlines with Emph element
    let regular_markdown = get_entry("regular_markdown").expect("regular_markdown not found");
    if let ConfigValueKind::PandocInlines(inlines) = &regular_markdown.value.value {
        let has_emph = inlines
            .iter()
            .any(|inline| matches!(inline, Inline::Emph(_)));
        assert!(
            has_emph,
            "regular_markdown should have Emph element from *emphasis*"
        );
    } else {
        panic!(
            "Expected PandocInlines for regular_markdown, got: {:?}",
            regular_markdown.value.value
        );
    }
}

#[test]
fn test_yaml_markdown_parse_behavior() {
    // Test how untagged strings that contain special characters are handled
    let config = read_document_meta("tests/yaml-markdown-parse-failure.qmd");

    // Extract entries from ConfigValue
    let entries = if let ConfigValueKind::Map(entries) = &config.value {
        entries
    } else {
        panic!("Expected Map");
    };

    let get_entry = |key: &str| entries.iter().find(|e| e.key == key);

    // untagged_path: posts/*/index.qmd
    // This should either:
    // 1. Parse successfully as markdown (PandocInlines with text content)
    // 2. Fail and be wrapped in error span (PandocInlines with Span containing yaml-markdown-syntax-error)
    let untagged_path = get_entry("untagged_path").expect("untagged_path not found");
    assert!(
        matches!(untagged_path.value.value, ConfigValueKind::PandocInlines(_)),
        "untagged_path should be PandocInlines, got: {:?}",
        untagged_path.value.value
    );

    // another_glob: images/*.png
    let another_glob = get_entry("another_glob").expect("another_glob not found");
    assert!(
        matches!(another_glob.value.value, ConfigValueKind::PandocInlines(_)),
        "another_glob should be PandocInlines, got: {:?}",
        another_glob.value.value
    );

    // underscore_file: _foo_.py - should parse as markdown with Emph from _foo_
    let underscore_file = get_entry("underscore_file").expect("underscore_file not found");
    if let ConfigValueKind::PandocInlines(inlines) = &underscore_file.value.value {
        let has_emph = inlines
            .iter()
            .any(|inline| matches!(inline, Inline::Emph(_)));
        assert!(
            has_emph,
            "underscore_file should have Emph element from _foo_"
        );
    } else {
        panic!(
            "Expected PandocInlines for underscore_file, got: {:?}",
            underscore_file.value.value
        );
    }
}

/// Read an in-memory document's metadata through the qmd reader.
fn read_meta_from(content: &str) -> ConfigValue {
    let mut sink = std::io::sink();
    let (doc, _context, _warnings) =
        readers::qmd::read(content.as_bytes(), false, "doc.qmd", &mut sink, true, None)
            .unwrap_or_else(|errors| panic!("failed to read the document: {errors:#?}"));
    doc.meta
}

/// bd-hcyzeuc2: option lists for external tools are machine-facing. Read as
/// markdown, smart typography turned `--debug` into `–debug` (U+2013) before
/// it reached `texindy`, and `--usermode` and `--repository` the same way.
#[test]
fn option_lists_for_external_tools_stay_literal() {
    let content = "---\n\
latex-makeindex: texindy\n\
latex-makeindex-opts: [\"--debug\", \"markup\"]\n\
latex-tlmgr-opts: [\"--repository\", \"https://example.org/tlnet\", \"--usermode\"]\n\
pdf-engine-opts: [\"--shell-escape\"]\n\
pdf-engine-opt: \"--output-directory\"\n\
format:\n  pdf:\n    latex-makeindex-opts: [\"--debug\"]\n    latex-tlmgr-opts: [\"--usermode\"]\n    pdf-engine-opts: [\"--shell-escape\"]\n\
---\n\nBody -- text.\n";
    let meta = read_meta_from(content);
    let plain = |value: Option<&ConfigValue>| -> Vec<String> {
        let value = value.expect("key present");
        match value.as_array() {
            Some(items) => items.iter().filter_map(|v| v.as_plain_text()).collect(),
            None => vec![value.as_plain_text().expect("a string")],
        }
    };
    assert_eq!(plain(meta.get("latex-makeindex")), ["texindy"]);
    assert_eq!(
        plain(meta.get("latex-makeindex-opts")),
        ["--debug", "markup"]
    );
    assert_eq!(
        plain(meta.get("latex-tlmgr-opts")),
        ["--repository", "https://example.org/tlnet", "--usermode"]
    );
    assert_eq!(plain(meta.get("pdf-engine-opts")), ["--shell-escape"]);
    assert_eq!(plain(meta.get("pdf-engine-opt")), ["--output-directory"]);
    let pdf = meta
        .get("format")
        .and_then(|f| f.get("pdf"))
        .expect("format.pdf");
    assert_eq!(plain(pdf.get("latex-makeindex-opts")), ["--debug"]);
    assert_eq!(plain(pdf.get("latex-tlmgr-opts")), ["--usermode"]);
    assert_eq!(plain(pdf.get("pdf-engine-opts")), ["--shell-escape"]);
    // Prose keys still get smart typography.
    let prose = read_meta_from("---\ntitle: \"A -- B\"\n---\n\nx\n");
    assert_eq!(
        prose.get("title").unwrap().as_plain_text().unwrap(),
        "A – B"
    );
}
