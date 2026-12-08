//! The network gate: whether a test that downloads (a TeX package install from the tree's
//! repository, a remote image) may run here.
//!
//! The gate is closed when `QUARTO_NO_NETWORK=1`, or when a TCP connect to the endpoint fails
//! within three seconds. A closed gate skips the test and ledgers `gate=network`
//! ([`crate::skip_ledger::skip_network`]); under `QUARTO_REQUIRE_NETWORK=1` it fails instead.
//!
//! The network has its own requirement flag, apart from `QUARTO_REQUIRE_TEX`: CI's push and PR
//! runs require TeX but close the network (`QUARTO_NO_NETWORK=1`), so a stalled CTAN mirror
//! cannot fail or stall them, and a scheduled run requires the network (bd-eo2yetnp).

/// Set to `1` to close the network gate without probing.
pub const NO_NETWORK_ENV: &str = "QUARTO_NO_NETWORK";

/// Set to `1` to make a closed network gate a failure instead of a skip.
pub const REQUIRE_NETWORK_ENV: &str = "QUARTO_REQUIRE_NETWORK";

/// Whether `QUARTO_REQUIRE_NETWORK=1`.
pub fn require_network_from_env() -> bool {
    std::env::var(REQUIRE_NETWORK_ENV).is_ok_and(|v| v == "1")
}

fn no_network_from_env() -> bool {
    std::env::var(NO_NETWORK_ENV).is_ok_and(|v| v == "1")
}

/// The pure decision: `Some(reason)` when the gate is closed. `reachable` is asked only when
/// `no_network` is false.
pub fn network_closed_in(
    no_network: bool,
    endpoint: &str,
    reachable: impl FnOnce(&str) -> bool,
) -> Option<String> {
    if no_network {
        Some(format!("network gate: {NO_NETWORK_ENV}=1"))
    } else if reachable(endpoint) {
        None
    } else {
        Some(format!("network gate: {endpoint} is not reachable"))
    }
}

/// `Some(reason)` when the network to `endpoint` (`host:port`) is closed: `QUARTO_NO_NETWORK=1`,
/// or no TCP connection within three seconds. Never panics; the caller decides between a skip
/// and a failure.
pub fn network_closed(endpoint: &str) -> Option<String> {
    network_closed_in(no_network_from_env(), endpoint, tcp_reachable)
}

fn tcp_reachable(endpoint: &str) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    endpoint
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .is_some_and(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_ok())
}

/// The `host:port` the install contacts, from the tree's `tlpkg/texlive.tlpdb`
/// (the `depend opt_location:<url>` line, which is `tlmgr`'s repository).
pub fn repository_endpoint(tlpdb: &str) -> Option<String> {
    let url = tlpdb
        .lines()
        .find_map(|l| l.trim().strip_prefix("depend opt_location:"))?;
    let (default_port, rest) = if let Some(r) = url.strip_prefix("https://") {
        (443, r)
    } else {
        (80, url.strip_prefix("http://")?)
    };
    let authority = rest.split('/').next().filter(|a| !a.is_empty())?;
    Some(if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:{default_port}")
    })
}

/// The local directory the tree's repository names, when it is a plain absolute path rather
/// than a URL (CI points the sandbox copy at a cached `tlnet` subset, so the install needs no
/// network). Only a directory that exists counts.
pub fn local_repository(tlpdb: &str) -> Option<std::path::PathBuf> {
    let location = tlpdb
        .lines()
        .find_map(|l| l.trim().strip_prefix("depend opt_location:"))?
        .trim();
    if location.contains("://") {
        return None;
    }
    let path = std::path::PathBuf::from(location);
    (path.is_absolute() && path.is_dir()).then_some(path)
}

/// Whether the TinyTeX tree the compile would use installs from a local directory.
pub fn install_repository_is_local() -> bool {
    crate::tex_gate::ProbeEnv::from_process()
        .distribution()
        .ok()
        .flatten()
        .and_then(|d| d.root)
        .and_then(|root| std::fs::read_to_string(root.join("tlpkg").join("texlive.tlpdb")).ok())
        .is_some_and(|text| local_repository(&text).is_some())
}

/// The endpoint an on-demand install contacts: the repository recorded by the TinyTeX tree the
/// compile would use (a read of one file; no `tlmgr` call, which would write into the tree),
/// else the CTAN redirector.
pub fn install_endpoint() -> String {
    crate::tex_gate::ProbeEnv::from_process()
        .distribution()
        .ok()
        .flatten()
        .and_then(|d| d.root)
        .and_then(|root| std::fs::read_to_string(root.join("tlpkg").join("texlive.tlpdb")).ok())
        .and_then(|text| repository_endpoint(&text))
        .unwrap_or_else(|| "mirror.ctan.org:443".to_string())
}

/// The gate for a test that installs TeX packages on demand: `true` to run. A closed gate
/// ledgers a `network` skip and returns `false`, or fails under `QUARTO_REQUIRE_NETWORK=1`.
pub fn install_network_or_skip() -> bool {
    // A local repository needs no network, even under `QUARTO_NO_NETWORK=1`.
    if install_repository_is_local() {
        return true;
    }
    match network_closed(&install_endpoint()) {
        None => true,
        Some(why) => {
            crate::skip_ledger::skip_network(&why);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_network_closes_the_gate_without_probing() {
        let why = network_closed_in(true, "example.org:443", |_| panic!("must not probe"))
            .expect("closed");
        assert!(why.contains("QUARTO_NO_NETWORK=1"), "{why}");
    }

    #[test]
    fn an_unreachable_endpoint_closes_the_gate_and_is_named() {
        let why = network_closed_in(false, "mirror.example.org:443", |_| false).expect("closed");
        assert!(why.contains("mirror.example.org:443"), "{why}");
    }

    #[test]
    fn a_local_repository_path_is_recognized_and_a_url_is_not() {
        let dir = std::env::temp_dir();
        let tlpdb = format!("name x\ndepend opt_location:{}\n", dir.display());
        assert_eq!(local_repository(&tlpdb).as_deref(), Some(dir.as_path()));
        let url = "depend opt_location:https://mirrors.rit.edu/CTAN/systems/texlive/tlnet\n";
        assert_eq!(local_repository(url), None);
        assert_eq!(local_repository("name x\n"), None);
        let missing = "depend opt_location:/no/such/tlnet-directory\n";
        assert_eq!(local_repository(missing), None);
    }

    #[test]
    fn a_reachable_endpoint_opens_the_gate() {
        assert_eq!(
            network_closed_in(false, "mirror.example.org:443", |_| true),
            None
        );
    }

    #[test]
    fn the_install_host_is_read_from_the_tlpdb_repository_line() {
        // The line as a real TinyTeX tree records it (2026-11-30).
        let tlpdb = "name 00texlive.installation\ncategory TLCore\n\
                     depend opt_location:https://ctan.mirrors.hoobly.com/systems/texlive/tlnet/\n";
        assert_eq!(
            repository_endpoint(tlpdb).as_deref(),
            Some("ctan.mirrors.hoobly.com:443")
        );
        let http = "depend opt_location:http://mirror.example.org:8080/tlnet\n";
        assert_eq!(
            repository_endpoint(http).as_deref(),
            Some("mirror.example.org:8080")
        );
        let plain = "depend opt_location:http://mirror.example.org/tlnet\n";
        assert_eq!(
            repository_endpoint(plain).as_deref(),
            Some("mirror.example.org:80")
        );
        assert_eq!(repository_endpoint("name x\n"), None);
    }
}
