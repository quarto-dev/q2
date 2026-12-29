//! WASM integration tests for Lua filter and shortcode infrastructure.
//!
//! These tests verify that the restricted Lua stdlib setup, synthetic io/os
//! modules, and filter/shortcode execution work correctly when compiled to
//! the real wasm32 target.
//!
//! **When to add tests here:** Only when modifying WASM-specific code paths:
//! - The #[cfg(target_arch = "wasm32")] blocks in filter.rs / shortcode.rs
//! - io_wasm.rs (synthetic io module)
//! - os_wasm.rs (synthetic os module)
//!
//! Native filter logic is tested comprehensively by the existing native tests.
//! These WASM tests are smoke tests of the target-specific setup.
//!
//! **How to run:** (Linux/macOS only, requires nightly + Clang + wasm-sysroot)
//! ```text
//! CC_wasm32_unknown_unknown=clang \
//! CFLAGS_wasm32_unknown_unknown="-isystem $PWD/crates/wasm-quarto-hub-client/wasm-sysroot -fno-builtin" \
//! cargo test -p pampa --test wasm_lua --target wasm32-unknown-unknown \
//!   --no-default-features --features lua-filter -Zbuild-std=std,panic_unwind,panic_abort
//! ```

#![cfg(all(target_arch = "wasm32", feature = "lua-filter"))]

// Link the C stdlib shims (malloc, fprintf, snprintf, etc.) needed by
// tree-sitter and Lua on wasm32-unknown-unknown.
extern crate wasm_c_shim;

use wasm_bindgen_test::*;

// ============================================================================
// Test 1: Restricted Lua VM creation
// ============================================================================

/// Verify that a restricted Lua VM (matching the wasm32 stdlib set) can be
/// created and can evaluate basic expressions.
#[wasm_bindgen_test]
fn restricted_lua_vm_creation() {
    use mlua::{Lua, StdLib};

    let libs = StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH;
    let lua =
        Lua::new_with(libs, mlua::LuaOptions::default()).expect("Failed to create restricted Lua");

    let result: i64 = lua.load("return 1 + 1").eval().expect("eval failed");
    assert_eq!(result, 2);

    // Verify string library is available
    let upper: String = lua
        .load(r#"return string.upper("hello")"#)
        .eval()
        .expect("string.upper failed");
    assert_eq!(upper, "HELLO");
}

// ============================================================================
// Test 2: Filter execution through WASM code path
// ============================================================================

/// Run a Lua filter through the real WASM code path: restricted VM + synthetic
/// io/os + filter execution. Uses WasmRuntime with a filter file in the VFS.
#[wasm_bindgen_test]
async fn filter_execution_wasm() {
    use pampa::lua::apply_lua_filters;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use pampa::pandoc::{ASTContext, Block, Inline, Pandoc, Paragraph, Str};
    use std::path::PathBuf;
    use std::sync::Arc;

    // Set up VFS with a simple uppercase filter
    let mut vfs = VirtualFileSystem::new();
    vfs.add_file(
        std::path::Path::new("/project/uppercase.lua"),
        br#"
function Str(elem)
    return pandoc.Str(elem.text:upper())
end
"#
        .to_vec(),
    );

    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> = Arc::new(WasmRuntime::with_vfs(vfs));

    // Build a minimal Pandoc document with one paragraph containing "hello"
    let pandoc = Pandoc {
        meta: quarto_pandoc_types::ConfigValue::default(),
        blocks: vec![Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "hello".to_string(),
                source_info: quarto_source_map::SourceInfo::for_test(),
            })],
            source_info: quarto_source_map::SourceInfo::for_test(),
        })],
    };
    let context = ASTContext::new();

    let output = apply_lua_filters(
        pandoc,
        context,
        &[PathBuf::from("/project/uppercase.lua")],
        "html",
        runtime,
        None,
    )
    .await
    .expect("filter execution failed");

    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );

    // Verify the filter uppercased the text
    match &output.pandoc.blocks[0] {
        Block::Paragraph(p) => match &p.content[0] {
            Inline::Str(s) => assert_eq!(s.text, "HELLO"),
            other => panic!("Expected Str, got {other:?}"),
        },
        other => panic!("Expected Paragraph, got {other:?}"),
    }
}

// ============================================================================
// Scoped require + resolve_path contract on WASM (GH #587 / GH #588)
// ============================================================================

/// A filter loads a sibling module with the scoped `require` through the
/// VFS, and `quarto.utils.resolve_path` inside that module resolves against
/// the extension root under the `/project/` prefix — the script-dir
/// contract (quarto_api.rs) on the WASM path.
#[wasm_bindgen_test]
async fn scoped_require_and_resolve_path_wasm() {
    use pampa::lua::apply_lua_filters;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use pampa::pandoc::{ASTContext, Block, Inline, Pandoc, Paragraph, Str};
    use std::path::PathBuf;
    use std::sync::Arc;

    let mut vfs = VirtualFileSystem::new();
    vfs.add_file(
        std::path::Path::new("/project/_extensions/fr/_modules/greet.lua"),
        br#"
return {
  greeting = "greet-module-loaded",
  resolved = quarto.utils.resolve_path("_modules/greet.lua"),
}
"#
        .to_vec(),
    );
    vfs.add_file(
        std::path::Path::new("/project/_extensions/fr/fr.lua"),
        br#"
local top = quarto.utils.resolve_path("_modules/greet.lua")
local mod = require("_modules/greet")
local verdict
if top == "/project/_extensions/fr/_modules/greet.lua"
    and mod.resolved == top
    and mod.greeting == "greet-module-loaded" then
  verdict = "REQUIRE-RESOLVE-OK"
else
  verdict = "MISMATCH:" .. tostring(top) .. "|" .. tostring(mod.resolved)
end

function Str(elem)
    return pandoc.Str(verdict)
end
"#
        .to_vec(),
    );

    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> = Arc::new(WasmRuntime::with_vfs(vfs));

    let pandoc = Pandoc {
        meta: quarto_pandoc_types::ConfigValue::default(),
        blocks: vec![Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "hello".to_string(),
                source_info: quarto_source_map::SourceInfo::for_test(),
            })],
            source_info: quarto_source_map::SourceInfo::for_test(),
        })],
    };
    let context = ASTContext::new();

    let output = apply_lua_filters(
        pandoc,
        context,
        &[PathBuf::from("/project/_extensions/fr/fr.lua")],
        "html",
        runtime,
        None,
    )
    .await
    .expect("filter execution failed");

    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );

    match &output.pandoc.blocks[0] {
        Block::Paragraph(p) => match &p.content[0] {
            Inline::Str(s) => assert_eq!(s.text, "REQUIRE-RESOLVE-OK"),
            other => panic!("Expected Str, got {other:?}"),
        },
        other => panic!("Expected Paragraph, got {other:?}"),
    }
}

// ============================================================================
// Doc-level handlers (function Meta / function Pandoc) on WASM
// ============================================================================

/// Smoke test for bd-2llqjsms/bd-a9g50za2: the Meta and Pandoc handlers
/// run on wasm32 with the ConfigValue marshaling round-trip.
#[wasm_bindgen_test]
async fn doc_level_handlers_wasm() {
    use pampa::lua::apply_lua_filters;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use pampa::pandoc::{ASTContext, Block, Inline, Pandoc, Paragraph, Str};
    use quarto_pandoc_types::ConfigValueKind;
    use std::path::PathBuf;
    use std::sync::Arc;

    let mut vfs = VirtualFileSystem::new();
    vfs.add_file(
        std::path::Path::new("/project/doc_handlers.lua"),
        br#"
function Meta(meta)
    meta.stage = 'meta-ran'
    return meta
end
function Pandoc(doc)
    doc.meta.stage = tostring(doc.meta.stage) .. '+pandoc'
    return doc
end
"#
        .to_vec(),
    );

    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> = Arc::new(WasmRuntime::with_vfs(vfs));
    let pandoc = Pandoc {
        meta: quarto_pandoc_types::ConfigValue::default(),
        blocks: vec![Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "hello".to_string(),
                source_info: quarto_source_map::SourceInfo::for_test(),
            })],
            source_info: quarto_source_map::SourceInfo::for_test(),
        })],
    };
    let context = ASTContext::new();

    let output = apply_lua_filters(
        pandoc,
        context,
        &[PathBuf::from("/project/doc_handlers.lua")],
        "html",
        runtime,
        None,
    )
    .await
    .expect("filter execution failed");

    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );
    // Typewise order: Meta ran, then Pandoc saw and extended its value.
    match &output.pandoc.meta.value {
        ConfigValueKind::Map(entries) => {
            let stage = entries
                .iter()
                .find(|e| e.key == "stage")
                .expect("stage key missing");
            match &stage.value.value {
                ConfigValueKind::Scalar {
                    yaml: yaml_rust2::Yaml::String(s),
                    ..
                } => {
                    assert_eq!(s, "meta-ran+pandoc")
                }
                other => panic!("expected string scalar, got {other:?}"),
            }
        }
        other => panic!("expected Map meta, got {other:?}"),
    }
}

// ============================================================================
// Test 3: Shortcode engine initialization on WASM
// ============================================================================

/// Verify that LuaShortcodeEngine::new() succeeds on WASM (creates restricted
/// VM, registers synthetic io/os, sets up pandoc/quarto namespaces).
#[wasm_bindgen_test]
fn shortcode_engine_init_wasm() {
    use pampa::lua::LuaShortcodeEngine;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use std::sync::Arc;

    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> =
        Arc::new(WasmRuntime::with_vfs(VirtualFileSystem::new()));

    let _engine =
        LuaShortcodeEngine::new("html", runtime).expect("shortcode engine creation failed");
}

// ============================================================================
// Test 3c: `quarto.include` reads through the VFS
// ============================================================================

/// `quarto.include(file, params)` resolves relative to the running script
/// and reads through the runtime, so a filter on the hub client includes a
/// `.lua` partial with params and a `.md` partial from the virtual
/// filesystem (bd-76ogq4ew, phase 3).
#[wasm_bindgen_test]
async fn quarto_include_wasm() {
    use pampa::lua::apply_lua_filters_with;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use pampa::pandoc::{ASTContext, Block, Inline, Pandoc, Paragraph, Str};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    let mut vfs = VirtualFileSystem::new();
    vfs.add_file(
        Path::new("/project/partials/card.lua"),
        b"local p = ...\nreturn pandoc.Para({ pandoc.Str(p.title) })".to_vec(),
    );
    vfs.add_file(
        Path::new("/project/partials/note.md"),
        b"From *markdown*.\n".to_vec(),
    );
    vfs.add_file(
        Path::new("/project/filter.lua"),
        br#"
function Pandoc(doc)
    local blocks = pandoc.Blocks({})
    blocks:extend(quarto.include("partials/card.lua", { title = "included-lua" }))
    blocks:extend(quarto.include("partials/note.md"))
    doc.blocks = blocks
    return doc
end
"#
        .to_vec(),
    );

    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> = Arc::new(WasmRuntime::with_vfs(vfs));
    let pandoc = Pandoc {
        meta: quarto_pandoc_types::ConfigValue::default(),
        blocks: vec![Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "hello".to_string(),
                source_info: quarto_source_map::SourceInfo::for_test(),
            })],
            source_info: quarto_source_map::SourceInfo::for_test(),
        })],
    };
    let output = apply_lua_filters_with(
        pandoc,
        ASTContext::new(),
        &[PathBuf::from("/project/filter.lua")],
        "html",
        runtime,
        None,
        &pampa::lua::LuaOptions::default(),
    )
    .await
    .expect("filter runs");
    assert_eq!(output.pandoc.blocks.len(), 2, "{:?}", output.pandoc.blocks);
    let text = format!("{:?}", output.pandoc.blocks);
    assert!(text.contains("included-lua"), "{text}");
    assert!(text.contains("markdown"), "{text}");
}

// ============================================================================
// Test 3a: quarto.brand in the filter environment (GH #1737)
// ============================================================================

#[wasm_bindgen_test]
async fn quarto_brand_wasm() {
    use pampa::lua::apply_lua_filters_with;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use pampa::lua::{HostBrand, HostBrandMode, LuaOptions};
    use pampa::pandoc::{ASTContext, Pandoc};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    let mut vfs = VirtualFileSystem::new();
    vfs.add_file(
        Path::new("/project/filter.lua"),
        br#"
function Pandoc(doc)
    assert(quarto.brand.has_mode("light") and not quarto.brand.has_mode("dark"))
    doc.blocks = { pandoc.Para(quarto.brand.get_color("light", "primary")) }
    return doc
end
"#
        .to_vec(),
    );
    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> = Arc::new(WasmRuntime::with_vfs(vfs));
    let mut options = LuaOptions::default();
    options.host.brand = Some(Arc::new(HostBrand {
        light: Some(HostBrandMode {
            color: [("primary".to_string(), Ok("#b22222".to_string()))].into(),
            ..Default::default()
        }),
        dark: None,
    }));
    let pandoc = Pandoc {
        meta: quarto_pandoc_types::ConfigValue::default(),
        blocks: vec![],
    };
    let output = apply_lua_filters_with(
        pandoc,
        ASTContext::new(),
        &[PathBuf::from("/project/filter.lua")],
        "html",
        runtime,
        None,
        &options,
    )
    .await
    .expect("filter runs");
    let text = format!("{:?}", output.pandoc.blocks);
    assert!(text.contains("#b22222"), "{text}");
}

// ============================================================================
// Test 3b: a source dialect module loaded through `require` from the VFS
// ============================================================================

/// The scoped `require` loads a registered dialect's `.ext` file from the
/// virtual filesystem, compiles it through the dialect, and prefers it over
/// a `.lua` of the same stem (bd-76ogq4ew). Uses a toy dialect so the test
/// stays inside pampa; q2 registers lmd the same way.
#[wasm_bindgen_test]
async fn dialect_module_require_wasm() {
    use pampa::dialect::{DialectError, SourceDialect};
    use pampa::lua::apply_lua_filters_with;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use pampa::pandoc::{ASTContext, Block, Inline, Pandoc, Paragraph, Str};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    struct Shout;
    impl SourceDialect for Shout {
        fn name(&self) -> &str {
            "shout"
        }
        fn extension(&self) -> &str {
            "shout"
        }
        fn compile(&self, source: &str, _path: &Path) -> Result<String, DialectError> {
            Ok(source.replace("SHOUT ", "return string.upper("))
        }
    }

    let mut vfs = VirtualFileSystem::new();
    vfs.add_file(
        Path::new("/project/mods/greet.shout"),
        br#"SHOUT "from-dialect")"#.to_vec(),
    );
    vfs.add_file(
        Path::new("/project/mods/greet.lua"),
        br#"return "from-stale-lua""#.to_vec(),
    );
    vfs.add_file(
        Path::new("/project/filter.lua"),
        br#"
local greet = require("mods/greet")
function Str(elem)
    return pandoc.Str(greet)
end
"#
        .to_vec(),
    );

    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> = Arc::new(WasmRuntime::with_vfs(vfs));
    let pandoc = Pandoc {
        meta: quarto_pandoc_types::ConfigValue::default(),
        blocks: vec![Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "hello".to_string(),
                source_info: quarto_source_map::SourceInfo::for_test(),
            })],
            source_info: quarto_source_map::SourceInfo::for_test(),
        })],
    };

    let options =
        pampa::lua::LuaOptions::with_dialects(vec![Arc::new(Shout) as Arc<dyn SourceDialect>]);
    let output = apply_lua_filters_with(
        pandoc,
        ASTContext::new(),
        &[PathBuf::from("/project/filter.lua")],
        "html",
        runtime,
        None,
        &options,
    )
    .await
    .expect("filter execution failed");

    let Block::Paragraph(p) = &output.pandoc.blocks[0] else {
        panic!("expected a paragraph");
    };
    let Inline::Str(s) = &p.content[0] else {
        panic!("expected a Str");
    };
    assert_eq!(s.text, "FROM-DIALECT");
    // The shadowed .lua beside the dialect source is a warning.
    assert_eq!(output.diagnostics.len(), 1, "{:?}", output.diagnostics);
    assert!(
        output.diagnostics[0].title.contains("greet.shout")
            && output.diagnostics[0].title.contains("greet.lua"),
        "{:?}",
        output.diagnostics
    );
}

// ============================================================================
// Test 4: Error handling (panic_unwind works)
// ============================================================================

/// Verify that Lua errors produce Err results rather than WASM traps.
/// This validates that -Zbuild-std=std,panic_unwind,panic_abort is working correctly.
#[wasm_bindgen_test]
fn lua_error_handling() {
    use mlua::{Lua, StdLib};

    let libs = StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH;
    let lua =
        Lua::new_with(libs, mlua::LuaOptions::default()).expect("Failed to create restricted Lua");

    let result = lua.load("error('test error')").exec();
    assert!(result.is_err(), "expected Lua error, got Ok");

    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("test error"),
        "error message should contain 'test error', got: {err_msg}"
    );
}

// ============================================================================
// Test 5: Synthetic io module is registered in filter execution
// ============================================================================

/// Verify that the synthetic io module (io.open, io.type) is registered when
/// filters execute on wasm32. Uses a filter that asserts these globals exist.
#[wasm_bindgen_test]
async fn synthetic_io_available_in_filters() {
    use pampa::lua::apply_lua_filters;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use pampa::pandoc::{ASTContext, Block, Inline, Pandoc, Paragraph, Str};
    use std::path::PathBuf;
    use std::sync::Arc;

    let mut vfs = VirtualFileSystem::new();
    vfs.add_file(
        std::path::Path::new("/project/check_io.lua"),
        br#"
-- Para runs for the test doc's Paragraph, so the assertions are
-- exercised. (Doc-level handlers are covered by the dedicated
-- doc_level_handlers_wasm smoke test.)
function Para(el)
    assert(type(io) == "table", "io should be a table")
    assert(type(io.open) == "function", "io.open should be a function")
    assert(type(io.type) == "function", "io.type should be a function")
    return el
end
"#
        .to_vec(),
    );

    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> = Arc::new(WasmRuntime::with_vfs(vfs));

    let pandoc = Pandoc {
        meta: quarto_pandoc_types::ConfigValue::default(),
        blocks: vec![Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "test".to_string(),
                source_info: quarto_source_map::SourceInfo::for_test(),
            })],
            source_info: quarto_source_map::SourceInfo::for_test(),
        })],
    };

    let output = apply_lua_filters(
        pandoc,
        ASTContext::new(),
        &[PathBuf::from("/project/check_io.lua")],
        "html",
        runtime,
        None,
    )
    .await
    .expect("filter with io checks failed — synthetic io may not be registered");

    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );
}

// ============================================================================
// Test 6: Synthetic os module is registered in filter execution
// ============================================================================

/// Verify that the synthetic os module (os.time, os.clock, os.difftime,
/// os.getenv) is
/// registered when filters execute on wasm32.
#[wasm_bindgen_test]
async fn synthetic_os_available_in_filters() {
    use pampa::lua::apply_lua_filters;
    use pampa::lua::runtime::{VirtualFileSystem, WasmRuntime};
    use pampa::pandoc::{ASTContext, Block, Inline, Pandoc, Paragraph, Str};
    use std::path::PathBuf;
    use std::sync::Arc;

    let mut vfs = VirtualFileSystem::new();
    vfs.add_file(
        std::path::Path::new("/project/check_os.lua"),
        br#"
-- Para, not Pandoc; see synthetic_io_available_in_filters.
function Para(el)
    assert(type(os) == "table", "os should be a table")
    assert(type(os.time) == "function", "os.time should be a function")
    assert(type(os.clock) == "function", "os.clock should be a function")
    assert(type(os.difftime) == "function", "os.difftime should be a function")
    -- os.getenv is runtime-backed (nothing in the browser) unless the host
    -- supplies an environment snapshot (GH #939).
    assert(type(os.getenv) == "function", "os.getenv should be a function")
    assert(os.getenv("QUARTO_PROFILE") == nil, "no environment in the browser")
    -- with_environment is a per-state overlay, so it works without a process
    -- environment; os.getenv and pandoc.system.environment both read it.
    local seen, listed
    pandoc.system.with_environment({ Q2_WASM = "x" }, function()
        seen = os.getenv("Q2_WASM")
        listed = pandoc.system.environment().Q2_WASM
    end)
    assert(seen == "x", "os.getenv should see the overlay")
    assert(listed == "x", "pandoc.system.environment should see the overlay")
    assert(os.getenv("Q2_WASM") == nil, "the overlay should end with the callback")
    -- with_working_directory is per-state too, and io.open follows it.
    pandoc.system.with_working_directory("/project", function()
        assert(pandoc.system.get_working_directory() == "/project", "cwd should move")
        local f = assert(io.open("check_os.lua"), "io.open should resolve against it")
        f:close()
    end)
    -- os.exit is the document-failing replacement, not absent (GH #941).
    assert(type(os.exit) == "function", "os.exit should be a function")
    assert(pcall(os.exit, 1) == false, "os.exit should raise, not return")
    return el
end
"#
        .to_vec(),
    );

    let runtime: Arc<dyn pampa::lua::runtime::SystemRuntime> = Arc::new(WasmRuntime::with_vfs(vfs));

    let pandoc = Pandoc {
        meta: quarto_pandoc_types::ConfigValue::default(),
        blocks: vec![Block::Paragraph(Paragraph {
            content: vec![Inline::Str(Str {
                text: "test".to_string(),
                source_info: quarto_source_map::SourceInfo::for_test(),
            })],
            source_info: quarto_source_map::SourceInfo::for_test(),
        })],
    };

    let output = apply_lua_filters(
        pandoc,
        ASTContext::new(),
        &[PathBuf::from("/project/check_os.lua")],
        "html",
        runtime,
        None,
    )
    .await
    .expect("filter with os checks failed — synthetic os may not be registered");

    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );
}
