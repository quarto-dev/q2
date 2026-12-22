//! Plan 8.6 of the format-extensions epic: a format extension whose embedded extension was
//! installed with `q2 add --embed` (plan 4.1) renders with it (plan 1.3 reads it).

use std::process::{Command, Stdio};

use crate::add::{assert_succeeded, project, run_q2_add, stderr_str, stdout_str, tree};

const Q2_BIN: &str = env!("CARGO_BIN_EXE_q2");

const EMB_LUA: &str = r#"function Pandoc(doc)
  doc.blocks:insert(pandoc.Para({pandoc.Str("EMBEDDED-FILTER-RAN")}))
  return doc
end
"#;

#[test]
fn an_extension_embedded_by_add_renders_with_the_outer_format() {
    let source = tree(&[
        (
            "_extensions/emb/_extension.yml",
            "title: Emb\nversion: 1.0.0\ncontributes:\n  filters:\n    - emb.lua\n",
        ),
        ("_extensions/emb/emb.lua", EMB_LUA),
    ]);
    let target = project();
    let acme = target.path().join("_extensions").join("acme");
    std::fs::create_dir_all(&acme).unwrap();
    let manifest = acme.join("_extension.yml");
    let outer = "title: Acme\ncontributes:\n  formats:\n    html:\n      toc: false\n";
    std::fs::write(&manifest, outer).unwrap();
    std::fs::write(
        target.path().join("doc.qmd"),
        "---\ntitle: T\nformat: acme-html\n---\n\nBody text.\n",
    )
    .unwrap();

    let source_arg = source.path().to_str().unwrap();
    assert_succeeded(&run_q2_add(target.path(), &[source_arg, "--embed", "acme"]));
    // The author names the embedded extension only now: an outer extension that names one
    // that is not there does not load, so `--embed` cannot install into it (as in Quarto 1).
    std::fs::write(&manifest, format!("{outer}      filters:\n        - emb\n")).unwrap();

    let out = Command::new(Q2_BIN)
        .current_dir(target.path())
        .args(["render", "doc.qmd"])
        .stdin(Stdio::null())
        .output()
        .expect("spawn q2 binary");
    assert!(
        out.status.success(),
        "render failed.\nstdout: {}\nstderr: {}",
        stdout_str(&out),
        stderr_str(&out)
    );
    let html = std::fs::read_to_string(target.path().join("_site").join("doc.html")).unwrap();
    assert!(html.contains("EMBEDDED-FILTER-RAN"), "{html}");
}
