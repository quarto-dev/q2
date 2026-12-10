use std::error::Error;
use std::sync::Arc;

use quarto_p2p::{ALPN, PreviewShareTicket, TunnelClient, TunnelError, TunnelHost};
use tokio::time::timeout;

use crate::support::{STEP_TIMEOUT, hermetic_client_cfg, hermetic_host_cfg, spawn_tcp_echo_target};

async fn classical_only_endpoint() -> iroh::Endpoint {
    let mut provider = (*iroh::tls::default_provider()).clone();
    let hybrid = noq::crypto::rustls::X25519MLKEM768;
    let group_count = provider.kx_groups.len();
    provider
        .kx_groups
        .retain(|group| group.name() != hybrid.name());
    assert!(provider.kx_groups.len() < group_count);
    assert!(!provider.kx_groups.is_empty());

    iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .alpns(vec![ALPN.to_vec()])
        .relay_mode(iroh::RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback bind addr")
        .crypto_provider(Arc::new(provider))
        .bind()
        .await
        .expect("bind classical-only endpoint")
}

fn assert_no_kx_groups_in_common(error: &(dyn Error + 'static)) {
    let mut messages = Vec::new();
    let mut current = Some(error);
    while let Some(error) = current {
        messages.push(error.to_string());
        current = error.source();
    }
    let chain = messages.join(" -> ");
    assert!(
        chain.contains("NoKxGroupsInCommon"),
        "expected NoKxGroupsInCommon in the error chain, got: {chain}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn host_rejects_classical_only_guest() {
    let target = spawn_tcp_echo_target().await;
    let (ticket, host) = TunnelHost::spawn(hermetic_host_cfg(), target)
        .await
        .expect("spawn tunnel host");
    let guest = classical_only_endpoint().await;

    let result = timeout(STEP_TIMEOUT, guest.connect(ticket.addr, ALPN))
        .await
        .expect("classical-only guest dial timed out");
    let Err(error) = result else {
        panic!("classical-only guest connected through the classical fallback");
    };
    assert_no_kx_groups_in_common(&error);

    guest.close().await;
    host.shutdown().await.expect("host shutdown");
}

#[tokio::test(flavor = "multi_thread")]
async fn client_rejects_classical_only_host() {
    let host = classical_only_endpoint().await;
    let ticket = PreviewShareTicket {
        addr: host.addr(),
        token: [0; 32],
    };

    let client = timeout(
        STEP_TIMEOUT,
        TunnelClient::connect(hermetic_client_cfg(), ticket),
    );
    let accept = timeout(STEP_TIMEOUT, async {
        host.accept()
            .await
            .expect("classical-only host endpoint closed")
            .await
    });
    let (client, accepted) = tokio::join!(client, accept);
    let client = client.expect("q2 client dial timed out");
    let accepted = accepted.expect("classical-only host accept timed out");

    let Err(client_error) = client else {
        panic!("q2 client connected through the classical fallback");
    };
    assert!(matches!(client_error, TunnelError::Connect(_)));
    let Err(host_error) = accepted else {
        panic!("classical-only host accepted a q2 client through the classical fallback");
    };
    assert_no_kx_groups_in_common(&host_error);

    host.close().await;
}
