//! Boot a real preview server on a port the OS assigns (bd-2i4en5kh).
//!
//! The server binds port 0 and the test reads the bound port from
//! `HubContext::local_addr()` once `on_ready` fires, which happens after the
//! listener is bound. Picking a free port up front and releasing it before the
//! server binds lets another test process take the port in between.

use std::sync::Arc;
use std::time::Duration;

use quarto_hub::HubContext;
use quarto_preview::{PreviewConfig, run_with_on_ready};
use tokio::sync::oneshot;

/// A preview server running in this process. The server task stops when the
/// test aborts `handle` or the test process exits.
pub struct Booted {
    pub port: u16,
    pub ctx: Arc<HubContext>,
    pub handle: tokio::task::JoinHandle<anyhow::Result<()>>,
}

/// Boot `config` (its `port` is replaced with 0) and wait up to `within` for
/// `on_ready`.
pub async fn boot_preview(mut config: PreviewConfig, within: Duration) -> Booted {
    config.port = 0;
    let (ready_tx, ready_rx) = oneshot::channel::<Arc<HubContext>>();
    let mut ready_tx = Some(ready_tx);
    let handle = tokio::spawn(async move {
        run_with_on_ready(config, move |ctx| {
            if let Some(tx) = ready_tx.take() {
                let _ = tx.send(ctx);
            }
        })
        .await
    });
    let ctx = tokio::time::timeout(within, ready_rx)
        .await
        .unwrap_or_else(|_| panic!("preview server reached on_ready within {within:?}"))
        .expect("on_ready callback fired");
    let port = ctx.local_addr().expect("the server is bound").port();
    Booted { port, ctx, handle }
}
