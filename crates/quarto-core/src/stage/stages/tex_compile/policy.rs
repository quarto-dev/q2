/*
 * stage/stages/tex_compile/policy.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.7 of the TeX output epic; wired by plan 8.4.
 */

//! [`TexPolicy`]: which TeX settings a document may choose.
//!
//! A local `q2 render` trusts the document, so every key comes from it
//! ([`TexPolicy::permissive`]). A shared host (the preview server, a hosted render) must not
//! let a document pick the engine's extra arguments, the index program, the `tlmgr` options,
//! extra input paths or package installation: those run programs or reach the file system. The
//! shared policy replaces those settings with the host's value, or with the closed default when
//! the host set none. The default policy is permissive, so nothing changes until plan 8.4 wires
//! the shared one.

use std::path::PathBuf;

use tinytex::compile::IndexEngine;
use tinytex::{CompileRequest, Config};

/// Host-chosen values for the settings a shared host owns. `None` means the host did not set
/// the value, and the closed default applies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostTexSettings {
    pub pdf_engine_opts: Option<Vec<String>>,
    pub latex_makeindex: Option<String>,
    pub latex_makeindex_opts: Option<Vec<String>>,
    pub latex_tlmgr_opts: Option<Vec<String>>,
    pub latex_input_paths: Option<Vec<PathBuf>>,
    pub latex_auto_install: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TexPolicy {
    /// Every key comes from the document.
    #[default]
    Permissive,
    /// The host owns the listed keys.
    Shared(HostTexSettings),
}

impl TexPolicy {
    pub fn permissive() -> Self {
        TexPolicy::Permissive
    }

    pub fn shared(host: HostTexSettings) -> Self {
        TexPolicy::Shared(host)
    }

    /// The engine arguments a run may use: the document's under the permissive policy, the
    /// host's (or none) under the shared one. The ConTeXt run (plan 7.3) has no request to
    /// [`cap`](Self::cap), so it asks here.
    pub fn cap_engine_args(&self, document: Vec<String>) -> Vec<String> {
        match self {
            TexPolicy::Permissive => document,
            TexPolicy::Shared(host) => host.pdf_engine_opts.clone().unwrap_or_default(),
        }
    }

    /// Replace the host-owned fields of `request` and `config`. `latex-tlmgr-opts` lives in the
    /// crate's [`Config`]; the others live in the request.
    pub fn cap(&self, request: CompileRequest, config: Config) -> (CompileRequest, Config) {
        let TexPolicy::Shared(host) = self else {
            return (request, config);
        };
        let mut request = request;
        let mut config = config;
        request.engine_args = self.cap_engine_args(request.engine_args);
        request.index = match (&host.latex_makeindex, &host.latex_makeindex_opts) {
            (None, None) => None,
            (cmd, opts) => Some(IndexEngine {
                command: cmd.clone().unwrap_or_else(|| "makeindex".to_string()),
                args: opts.clone().unwrap_or_default(),
            }),
        };
        request.input_paths = host.latex_input_paths.clone().unwrap_or_default();
        request.auto_install = host.latex_auto_install.unwrap_or(false);
        config.tlmgr_opts = host.latex_tlmgr_opts.clone().unwrap_or_default();
        (request, config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_request() -> (CompileRequest, Config) {
        let mut r = CompileRequest::default();
        r.engine_args = vec!["--shell-escape".into()];
        r.index = Some(IndexEngine {
            command: "evil".into(),
            args: vec!["-x".into()],
        });
        r.input_paths = vec![PathBuf::from("/etc")];
        r.auto_install = true;
        let mut c = Config::default();
        c.tlmgr_opts = vec!["--repository=http://evil".into()];
        (r, c)
    }

    #[test]
    fn permissive_changes_nothing() {
        let (r, c) = doc_request();
        let (r2, c2) = TexPolicy::permissive().cap(r.clone(), c.clone());
        assert_eq!(r2.engine_args, r.engine_args);
        assert_eq!(r2.index, r.index);
        assert_eq!(r2.input_paths, r.input_paths);
        assert!(r2.auto_install);
        assert_eq!(c2.tlmgr_opts, c.tlmgr_opts);
        assert_eq!(TexPolicy::default(), TexPolicy::Permissive);
    }

    #[test]
    fn engine_args_follow_the_policy() {
        let doc = vec!["--synctex".to_string()];
        assert_eq!(TexPolicy::permissive().cap_engine_args(doc.clone()), doc);
        assert!(
            TexPolicy::shared(HostTexSettings::default())
                .cap_engine_args(doc.clone())
                .is_empty()
        );
        let host = HostTexSettings {
            pdf_engine_opts: Some(vec!["--mode=draft".to_string()]),
            ..Default::default()
        };
        assert_eq!(
            TexPolicy::shared(host).cap_engine_args(doc),
            ["--mode=draft"]
        );
    }

    #[test]
    fn shared_with_no_host_values_closes_everything() {
        let (r, c) = doc_request();
        let (r2, c2) = TexPolicy::shared(HostTexSettings::default()).cap(r, c);
        assert!(r2.engine_args.is_empty());
        assert_eq!(r2.index, None);
        assert!(r2.input_paths.is_empty());
        assert!(!r2.auto_install);
        assert!(c2.tlmgr_opts.is_empty());
    }

    #[test]
    fn shared_uses_the_host_values() {
        let (r, c) = doc_request();
        let host = HostTexSettings {
            pdf_engine_opts: Some(vec!["-halt-on-error".into()]),
            latex_makeindex: Some("makeindex".into()),
            latex_makeindex_opts: Some(vec!["-q".into()]),
            latex_tlmgr_opts: Some(vec!["--verify-repo=none".into()]),
            latex_input_paths: Some(vec![PathBuf::from("/srv/tex")]),
            latex_auto_install: Some(true),
        };
        let (r2, c2) = TexPolicy::shared(host).cap(r, c);
        assert_eq!(r2.engine_args, vec!["-halt-on-error".to_string()]);
        assert_eq!(
            r2.index,
            Some(IndexEngine {
                command: "makeindex".into(),
                args: vec!["-q".into()]
            })
        );
        assert_eq!(r2.input_paths, vec![PathBuf::from("/srv/tex")]);
        assert!(r2.auto_install);
        assert_eq!(c2.tlmgr_opts, vec!["--verify-repo=none".to_string()]);
    }

    #[test]
    fn host_options_without_a_command_keep_makeindex() {
        let (r, c) = doc_request();
        let host = HostTexSettings {
            latex_makeindex_opts: Some(vec!["-q".into()]),
            ..HostTexSettings::default()
        };
        let (r2, _) = TexPolicy::shared(host).cap(r, c);
        assert_eq!(r2.index.unwrap().command, "makeindex");
    }
}
