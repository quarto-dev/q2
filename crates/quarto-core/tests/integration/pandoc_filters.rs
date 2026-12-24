use std::path::Path;

/// T1.1: All import() lines in embedded filters/main.lua resolve
#[test]
fn test_embedded_filters_closure_is_complete() {
    use quarto_core::pandoc_filters::{FILTER_HOST_DIR, FILTERS_DIR};

    let main_lua = FILTERS_DIR
        .get_file("main.lua")
        .expect("main.lua not found in FILTERS_DIR");
    let content = std::str::from_utf8(main_lua.contents()).expect("main.lua is not valid UTF-8");

    // Parse all import("./X") lines
    let mut imports = Vec::new();
    let mut unresolved = Vec::new();

    for line in content.lines() {
        if let Some(path_str) = line
            .trim_start()
            .strip_prefix("import(")
            .and_then(|s| s.strip_prefix("\"./"))
            .and_then(|s| s.strip_suffix("\")"))
        {
            imports.push(path_str.to_string());

            // The host directory's files join the filters in the share tree
            if FILTERS_DIR.get_file(path_str).is_none()
                && FILTER_HOST_DIR.get_file(path_str).is_none()
            {
                unresolved.push(path_str.to_string());
            }
        }
    }

    // T1.1 revert hunk: delete or comment out the include_dir! for filters
    // That would make imports.len() == 0 and this assertion RED.
    //
    // 171, not the original 170: Task 8 added one import line
    // (`import("./quarto2-shim.lua")`) — a deliberate edit, per this test's
    // own vacuity note that the literal count must move with real changes.
    // 173 since the head refresh (QPR plan 00): Quarto 1 added the
    // `theorems` and `definitionlist` modules to `import_all.lua`. 174 with
    // GH #1649's `docx-bookmarks.lua`.
    assert_eq!(
        imports.len(),
        174,
        "Expected 174 import lines, got {}",
        imports.len()
    );
    assert_eq!(
        unresolved,
        Vec::<String>::new(),
        "Unresolved imports: {:?}",
        unresolved
    );
}

/// T1.2: All require'd modules in embedded pandoc/datadir/init.lua resolve
#[test]
fn test_embedded_datadir_requires_resolve() {
    use quarto_core::pandoc_filters::DATADIR_DIR;

    let init_lua = DATADIR_DIR
        .get_file("init.lua")
        .expect("init.lua not found in DATADIR_DIR");
    let _content = std::str::from_utf8(init_lua.contents()).expect("init.lua is not valid UTF-8");

    // The modules required in init.lua:149-154 are:
    // _format, _base64, _json, _utils, logging
    let required_modules = vec![
        "_format.lua",
        "_base64.lua",
        "_json.lua",
        "_utils.lua",
        "logging.lua",
    ];

    for module in required_modules {
        assert!(
            DATADIR_DIR.get_file(module).is_some(),
            "Required module {} not found in DATADIR_DIR",
            module
        );
    }

    // T1.2 revert hunk: delete resources/pandoc-resources/pandoc/datadir/_format.lua
    // That would make the _format.lua assertion RED
    assert!(DATADIR_DIR.get_file("_format.lua").is_some());
}

/// T1.3: the pins q2 compiles in agree with the pins the resources repo and
/// q2's pins file record.
#[test]
fn test_pins_agree_with_the_recorded_pins() {
    use quarto_core::pandoc_filters::{PANDOC_PIN, QUARTO_CLI_PIN};

    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let read = |rel: &str| -> toml::Table {
        std::fs::read_to_string(repo.join(rel))
            .unwrap_or_else(|e| panic!("could not read {rel}: {e}"))
            .parse()
            .unwrap_or_else(|e| panic!("could not parse {rel}: {e}"))
    };
    let pins = read("resources/pandoc-resources/PINS.toml");
    assert_eq!(
        pins["quarto-cli"]["commit"].as_str(),
        Some(QUARTO_CLI_PIN),
        "QUARTO_CLI_PIN must equal PINS.toml's quarto-cli.commit"
    );
    let targets = pins["pandoc"]["targets"]
        .as_array()
        .expect("pandoc.targets");
    assert!(
        targets.iter().any(|v| v.as_str() == Some(PANDOC_PIN)),
        "PANDOC_PIN {PANDOC_PIN} is not in PINS.toml's pandoc.targets"
    );
    let q2 = read("dev-docs/pandoc-resources-pins.toml");
    assert_eq!(q2["pandoc"]["version"].as_str(), Some(PANDOC_PIN));
}

/// Returns the line index (0-based) of the first line in `content` whose
/// trimmed text equals `needle` exactly, or the first line *containing*
/// `needle` if no exact match exists — used below to find both a bare
/// `tappend(...)` statement and an `import(...)` line by their full text.
fn find_line_index(content: &str, needle: &str) -> Option<usize> {
    content
        .lines()
        .position(|line| line.trim() == needle)
        .or_else(|| content.lines().position(|line| line.contains(needle)))
}

/// T8.1: the shim segment sits between `init` and `normalize` in the schema's
/// running order, and the loader registers the shim there when there is no
/// profile.
///
/// Revert hunk: moving `"shim"` in `running_order` makes this RED.
#[test]
fn test_shim_splice_position() {
    use quarto_core::pandoc_filters::FILTERS_DIR;

    let read = |name: &str| {
        let file = FILTERS_DIR
            .get_file(name)
            .unwrap_or_else(|| panic!("{name} not found in FILTERS_DIR"));
        std::str::from_utf8(file.contents()).expect("valid UTF-8")
    };
    let contract = read("modules/profile_contract.lua");
    let running = &contract[contract.find("running_order = {").expect("running_order")..];
    assert!(
        running.contains("\"init\",\n    \"shim\",\n    \"normalize\","),
        "expected init, shim, normalize adjacent in running_order"
    );
    assert!(
        read("modules/filter_loader.lua")
            .contains("add_segment(\"shim\", quarto_pandoc_shim_filters)")
    );
}

/// T8.2: the shim's `import` line sits after `ast/customnodes.lua`'s import
/// and before the last `import(` line in the file.
///
/// Revert hunk: moving `import("./quarto2-shim.lua")` to the top of the
/// import block (before `ast/customnodes.lua`) makes
/// `shim_import_idx > customnodes_import_idx` RED.
#[test]
fn test_shim_import_order() {
    use quarto_core::pandoc_filters::FILTERS_DIR;

    let main_lua = FILTERS_DIR
        .get_file("main.lua")
        .expect("main.lua not found in FILTERS_DIR");
    let content = std::str::from_utf8(main_lua.contents()).expect("main.lua is not valid UTF-8");

    let customnodes_import_idx = find_line_index(content, "import(\"./ast/customnodes.lua\")")
        .expect("ast/customnodes.lua import not found");
    let shim_import_idx = find_line_index(content, "import(\"./quarto2-shim.lua\")")
        .expect("quarto2-shim.lua import not found");
    let last_import_idx = content
        .lines()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("import("))
        .map(|(idx, _)| idx)
        .last()
        .expect("at least one import( line expected");

    assert!(
        shim_import_idx > customnodes_import_idx,
        "expected shim import ({shim_import_idx}) after customnodes import ({customnodes_import_idx})"
    );
    assert!(
        shim_import_idx <= last_import_idx,
        "expected shim import ({shim_import_idx}) at or before the last import line ({last_import_idx})"
    );
}

/// T8.3 (positive half) + T8.5: the shim defines `quarto_pandoc_shim_filters`
/// with at least one entry carrying `name` and `filter`, contains no
/// `traverse = 'topdown'`, and both places the resources repo patches for it
/// carry the `QUARTO2-PATCH` marker.
///
/// Revert hunks: adding `traverse = 'topdown'` to the shim group, or deleting
/// either marker comment, makes this RED.
#[test]
fn test_shim_group_shape_and_patch_markers() {
    use quarto_core::pandoc_filters::{FILTER_HOST_DIR, FILTERS_DIR};

    let shim_file = FILTER_HOST_DIR
        .get_file("quarto2-shim.lua")
        .expect("quarto2-shim.lua not found in FILTER_HOST_DIR");
    let shim_src =
        std::str::from_utf8(shim_file.contents()).expect("quarto2-shim.lua is not valid UTF-8");

    assert!(shim_src.contains("quarto_pandoc_shim_filters = {"));
    assert!(shim_src.contains("name = "));
    assert!(shim_src.contains("filter = "));
    assert!(
        !shim_src.contains("traverse = 'topdown'"),
        "shim group must stay bottom-up (no traverse = 'topdown')"
    );

    for name in ["main.lua", "modules/filter_loader.lua"] {
        let file = FILTERS_DIR
            .get_file(name)
            .unwrap_or_else(|| panic!("{name} not found in FILTERS_DIR"));
        let content = std::str::from_utf8(file.contents()).expect("valid UTF-8");
        let markers = content
            .lines()
            .filter(|l| l.contains("QUARTO2-PATCH (q2 pandoc-hybrid, P4)"))
            .count();
        assert_eq!(markers, 1, "expected one shim marker in {name}");
    }
}
