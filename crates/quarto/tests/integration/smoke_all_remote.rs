/*
 * smoke_all_remote.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * A loopback stand-in for "the internet" during smoke-all runs.
 *
 * Some smoke-all fixtures exist to test that remote images are fetched into
 * the pandoc mediabag (e.g. `typst/basic-blocks/url-image-mediabag.qmd`).
 * Pointing them at real hosts made the suite flaky: a DNS blip or a third
 * party outage failed `main`. Instead, those fixtures reference
 * `http://<name>.quarto-test.invalid/<path>` URLs, and this module serves
 * them from `tests/smoke-all-remote/<name>.quarto-test.invalid/<path>`.
 *
 * Routing works by setting `http_proxy` for the test process, which the
 * pandoc subprocess inherits: pandoc sends `GET http://host/path` to the
 * proxy, and this server answers it from disk. `.invalid` is reserved
 * (RFC 2606), so a fixture that escapes the proxy fails fast instead of
 * reaching a real host.
 */

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};

/// Start the loopback server and point `http_proxy` at it.
///
/// Must be called before the test spawns any thread that reads the
/// environment (it is the first thing `smoke_all` does).
pub fn install(root: PathBuf) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback fixture server");
    let addr = listener.local_addr().expect("loopback server address");

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = root.clone();
            std::thread::spawn(move || {
                let _ = serve(stream, &root);
            });
        }
    });

    // SAFETY: called at the start of the `smoke_all` test, before it spawns
    // render work; nextest runs each test in its own process, so no other
    // test thread is reading the environment concurrently.
    unsafe {
        std::env::set_var("http_proxy", format!("http://{addr}"));
        // Keep genuinely local HTTP traffic (e.g. engine servers) off the proxy.
        std::env::set_var("no_proxy", "localhost,127.0.0.1,::1");
    }
}

fn serve(stream: TcpStream, root: &Path) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;

    // Drain headers; remember Host for origin-form requests.
    let mut host_header = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("host")
        {
            host_header = Some(value.trim().to_string());
        }
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    let resolved = if method == "GET" {
        resolve(root, target, host_header.as_deref())
    } else {
        None
    };

    let mut stream = stream;
    match resolved.and_then(|p| std::fs::read(&p).ok().map(|b| (p, b))) {
        Some((path, body)) => {
            let content_type = content_type(&path, &body);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )?;
            stream.write_all(&body)?;
        }
        None => {
            eprintln!("smoke-all remote fixture server: no fixture for {method} {target}");
            stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )?;
        }
    }
    stream.flush()
}

/// Map a request target (absolute-form `http://host/path`, or origin-form
/// `/path` plus a Host header) to a file under `root/<host>/<path>`.
fn resolve(root: &Path, target: &str, host_header: Option<&str>) -> Option<PathBuf> {
    let (host, path) = match target.strip_prefix("http://") {
        Some(rest) => {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            (host.to_string(), path)
        }
        None => (host_header?.to_string(), target.trim_start_matches('/')),
    };
    let host = host.split(':').next()?;
    let path = path.split(['?', '#']).next().unwrap_or("");

    let relative = Path::new(host).join(path);
    // Refuse anything that could escape the fixture root.
    if !relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    Some(root.join(relative))
}

fn content_type(path: &Path, body: &[u8]) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        // Extensionless URLs (like placehold.co's `/400`) are sniffed.
        _ if body.starts_with(b"\x89PNG") => "image/png",
        _ if body.starts_with(b"<svg") || body.starts_with(b"<?xml") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}
