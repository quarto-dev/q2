/*
 * transform.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * AST transformation pipeline infrastructure.
 */

//! AST transformation pipeline infrastructure.
//!
//! This module provides the core abstractions for AST transformations:
//!
//! - [`AstTransform`] - The trait implemented by all transformations
//! - [`TransformPipeline`] - Ordered collection of transforms to execute
//!
//! # Architecture
//!
//! Transforms are run in a flat, ordered sequence (insertion order).
//! Each transform can:
//! - Mutate the Pandoc AST (add/remove/modify blocks and inlines)
//! - Read from and write to the artifact store (for dependencies, metadata)
//! - Access format and project configuration
//!
//! # Example
//!
//! ```ignore
//! use quarto_core::transform::{AstTransform, TransformPipeline};
//!
//! struct MyTransform;
//!
//! impl AstTransform for MyTransform {
//!     fn name(&self) -> &str { "my-transform" }
//!
//!     fn transform(
//!         &self,
//!         ast: &mut quarto_pandoc_types::pandoc::Pandoc,
//!         ctx: &mut RenderContext,
//!     ) -> Result<()> {
//!         // Modify the AST...
//!         Ok(())
//!     }
//! }
//!
//! // Build pipeline
//! let mut pipeline = TransformPipeline::new();
//! pipeline.push(Box::new(MyTransform));
//!
//! // Execute transforms
//! pipeline.execute(&mut ast, &ast_context, &mut ctx)?;
//! ```

use crate::Result;
use crate::render::RenderContext;

/// The phase a transform belongs to within the ordered render pipeline.
///
/// Phases are **totally ordered**; the declaration order *is* the contract.
/// The render pipeline must visit transforms in non-decreasing phase rank —
/// a presentation transform must never run before the semantic structure it
/// consumes is established. See
/// `claude-notes/designs/transform-pipeline-phases.md` for the full model,
/// the author rule (which phase do I pick?), and the preview-pipeline shape
/// contract. The invariant is enforced by `test_build_transform_pipeline_phase_ordering`
/// in `pipeline.rs`.
///
/// `Unclassified` is the default for `AstTransform`s that are **not** members
/// of the ordered multi-format render pipeline (engine-stage transforms,
/// stage-level transforms, test doubles). The ordering test rejects
/// `Unclassified` for any transform that actually appears in
/// `build_transform_pipeline`, so every real pipeline member must override
/// `phase()`. It is declared last so a leaked value sorts high.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TransformPhase {
    /// Format-agnostic semantic normalization (callout/theorem/proof/float/
    /// equation sugar, metadata normalize, footnotes, …) **and** format-specific
    /// *structural scaffolding* that does not consume crossref semantics
    /// (revealjs slide/column construction, footnote coalescing, metadata aliases).
    Normalization,
    /// Crossref numbering and `@ref` resolution (`crossref-index`,
    /// `crossref-resolve`). Note: crossref *render* (custom node → `Figure`/
    /// `Div`/`Span`/`Link`) is `Finalization`, not here.
    Crossref,
    /// Navigation chrome generate + render (TOC, navbar, sidebar, page-nav,
    /// footer, listings).
    Navigation,
    /// Render custom nodes to writer-visible shapes (`crossref-render`,
    /// `example-embed-render`, `code-block-render`), format presentation that
    /// *consumes* those rendered shapes (revealjs auto-stretch), then
    /// resource/attribution baking.
    Finalization,
    /// Not a member of the ordered render pipeline. Default; the ordering test
    /// rejects this value for transforms that appear in `build_transform_pipeline`.
    Unclassified,
}

/// Trait for AST transformations.
///
/// Transforms modify the Pandoc AST during the render pipeline.
/// They can also interact with the artifact store to record
/// dependencies or other metadata.
///
/// # Thread Safety
///
/// Transforms must be `Send + Sync` to support potential parallel
/// rendering of multiple documents.
/// Note: `transform` is async to support transforms that call async Lua
/// functions (e.g. shortcodes calling `pandoc.mediabag.fetch`).
/// Most transforms complete synchronously — the async is zero-cost for them.
/// The futures are `?Send` because some transforms hold `!Send` Lua state.
#[async_trait::async_trait(?Send)]
pub trait AstTransform: Send + Sync {
    /// Human-readable name for this transform.
    ///
    /// Used for logging and debugging.
    fn name(&self) -> &str;

    /// The pipeline phase this transform belongs to.
    ///
    /// Defaults to [`TransformPhase::Unclassified`]. Every transform that is a
    /// member of `build_transform_pipeline` **must** override this with a real
    /// phase; the ordering invariant test fails otherwise. See
    /// [`TransformPhase`] and `claude-notes/designs/transform-pipeline-phases.md`.
    fn phase(&self) -> TransformPhase {
        TransformPhase::Unclassified
    }

    /// Apply the transformation to the AST.
    ///
    /// # Arguments
    ///
    /// * `ast` - The Pandoc AST to transform
    /// * `ctx` - The render context (provides access to artifacts, format, project)
    ///
    /// # Errors
    ///
    /// Returns an error if the transformation fails.
    async fn transform(
        &self,
        ast: &mut quarto_pandoc_types::pandoc::Pandoc,
        ctx: &mut RenderContext,
    ) -> Result<()>;
}

/// A pipeline of AST transforms to execute in order.
///
/// Transforms run in insertion order.
pub struct TransformPipeline {
    transforms: Vec<Box<dyn AstTransform>>,
}

impl TransformPipeline {
    /// Create a new empty pipeline.
    pub fn new() -> Self {
        Self {
            transforms: Vec::new(),
        }
    }

    /// Add a transform to the pipeline.
    ///
    /// Transforms run in the order they are added.
    pub fn push(&mut self, transform: Box<dyn AstTransform>) {
        self.transforms.push(transform);
    }

    /// Add multiple transforms to the pipeline.
    pub fn extend(&mut self, transforms: impl IntoIterator<Item = Box<dyn AstTransform>>) {
        self.transforms.extend(transforms);
    }

    /// Get the number of transforms in the pipeline.
    pub fn len(&self) -> usize {
        self.transforms.len()
    }

    /// Check if the pipeline is empty.
    pub fn is_empty(&self) -> bool {
        self.transforms.is_empty()
    }

    /// Iterate over the transforms in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &dyn AstTransform> {
        self.transforms.iter().map(|t| t.as_ref())
    }

    /// Execute all transforms in insertion order.
    ///
    /// # Arguments
    ///
    /// * `ast` - The Pandoc AST to transform
    /// * `ast_context` - AST context passed to the observer so that trace
    ///   entries emitted between transforms carry the correct source
    ///   attribution metadata (filenames, source info pool)
    /// * `ctx` - The render context
    ///
    /// # Errors
    ///
    /// Returns the first error encountered. Execution stops on error.
    pub async fn execute(
        &self,
        ast: &mut quarto_pandoc_types::pandoc::Pandoc,
        ast_context: &pampa::pandoc::ASTContext,
        ctx: &mut RenderContext<'_>,
    ) -> Result<()> {
        self.execute_range(ast, ast_context, ctx, ..).await
    }

    /// Execute only the transforms whose [`AstTransform::phase`] falls
    /// inside `range`, in insertion order.
    ///
    /// Book-projects P2's phase-bounded runner (single-file chapter merge,
    /// later P5's pause/resume): a per-chapter partial render stops after
    /// `..=TransformPhase::Normalization`, and the merged document (or a
    /// resumed chapter) continues with `TransformPhase::Crossref..` /
    /// `Finalization..`. `execute()` is exactly `execute_range(..)`.
    ///
    /// [`TransformPhase::Unclassified`] sorts above every real phase, so an
    /// upper-bounded range never accidentally picks up an unclassified
    /// transform. The observer's `index`/`total` still refer to positions
    /// in the full (unfiltered) list, so trace entries are comparable
    /// across bounded and unbounded runs.
    ///
    /// # Errors
    ///
    /// Returns the first error encountered. Execution stops on error.
    pub async fn execute_range(
        &self,
        ast: &mut quarto_pandoc_types::pandoc::Pandoc,
        ast_context: &pampa::pandoc::ASTContext,
        ctx: &mut RenderContext<'_>,
        range: impl std::ops::RangeBounds<TransformPhase>,
    ) -> Result<()> {
        let total = self.transforms.len();
        for (idx, transform) in self.transforms.iter().enumerate() {
            if !range.contains(&transform.phase()) {
                continue;
            }
            tracing::debug!(transform = transform.name(), "Running transform");
            transform.transform(ast, ctx).await?;
            ctx.observer
                .on_transform_data(transform.name(), idx, total, ast, ast_context);
        }

        Ok(())
    }

    /// List the names of all transforms in execution order.
    ///
    /// Useful for debugging and logging.
    pub fn transform_names(&self) -> Vec<&str> {
        self.transforms.iter().map(|t| t.name()).collect()
    }

    /// Drop every transform whose `name()` appears in `exclude`,
    /// preserving the relative order of the remaining transforms.
    ///
    /// This is the primitive that lets a downstream pipeline
    /// (e.g. q2-preview) be defined as `full minus these names`,
    /// rather than as an independently-maintained explicit list
    /// that drifts from the full pipeline whenever a transform is
    /// added.
    pub fn retain_excluding(&mut self, exclude: &[&str]) {
        self.transforms.retain(|t| !exclude.contains(&t.name()));
    }

    /// Retain only transforms whose `name()` appears in `keep`.
    ///
    /// The inverse of [`Self::retain_excluding`], for a pipeline that is
    /// better defined by the few transforms it needs than by the many it
    /// drops: a transform added to the full pipeline later then stays out
    /// until someone decides it belongs.
    pub fn retain_only(&mut self, keep: &[&str]) {
        self.transforms.retain(|t| keep.contains(&t.name()));
    }
}

impl Default for TransformPipeline {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Format;
    use crate::project::{DocumentInfo, ProjectContext};
    use crate::render::{BinaryDependencies, RenderContext};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn make_test_project() -> ProjectContext {
        ProjectContext {
            dir: PathBuf::from("/project"),
            config: crate::project::ProjectConfig::default(),
            is_single_file: true,
            files: vec![DocumentInfo::from_path("/project/doc.qmd")],
            output_dir: PathBuf::from("/project"),

            ..Default::default()
        }
    }

    fn make_empty_ast() -> quarto_pandoc_types::pandoc::Pandoc {
        quarto_pandoc_types::pandoc::Pandoc::default()
    }

    /// A simple test transform that increments a counter.
    struct CountingTransform {
        name: &'static str,
        counter: Arc<AtomicUsize>,
        my_order: usize,
        order_tracker: Arc<std::sync::Mutex<Vec<usize>>>,
    }

    #[async_trait::async_trait(?Send)]
    impl AstTransform for CountingTransform {
        fn name(&self) -> &str {
            self.name
        }

        async fn transform(
            &self,
            _ast: &mut quarto_pandoc_types::pandoc::Pandoc,
            _ctx: &mut RenderContext,
        ) -> Result<()> {
            self.counter.fetch_add(1, Ordering::SeqCst);
            self.order_tracker.lock().unwrap().push(self.my_order);
            Ok(())
        }
    }

    /// A transform that fails.
    struct FailingTransform;

    #[async_trait::async_trait(?Send)]
    impl AstTransform for FailingTransform {
        fn name(&self) -> &str {
            "failing"
        }

        async fn transform(
            &self,
            _ast: &mut quarto_pandoc_types::pandoc::Pandoc,
            _ctx: &mut RenderContext,
        ) -> Result<()> {
            Err(crate::error::QuartoError::other(
                "Transform failed intentionally",
            ))
        }
    }

    #[test]
    fn test_empty_pipeline() {
        let pipeline = TransformPipeline::new();
        assert!(pipeline.is_empty());
        assert_eq!(pipeline.len(), 0);
    }

    #[test]
    fn test_push_transforms() {
        let mut pipeline = TransformPipeline::new();
        let counter = Arc::new(AtomicUsize::new(0));
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));

        pipeline.push(Box::new(CountingTransform {
            name: "first",
            counter: counter.clone(),
            my_order: 1,
            order_tracker: order.clone(),
        }));

        pipeline.push(Box::new(CountingTransform {
            name: "second",
            counter: counter.clone(),
            my_order: 2,
            order_tracker: order.clone(),
        }));

        assert_eq!(pipeline.len(), 2);
        assert!(!pipeline.is_empty());
    }

    #[tokio::test]
    async fn test_execute_transforms() {
        let mut pipeline = TransformPipeline::new();
        let counter = Arc::new(AtomicUsize::new(0));
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));

        pipeline.push(Box::new(CountingTransform {
            name: "first",
            counter: counter.clone(),
            my_order: 1,
            order_tracker: order.clone(),
        }));

        pipeline.push(Box::new(CountingTransform {
            name: "second",
            counter: counter.clone(),
            my_order: 2,
            order_tracker: order.clone(),
        }));

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        let mut ast = make_empty_ast();

        let ast_context = pampa::pandoc::ASTContext::default();
        pipeline
            .execute(&mut ast, &ast_context, &mut ctx)
            .await
            .unwrap();

        assert_eq!(counter.load(Ordering::SeqCst), 2);
        assert_eq!(*order.lock().unwrap(), vec![1, 2]);
    }

    #[tokio::test]
    async fn test_insertion_order() {
        let mut pipeline = TransformPipeline::new();
        let counter = Arc::new(AtomicUsize::new(0));
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));

        // Add multiple transforms - they should run in insertion order
        pipeline.push(Box::new(CountingTransform {
            name: "first",
            counter: counter.clone(),
            my_order: 1,
            order_tracker: order.clone(),
        }));

        pipeline.push(Box::new(CountingTransform {
            name: "second",
            counter: counter.clone(),
            my_order: 2,
            order_tracker: order.clone(),
        }));

        pipeline.push(Box::new(CountingTransform {
            name: "third",
            counter: counter.clone(),
            my_order: 3,
            order_tracker: order.clone(),
        }));

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        let mut ast = make_empty_ast();

        let ast_context = pampa::pandoc::ASTContext::default();
        pipeline
            .execute(&mut ast, &ast_context, &mut ctx)
            .await
            .unwrap();

        // Should preserve insertion order
        assert_eq!(*order.lock().unwrap(), vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn test_error_stops_execution() {
        let mut pipeline = TransformPipeline::new();
        let counter = Arc::new(AtomicUsize::new(0));
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));

        pipeline.push(Box::new(CountingTransform {
            name: "before-fail",
            counter: counter.clone(),
            my_order: 1,
            order_tracker: order.clone(),
        }));

        pipeline.push(Box::new(FailingTransform));

        pipeline.push(Box::new(CountingTransform {
            name: "after-fail",
            counter: counter.clone(),
            my_order: 3,
            order_tracker: order.clone(),
        }));

        let project = make_test_project();
        let doc = DocumentInfo::from_path("/project/doc.qmd");
        let format = Format::html();
        let binaries = BinaryDependencies::new();
        let mut ctx = RenderContext::new(&project, &doc, &format, &binaries);
        let mut ast = make_empty_ast();

        let ast_context = pampa::pandoc::ASTContext::default();
        let result = pipeline.execute(&mut ast, &ast_context, &mut ctx).await;

        assert!(result.is_err());
        // Only the first transform should have run
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        assert_eq!(*order.lock().unwrap(), vec![1]);
    }

    #[test]
    fn test_transform_names() {
        let mut pipeline = TransformPipeline::new();
        let counter = Arc::new(AtomicUsize::new(0));
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));

        pipeline.push(Box::new(CountingTransform {
            name: "alpha",
            counter: counter.clone(),
            my_order: 1,
            order_tracker: order.clone(),
        }));

        pipeline.push(Box::new(CountingTransform {
            name: "beta",
            counter: counter.clone(),
            my_order: 2,
            order_tracker: order.clone(),
        }));

        let names = pipeline.transform_names();
        assert_eq!(names, vec!["alpha", "beta"]);
    }
}
