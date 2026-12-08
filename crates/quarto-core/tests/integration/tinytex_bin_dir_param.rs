//! Plan 6.4: the `TinyTexBinDir` param reaches the vendored Lua.
//!
//! No `q2 render` surface can show it: user and extension filters run in
//! pampa's Lua, whose `quarto.paths` has only `typst()`; the vendored
//! `init.lua` (the `quarto.paths.tinytex_bin_dir()` accessor) loads only in
//! the real-Pandoc leg. So these tests build the real `QUARTO_FILTER_PARAMS`
//! blob through the production pipeline and run real Pandoc with the
//! vendored datadir and a probe filter that calls the accessor.

use std::path::Path;

use quarto_core::pandoc_filters::bundle::extract_share_tree;
use quarto_core::pandoc_filters::params_codec::encode_params_blob;

use super::pandoc_shim::build_ast_and_params_from_content;

const PROBE: &str = r#"return {{ Pandoc = function(doc)
  doc.blocks:insert(pandoc.Para({pandoc.Str('TinyTexBinDir=[' .. tostring(quarto.paths.tinytex_bin_dir()) .. ']')}))
  return doc
end }}"#;

/// Runs the probe under real Pandoc; returns the value between the brackets.
fn probed_value() -> String {
    let (ast_json, params_json) =
        build_ast_and_params_from_content("probe.qmd", b"---\ntitle: T\n---\n\nHello.\n");
    let share_dir = tempfile::tempdir().unwrap();
    extract_share_tree(share_dir.path()).unwrap();
    let share = share_dir.path();
    std::fs::write(share.join("input.json"), ast_json).unwrap();
    std::fs::write(share.join("probe.lua"), PROBE).unwrap();
    let out = std::process::Command::new("pandoc")
        .args(["-f", "json", "-t", "plain", "--data-dir"])
        .arg(share.join("pandoc").join("datadir"))
        .arg("-L")
        .arg(share.join("probe.lua"))
        .arg(share.join("input.json"))
        .env("QUARTO_SHARE_PATH", share)
        .env("QUARTO_FILTER_PARAMS", encode_params_blob(&params_json))
        .output()
        .expect("failed to execute pandoc");
    assert!(
        out.status.success(),
        "pandoc failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let start = text.find("TinyTexBinDir=[").expect("probe output") + "TinyTexBinDir=[".len();
    let end = text[start..].find(']').expect("closing bracket") + start;
    text[start..end].to_string()
}

fn fake_tinytex(root: &Path) -> std::path::PathBuf {
    let bin = root.join("bin").join("fake-arch");
    std::fs::create_dir_all(&bin).unwrap();
    let tlmgr = bin.join(if cfg!(windows) { "tlmgr.bat" } else { "tlmgr" });
    std::fs::write(&tlmgr, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tlmgr, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    bin
}

#[test]
fn filled_when_a_tinytex_exists() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fake_tinytex(tmp.path());
    // SAFETY: one test per process under nextest; set before the first read.
    unsafe { std::env::set_var("TINYTEX_DIR", tmp.path()) };
    assert_eq!(Path::new(&probed_value()), bin);
}

#[test]
fn empty_when_no_tinytex_is_found() {
    let tmp = tempfile::tempdir().unwrap();
    // SAFETY: as above.
    unsafe { std::env::set_var("TINYTEX_DIR", tmp.path()) };
    assert_eq!(probed_value(), "");
}
