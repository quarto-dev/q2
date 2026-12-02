//! `PublishRenderer` — the thing a provider calls to get bytes to
//! upload.
//!
//! The trait is **deliberately narrow**:
//!
//! - It does not expose `ProjectContext`, `ProjectPipeline`, or
//!   anything else internal to `quarto-core`. A WASM-side
//!   implementation drives the in-browser pipeline; a native
//!   implementation drives `ProjectPipeline`. Both produce
//!   `PublishFiles` via the same call.
//! - The result is a `PublishFiles` derived from the renderer's
//!   own knowledge of what it produced — *not* a filesystem walk.
//!   This is what makes the contract WASM-portable (a browser
//!   implementation has no filesystem to walk).
//! - Render flags are a tiny, stable shape the provider populates
//!   (e.g. `site_url`). Anything richer should be configured on the
//!   renderer itself, not pushed across the trait.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::types::{PublishError, PublishFiles};

/// Render-time hints a provider can pass.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PublishRenderFlags {
    /// Override `website.site-url` for this render. Providers that
    /// host content at a known URL (Quarto Pub, Netlify with a
    /// stable site name) set this so generated `<link
    /// rel=canonical>` and sitemaps point at the live URL.
    pub site_url: Option<String>,
}

/// Source of bytes to publish.
/// What a project consists of, without rendering it — for providers
/// that upload sources for the server to render (Posit Connect
/// `--mode source`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceInventory {
    /// Absolute project root (holds `_quarto.yml`).
    pub project_dir: std::path::PathBuf,
    /// True when the project has a `_quarto.yml`.
    pub has_config: bool,
    /// `project.type` (`default`, `website`, `book`, …).
    pub project_type: String,
    /// The project output dir relative to `project_dir`, forward-slash;
    /// `None` when output goes to the project dir itself.
    pub output_dir: Option<String>,
    /// The project's `quarto-required`, when it is a string.
    pub quarto_required: Option<String>,
    /// The running Quarto's version (`cli_version()`).
    pub quarto_version: String,
    /// Inputs a render would render, in project order.
    pub inputs: Vec<SourceInput>,
    /// The Python behind the Jupyter kernel a local render would use,
    /// when some input uses the `jupyter` engine and one was found.
    #[serde(default)]
    pub python: Option<PythonEnvironment>,
}

/// The local Python a source bundle's Jupyter content was written
/// against (Connect provisions a matching version).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PythonEnvironment {
    /// `X.Y.Z`.
    pub version: String,
    /// pip's version, when pip is installed for that Python.
    pub pip_version: Option<String>,
}

/// One render input of a [`SourceInventory`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceInput {
    /// Project-relative, forward-slash.
    pub path: String,
    /// Engines resolved for it without executing anything; empty for a
    /// document with no executable code, `None` when that cannot be
    /// decided without loading an engine.
    pub engines: Option<Vec<String>>,
    /// Executable language → owning engine (`python` → `jupyter`).
    #[serde(default)]
    pub languages: Vec<(String, String)>,
    /// True when profiling it failed (a render would fail too).
    pub failed: bool,
}

#[async_trait]
pub trait PublishRenderer: Send + Sync {
    /// Render and return the file list to publish. Implementations
    /// are responsible for noting which files came from the render
    /// vs. were already on disk — *only the renderer-known set
    /// should be returned* (see crate docs).
    async fn render(&self, flags: &PublishRenderFlags) -> Result<PublishFiles, PublishError>;

    /// Inventory the sources without rendering (see
    /// [`SourceInventory`]). Renderers that cannot (a future in-browser
    /// renderer, test fakes) keep the default, which refuses.
    async fn inventory(&self) -> Result<SourceInventory, PublishError> {
        Err(PublishError::Other(anyhow::anyhow!(
            "this renderer cannot inventory sources for a source publish"
        )))
    }
}
