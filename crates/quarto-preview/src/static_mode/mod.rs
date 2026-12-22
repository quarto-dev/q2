//! `q2 preview --static` (bd-sl79jjiq): the library half of the
//! Quarto-1-style preview — a static-file router over a rendered
//! output directory, an SSE reload channel injected into every served
//! HTML page, and the pure policy that turns a filesystem change into
//! "ignore / re-render this input / re-render everything".
//!
//! `embedded_site` is the same static serving without the preview
//! machinery, over files held in memory: `q2 docs serve` (bd-x248xpyh).
//!
//! Nothing here touches the hub, samod, or the embedded SPA. The
//! render loop that drives it lives in the `q2` binary
//! (`crates/quarto/src/commands/preview_static.rs`) because rendering
//! is dispatched there. Plan:
//! `claude-notes/plans/2026-09-22-q2-preview-static.md`.

pub mod advert;
pub mod embedded_site;
pub mod page_lookup;
pub mod reload;
pub mod server;
pub mod site_gate;
pub mod watch_policy;

pub use advert::{ADVERT_REL, ADVERT_VERSION, SessionAdvert};
pub use embedded_site::{SiteFiles, build_embedded_site_router};
pub use page_lookup::{
    DEFAULT_PAGE_WAIT_LIMIT, LookupError, PAGE_PATH, PageAnswer, PageLookup, PageRequest,
    PageStatus,
};
pub use reload::{ReloadEvent, ReloadHub};
pub use server::{
    CLIENT_PATH, EVENTS_PATH, OPEN_PATH, PDFJS_PREFIX, SEARCH_BUILDING, SearchGate,
    StaticServerConfig, VIEWER_PATH, build_router, encode_path, serve,
};
pub use site_gate::{ServedSite, SiteGate};
pub use watch_policy::{
    Action, ContentTracker, WatchContext, classify, is_config_like, is_input_extension,
};
