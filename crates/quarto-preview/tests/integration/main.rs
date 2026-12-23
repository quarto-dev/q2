//! quarto-preview integration test binary.
//! See bd-xvdop / claude-notes/plans/2026-05-28-integration-test-consolidation.md.

pub mod asset_manifest;
pub mod asset_serving;
pub mod book_downloads;
pub mod boot;
pub mod boot_support;
pub mod cache_hit;
pub mod config_endpoint;
pub mod diagnostics_capture_failure;
pub mod diagnostics_endpoint;
pub mod eager_capture;
pub mod editor_ui;
pub mod embed_downloads;
pub mod import_route;
pub mod join_frontend;
pub mod join_tunnel;
pub mod live_reexecute;
pub mod pdfjs_serving;
pub mod record_gate;
pub mod record_payload;
pub mod registry_diagnostics;
pub mod render_flags;
pub mod render_routes_support;
pub mod render_scripts_boot;
pub mod runtime_factory_lint;
pub mod share;
pub mod smoke;
pub mod staleness;
pub mod static_mode;
pub mod static_page_lookup;
pub mod tex_pdf;
pub mod tex_tunnel;
pub mod typst_pdf;

fn main() {}
