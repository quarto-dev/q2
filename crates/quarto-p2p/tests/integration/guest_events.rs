use iroh::endpoint::{Connection, VarInt};
use iroh::{Endpoint, RelayMode};
use quarto_p2p::{ALPN, TOKEN_LEN, TunnelClient, TunnelConnection, TunnelGuestEvent, TunnelHost};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::timeout;

use crate::support::{STEP_TIMEOUT, hermetic_client_cfg, hermetic_host_cfg, spawn_tcp_echo_target};

async fn client_stream(conn: &TunnelConnection) {
    let (mut send, mut recv) = conn.open_stream().await.expect("open_stream");
    send.finish().expect("finish stream");
    timeout(STEP_TIMEOUT, recv.read_to_end(1))
        .await
        .expect("stream did not close")
        .expect("read EOF");
}

async fn raw_dialer() -> Endpoint {
    Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback bind addr")
        .bind()
        .await
        .expect("bind raw dialer")
}

async fn raw_stream(conn: &Connection, token: [u8; TOKEN_LEN]) {
    let (mut send, mut recv) = conn.open_bi().await.expect("open_bi");
    send.write_all(&token).await.expect("write token");
    send.finish().expect("finish stream");
    timeout(STEP_TIMEOUT, recv.read_to_end(1))
        .await
        .expect("stream did not close")
        .expect("read EOF");
}

async fn next_event(events: &mut UnboundedReceiver<TunnelGuestEvent>) -> TunnelGuestEvent {
    timeout(STEP_TIMEOUT, events.recv())
        .await
        .expect("guest event timed out")
        .expect("guest event channel closed")
}

#[tokio::test(flavor = "multi_thread")]
async fn events_count_unique_clients_not_streams() {
    let target = spawn_tcp_echo_target().await;
    let (ticket, mut host) = TunnelHost::spawn(hermetic_host_cfg(), target)
        .await
        .expect("spawn host");
    let mut events = host.events();
    let first = TunnelClient::connect(hermetic_client_cfg(), ticket.clone())
        .await
        .expect("connect first guest");
    assert!(events.try_recv().is_err(), "connecting alone is not a join");

    client_stream(&first).await;
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Joined {
            label: "Guest 1".to_string(),
            connected: 1,
        }
    );
    client_stream(&first).await;

    let second = TunnelClient::connect(hermetic_client_cfg(), ticket)
        .await
        .expect("connect second guest");
    client_stream(&second).await;
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Joined {
            label: "Guest 2".to_string(),
            connected: 2,
        },
        "a second stream must not produce a duplicate join"
    );

    first.shutdown().await.expect("first guest shutdown");
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Left {
            label: "Guest 1".to_string(),
            connected: 1,
        }
    );
    second.shutdown().await.expect("second guest shutdown");
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Left {
            label: "Guest 2".to_string(),
            connected: 0,
        }
    );
    host.shutdown().await.expect("host shutdown");
}

#[tokio::test(flavor = "multi_thread")]
async fn events_handle_overlap_rejoin_and_unauthorized_connections() {
    let target = spawn_tcp_echo_target().await;
    let (ticket, mut host) = TunnelHost::spawn(hermetic_host_cfg(), target)
        .await
        .expect("spawn host");
    let mut events = host.events();
    let first_dialer = raw_dialer().await;
    let second_dialer = raw_dialer().await;

    let wrong = first_dialer
        .connect(ticket.addr.clone(), ALPN)
        .await
        .expect("dial with wrong token");
    let (mut send, mut recv) = wrong.open_bi().await.expect("open_bi");
    send.write_all(&[0u8; TOKEN_LEN])
        .await
        .expect("write wrong token");
    assert!(recv.read_to_end(1).await.is_err());
    timeout(STEP_TIMEOUT, wrong.closed())
        .await
        .expect("wrong-token connection did not close");
    let idle = first_dialer
        .connect(ticket.addr.clone(), ALPN)
        .await
        .expect("dial idle connection");
    idle.close(VarInt::from_u32(0), b"idle");

    let first = first_dialer
        .connect(ticket.addr.clone(), ALPN)
        .await
        .expect("dial first endpoint");
    raw_stream(&first, ticket.token).await;
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Joined {
            label: "Guest 1".to_string(),
            connected: 1,
        },
        "wrong-token and idle connections must not emit events"
    );
    raw_stream(&first, ticket.token).await;

    let overlap = first_dialer
        .connect(ticket.addr.clone(), ALPN)
        .await
        .expect("dial overlapping connection");
    raw_stream(&overlap, ticket.token).await;
    first.close(VarInt::from_u32(0), b"first connection done");

    let second = second_dialer
        .connect(ticket.addr.clone(), ALPN)
        .await
        .expect("dial second endpoint");
    raw_stream(&second, ticket.token).await;
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Joined {
            label: "Guest 2".to_string(),
            connected: 2,
        },
        "overlap must not double-count or emit a premature left"
    );

    overlap.close(VarInt::from_u32(0), b"overlap done");
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Left {
            label: "Guest 1".to_string(),
            connected: 1,
        }
    );

    let rejoined = first_dialer
        .connect(ticket.addr.clone(), ALPN)
        .await
        .expect("rejoin first endpoint");
    raw_stream(&rejoined, ticket.token).await;
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Joined {
            label: "Guest 1".to_string(),
            connected: 2,
        },
        "a rejoining endpoint must retain its label"
    );

    rejoined.close(VarInt::from_u32(0), b"rejoin done");
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Left {
            label: "Guest 1".to_string(),
            connected: 1,
        }
    );
    second.close(VarInt::from_u32(0), b"second done");
    assert_eq!(
        next_event(&mut events).await,
        TunnelGuestEvent::Left {
            label: "Guest 2".to_string(),
            connected: 0,
        }
    );

    first_dialer.close().await;
    second_dialer.close().await;
    host.shutdown().await.expect("host shutdown");
}
