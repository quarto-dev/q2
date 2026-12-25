/*
 * mod.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Book project support (`ProjectKind::Book`). Port of Q1's
 * `src/project/types/book/`.
 */

pub mod bibliography;
pub(crate) mod chapter;
pub mod citeproc;
pub mod config;
pub mod core_types;
pub mod images;
pub mod links;
pub mod merge;
// Native-only: drives the render-to-file tail (`crate::render_to_file` is
// gated out for wasm; WASM preview renders single documents, never books).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod multi_file_html;
pub mod project_type;
pub mod render_item;
pub(crate) mod request;
pub mod scope;
pub mod static_analyzer;

// The shared single-file-merge core is ungated (the browser's whole-book
// request runs it); the native tail inside it is `cfg(not(wasm32))`.
pub(crate) mod single_file_render;

pub use bibliography::{
    MergedBibliography, aggregate_chapter_citations, build_merged_bibliography,
};
pub(crate) use chapter::prepare_page_in_book;
#[cfg(not(target_arch = "wasm32"))]
pub use chapter::render_chapter_alone;
pub use citeproc::{set_suppress_bibliography, strip_citeproc_from_filters};
pub use core_types::{BookRenderHooks, BookRenderOptions, Cancelled, ChapterDiagnostics};
pub use images::resolve_chapter_image_targets;
pub use links::resolve_cross_chapter_links;
pub use merge::{merge_book_chapters, stamp_epub_appendix};
pub use project_type::{BookProjectType, is_supported_format};
pub use render_item::{
    BookRenderItem, BookRenderItemKind, book_chapter_files, book_render_items, chapter_is_numbered,
};
pub use scope::{
    BookMembership, BookScope, BookScopeResolution, ResolvedBookScope, book_membership,
    format_consolidates_book, names_every_chapter, resolve_book_scope, scope_notices,
};
pub(crate) use static_analyzer::analyze_book_project_statically;
