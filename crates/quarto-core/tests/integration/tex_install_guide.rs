//! Plan 10.2: the TeX installation guide page exists, is in the sidebar, and covers the
//! setups and tools the plan lists. The page is user documentation, so these checks pin the
//! vocabulary the diagnostics and the code agree on, not its prose.

use std::path::PathBuf;

fn docs(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_guide_is_in_the_sidebar() {
    let sidebar = docs("_quarto.yml");
    assert!(
        sidebar.contains("guides/formats/pdf/installing-tex.qmd"),
        "docs/_quarto.yml lists the page"
    );
}

#[test]
fn the_guide_covers_each_supported_setup_and_tool() {
    let page = docs("guides/formats/pdf/installing-tex.qmd");
    for needle in [
        "TINYTEX_DIR",
        "latex-tinytex",
        "latex-auto-install",
        "latex-tlmgr-opts",
        "~/Library/TinyTeX",
        "~/.TinyTeX",
        "%APPDATA%",
        "MiKTeX",
        "engine-only",
        "rsvg-convert",
        "use-rsvg-convert",
        "tectonic",
        "context --version",
        "tlmgr",
        "biber --version",
        "fmtutil",
        "Q-28-7",
    ] {
        assert!(page.contains(needle), "the guide mentions `{needle}`");
    }
    for reason in ["failed", "disabled", "no-match", "too-old"] {
        assert!(page.contains(reason), "the guide names reason `{reason}`");
    }
}

#[test]
fn the_error_pages_point_at_the_guide() {
    for code in ["Q-28-4", "Q-28-5", "Q-28-7"] {
        let page = docs(&format!("errors/tex/{code}.qmd"));
        assert!(
            page.contains("installing-tex.qmd"),
            "{code} links the guide page"
        );
    }
}
