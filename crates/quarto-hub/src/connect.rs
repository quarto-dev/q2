//! Find a Quarto Hub project on Posit Connect from its content GUID
//! (`q2 hub --connect <server> --content <guid>`).
//!
//! Connect's quartohub satellite has no JSON route mapping content to its
//! project, so this does what the browser does:
//!
//! 1. `GET /__api__/v1/content/{guid}` for the caller's `app_role`. Only an
//!    owner or a Collaborator (`editor`) may sync: the satellite's
//!    `DocumentGate` lets anyone who may open the project write its
//!    documents, Reviewers included, so a Reviewer's local edits would land
//!    in the project.
//! 2. `POST /__sat__/quartohub/open-content` (an htmx request, form field
//!    `content_guid`). The satellite checks the caller, creates the project
//!    the first time, records the grant a non-owner needs before
//!    `DocumentGate` lets them sync, and answers the editor's share link in
//!    `HX-Redirect`: `…/editor/index.html#/share/<docId>?server=<sync path>&…`.
//!
//! Its other answers are HTML partials for a page: the owner's choice
//! whether to import a newer Connect version (a 200 without the header), the
//! request-access dialog (403), and refusals with a heading and a message.
//! Those become errors carrying the partial's text.
//!
//! Both requests carry the bearer token, so the server must be https (or
//! this machine): [`crate::dialer::check_token_transport`]. A 401 asks the
//! token source for a fresh token once (`posit connect token --refresh`).
//!
//! The sync endpoint the satellite names receives the token on every
//! (re)connect, so it must be under the satellite's own mount on the same
//! server (`project_from_share_link`).
//!
//! See `claude-notes/plans/2026-12-07-hub-sync-with-connect.md`.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use reqwest::StatusCode;
use url::Url;

use crate::dialer::{BearerFuture, CommandTokenSource, TokenSource, TransportError};
use crate::error::{Error, Result};

/// The satellite's mount on a Connect server.
const SATELLITE_MOUNT: &str = "__sat__/quartohub/";

/// How long one request to Connect may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// How many times a request is sent with a fresh token after a 401.
const MAX_REFRESHES: usize = 2;

/// Longest excerpt of an HTML answer quoted in an error.
const MAX_EXCERPT_CHARS: usize = 400;

/// A Quarto Hub project on Connect, as the satellite names it.
#[derive(Clone, PartialEq, Eq)]
pub struct ConnectProject {
    /// The satellite's sync endpoint, `ws://` or `wss://`.
    pub sync_url: String,
    /// The project's index document id. A bearer token: never log it.
    pub index_doc_id: String,
}

impl std::fmt::Debug for ConnectProject {
    // By hand: the index id is a bearer token to the upstream.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectProject")
            .field("sync_url", &self.sync_url)
            .finish_non_exhaustive()
    }
}

/// `posit connect token` for `server`: refreshed with `--refresh` after a
/// 401, and telling the user to log in when posit-cli says so.
///
/// posit-cli finds the credentials of `--server` by the URL exactly as it
/// was given to `posit connect login`, trailing slash included, so both
/// spellings are tried ([`FirstSignedIn`]).
pub fn posit_token_source(server: &Url) -> FirstSignedIn<CommandTokenSource> {
    let bare = server.as_str().trim_end_matches('/');
    let hint = format!(
        "you are not signed in to {bare}: run `posit connect login --server {bare}`, \
         then start q2 hub again"
    );
    let spelled = |server: &str| {
        CommandTokenSource::new(
            ["posit", "connect", "token", "--server", server]
                .map(String::from)
                .to_vec(),
        )
        .expect("the command is not empty")
        .with_refresh_arg("--refresh")
        .with_login_hint(hint.clone())
    };
    FirstSignedIn::new(vec![spelled(bare), spelled(&format!("{bare}/"))])
}

/// The first of several token sources that has a token, kept from then on.
///
/// Until one gives a token, each is asked in turn, passing over those that
/// answer [`TransportError::LoginRequired`]. Once one has given a token it
/// alone is asked, and its `LoginRequired` is final. Any other error is
/// returned as is, choosing none, so the next attempt starts over.
pub struct FirstSignedIn<S> {
    sources: Arc<[S]>,
    chosen: Arc<OnceLock<usize>>,
}

impl<S: TokenSource> FirstSignedIn<S> {
    /// # Panics
    ///
    /// When `sources` is empty.
    pub fn new(sources: Vec<S>) -> Self {
        assert!(!sources.is_empty(), "FirstSignedIn needs a token source");
        Self {
            sources: sources.into(),
            chosen: Arc::new(OnceLock::new()),
        }
    }
}

impl<S: TokenSource> TokenSource for FirstSignedIn<S> {
    fn fresh_bearer(&self) -> BearerFuture {
        if let Some(&i) = self.chosen.get() {
            return self.sources[i].fresh_bearer();
        }
        let sources = self.sources.clone();
        let chosen = self.chosen.clone();
        Box::pin(async move {
            let mut last = None;
            for (i, source) in sources.iter().enumerate() {
                match source.fresh_bearer().await {
                    Ok(token) => {
                        let _ = chosen.set(i);
                        return Ok(token);
                    }
                    Err(err @ TransportError::LoginRequired(_)) => last = Some(err),
                    Err(err) => return Err(err),
                }
            }
            Err(last.expect("there is a source"))
        })
    }

    fn note_unauthorized(&self) {
        if let Some(&i) = self.chosen.get() {
            self.sources[i].note_unauthorized();
        }
    }
}

/// The satellite's sync endpoint on `server`, for when its answer does not
/// say: the server's own path, then the satellite mount.
pub fn sync_url_for(server: &Url) -> Result<String> {
    let mut url = with_trailing_slash(server)
        .join(SATELLITE_MOUNT)
        .and_then(|u| u.join("sync/ws"))
        .map_err(|e| Error::Connect(format!("invalid Connect server URL {server}: {e}")))?;
    to_websocket(&mut url)?;
    Ok(url.to_string())
}

/// Check the caller may sync Connect content `content_guid` on `server`,
/// open it as the browser does, and return its project.
pub async fn open_content(
    server: &Url,
    content_guid: &str,
    tokens: &dyn TokenSource,
) -> Result<ConnectProject> {
    if !is_guid(content_guid) {
        return Err(Error::Connect(format!(
            "`{content_guid}` is not a Connect content GUID"
        )));
    }
    let base = with_trailing_slash(server);
    // Both requests carry the token.
    crate::dialer::check_token_transport(&base).map_err(Error::Connect)?;
    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|e| Error::Connect(format!("could not start an HTTP client: {e}")))?;

    check_role(&client, &base, content_guid, tokens).await?;

    let url = join(&base, &format!("{SATELLITE_MOUNT}open-content"))?;
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("content_guid", content_guid)
        .finish();
    let response = send(tokens, |token| {
        client
            .post(url.clone())
            .bearer_auth(token)
            .header("hx-request", "true")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.clone())
    })
    .await?;

    let status = response.status();
    if status == StatusCode::OK
        && let Some(link) = response.headers().get("hx-redirect")
    {
        let link = link
            .to_str()
            .map_err(|_| Error::Connect("Quarto Hub answered an unreadable link".to_string()))?;
        return project_from_share_link(&base, link);
    }
    let text = excerpt(&response.text().await.unwrap_or_default());
    Err(Error::Connect(match status {
        StatusCode::OK => format!(
            "this content has a newer version on Connect than its Quarto Hub project. \
             Open it in Quarto Hub in your browser once and choose which to keep, then \
             start q2 hub again ({text})"
        ),
        StatusCode::FORBIDDEN => format!("you do not have access to edit this content: {text}"),
        StatusCode::NOT_FOUND => {
            format!("{server} does not offer Quarto Hub (no {SATELLITE_MOUNT}open-content)")
        }
        status => format!("Quarto Hub could not open this content ({status}): {text}"),
    }))
}

/// Refuse unless the caller owns or collaborates on the content.
async fn check_role(
    client: &reqwest::Client,
    base: &Url,
    content_guid: &str,
    tokens: &dyn TokenSource,
) -> Result<()> {
    let url = join(base, &format!("__api__/v1/content/{content_guid}"))?;
    let response = send(tokens, |token| client.get(url.clone()).bearer_auth(token)).await?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::NOT_FOUND => {
            return Err(Error::Connect(format!(
                "there is no content {content_guid} on this Connect server"
            )));
        }
        StatusCode::FORBIDDEN => {
            return Err(Error::Connect(
                "this content hasn't been shared with you; ask its owner for Collaborator access"
                    .to_string(),
            ));
        }
        status => {
            return Err(Error::Connect(format!(
                "Connect could not look up this content ({status})"
            )));
        }
    }
    #[derive(serde::Deserialize)]
    struct Content {
        app_role: String,
    }
    let content: Content = response
        .json()
        .await
        .map_err(|e| Error::Connect(format!("Connect answered unreadable content: {e}")))?;
    match content.app_role.as_str() {
        "owner" | "editor" => Ok(()),
        "reviewer" => Err(Error::Connect(
            "you have Reviewer access to this content. Syncing a directory would let your \
             local edits change the project, so it needs Collaborator access; ask its owner"
                .to_string(),
        )),
        _ => Err(Error::Connect(
            "you can only view this content. Syncing a directory needs Collaborator access; \
             ask its owner"
                .to_string(),
        )),
    }
}

/// Send the request `build` makes with a token, again with a fresh token
/// after each 401, up to [`MAX_REFRESHES`] times. The last answer is
/// returned whatever its status, except that a token source giving up is an
/// error carrying its hint.
async fn send(
    tokens: &dyn TokenSource,
    build: impl Fn(&str) -> reqwest::RequestBuilder,
) -> Result<reqwest::Response> {
    let mut refreshes = 0;
    loop {
        let token = tokens.fresh_bearer().await.map_err(|e| match e {
            TransportError::LoginRequired(hint) => Error::Connect(hint),
            e => Error::Connect(format!("could not get a token for Connect: {e}")),
        })?;
        let response = build(&token)
            .send()
            .await
            .map_err(|e| Error::Connect(format!("could not reach Connect: {e}")))?;
        if response.status() != StatusCode::UNAUTHORIZED || refreshes == MAX_REFRESHES {
            return Ok(response);
        }
        tokens.note_unauthorized();
        refreshes += 1;
    }
}

/// The project in the editor's share link `link`, which may be relative to
/// the Connect server `base`.
fn project_from_share_link(base: &Url, link: &str) -> Result<ConnectProject> {
    let unreadable = || Error::Connect("Quarto Hub answered an unreadable link".to_string());
    let (_, share) = link.split_once("#/share/").ok_or_else(unreadable)?;
    let (doc_id, query) = share.split_once('?').unwrap_or((share, ""));
    let doc_id = doc_id.trim_end_matches('/');
    if doc_id.is_empty() || !doc_id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(unreadable());
    }
    let server_param = url::form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == "server")
        .map(|(_, v)| v.into_owned());
    let sync_url = match server_param {
        Some(server) => {
            // Relative to the server, as the browser resolves it. The
            // bearer token is sent to whatever this resolves to, so it
            // must stay on the Connect server: an absolute or
            // scheme-relative server= elsewhere, or a cleartext
            // downgrade, would receive it.
            //
            // Nor is the server enough: Connect serves published content
            // on the same host, so the endpoint must be under the
            // satellite's mount. `join` has already folded any `..`.
            let mut url = base.join(&server).map_err(|_| unreadable())?;
            let mount = format!("{}{SATELLITE_MOUNT}", base.path());
            let off_server = url.host_str() != base.host_str()
                || url.port_or_known_default() != base.port_or_known_default()
                || (base.scheme() == "https" && matches!(url.scheme(), "http" | "ws"))
                || !url.username().is_empty()
                || url.password().is_some()
                || !url.path().starts_with(&mount);
            if off_server {
                return Err(Error::Connect(
                    "Quarto Hub named a sync endpoint that is not its own on this Connect server"
                        .to_string(),
                ));
            }
            to_websocket(&mut url)?;
            url.to_string()
        }
        None => sync_url_for(base)?,
    };
    Ok(ConnectProject {
        sync_url,
        index_doc_id: doc_id.to_string(),
    })
}

/// `http(s)://` to `ws(s)://`; a websocket URL is left as it is.
fn to_websocket(url: &mut Url) -> Result<()> {
    let scheme = match url.scheme() {
        "https" | "wss" => "wss",
        "http" | "ws" => "ws",
        other => {
            return Err(Error::Connect(format!(
                "the Connect server URL must be http:// or https://, got {other}://"
            )));
        }
    };
    url.set_scheme(scheme)
        .map_err(|()| Error::Connect(format!("cannot make a websocket URL of {url}")))
}

fn with_trailing_slash(url: &Url) -> Url {
    let mut url = url.clone();
    if !url.path().ends_with('/') {
        url.set_path(&format!("{}/", url.path()));
    }
    url
}

fn join(base: &Url, path: &str) -> Result<Url> {
    base.join(path)
        .map_err(|e| Error::Connect(format!("invalid Connect URL {base}{path}: {e}")))
}

/// Whether `s` is shaped like a content GUID (hex digits and dashes), so it
/// is safe in a URL path.
pub fn is_guid(s: &str) -> bool {
    s.len() == 36
        && s.chars().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// The first content GUID in `text`, such as a Connect dashboard URL
/// (`…/connect/#/apps/<guid>/access`), or `text` itself.
pub fn find_guid(text: &str) -> Option<&str> {
    let text = text.trim();
    (0..text.len().saturating_sub(35))
        .filter(|&i| text.is_char_boundary(i) && text.is_char_boundary(i + 36))
        .map(|i| &text[i..i + 36])
        .find(|candidate| is_guid(candidate))
}

/// The text of an HTML answer, tags dropped and whitespace collapsed,
/// shortened for an error message. Control characters become spaces: a
/// refusal must not smuggle terminal escapes.
fn excerpt(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' => in_tag = false,
            c if !in_tag && c.is_control() => text.push(' '),
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > MAX_EXCERPT_CHARS {
        let cut: String = text.chars().take(MAX_EXCERPT_CHARS).collect();
        format!("{cut}…")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0";

    #[test]
    fn guids_are_recognized_alone_and_in_urls() {
        assert!(is_guid(GUID));
        assert!(!is_guid("0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f"));
        assert!(!is_guid("../../__api__/v1/users/aaaaaaaaaaaaaaaaa"));
        assert_eq!(find_guid(GUID), Some(GUID));
        assert_eq!(
            find_guid(&format!(
                "https://c.example.com/connect/#/apps/{GUID}/access"
            )),
            Some(GUID)
        );
        assert_eq!(find_guid("no guid here"), None);
        assert_eq!(find_guid("é"), None);
    }

    #[test]
    fn share_links_give_the_project_and_its_sync_url() {
        let base = Url::parse("https://c.example.com/").unwrap();
        let link = "/__sat__/quartohub/editor/index.html#/share/abc123?server=%2F__sat__%2Fquartohub%2Fsync%2Fws&file=a.qmd";
        let got = project_from_share_link(&base, link).unwrap();
        assert_eq!(got.index_doc_id, "abc123");
        assert_eq!(
            got.sync_url,
            "wss://c.example.com/__sat__/quartohub/sync/ws"
        );

        let no_server = "/x/editor/index.html#/share/abc123";
        assert_eq!(
            project_from_share_link(&base, no_server).unwrap().sync_url,
            "wss://c.example.com/__sat__/quartohub/sync/ws"
        );
        assert!(project_from_share_link(&base, "/editor/index.html").is_err());
        assert!(project_from_share_link(&base, "/e#/share/../x?server=/").is_err());
    }

    #[test]
    fn a_sync_endpoint_off_the_server_is_refused() {
        let base = Url::parse("https://c.example.com/").unwrap();
        // An absolute server= replaces the base; the token would go to evil.
        let absolute =
            "/e/index.html#/share/abc123?server=https%3A%2F%2Fevil.example.com%2Fsync%2Fws";
        assert!(project_from_share_link(&base, absolute).is_err());
        // Scheme-relative likewise.
        let scheme_relative = "/e/index.html#/share/abc123?server=%2F%2Fevil.example.com%2Fws";
        assert!(project_from_share_link(&base, scheme_relative).is_err());
        // ws:// on the same host would downgrade an https server to cleartext.
        let downgrade = "/e/index.html#/share/abc123?server=ws%3A%2F%2Fc.example.com%2Fsync%2Fws";
        assert!(project_from_share_link(&base, downgrade).is_err());
        // An absolute URL back on the same server is fine.
        let same = "/e/index.html#/share/abc123?server=https%3A%2F%2Fc.example.com%2F__sat__%2Fquartohub%2Fsync%2Fws";
        assert_eq!(
            project_from_share_link(&base, same).unwrap().sync_url,
            "wss://c.example.com/__sat__/quartohub/sync/ws"
        );
    }

    /// Connect serves published content on the same host, so the token
    /// must go to the satellite's mount, not to any path on the server.
    #[test]
    fn a_sync_endpoint_outside_the_satellite_mount_is_refused() {
        let base = Url::parse("https://c.example.com/").unwrap();
        for server in [
            "/content/0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0/ws",
            "/__sat__/other/sync/ws",
            "/__sat__/quartohub/../../content/x/ws",
            "/__sat__/quartohub/%2e%2e/%2e%2e/content/x/ws",
            "https://user:pw@c.example.com/__sat__/quartohub/sync/ws",
        ] {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("server", server)
                .finish();
            let link = format!("/e/index.html#/share/abc123?{query}");
            assert!(
                project_from_share_link(&base, &link).is_err(),
                "{server} must be refused"
            );
        }

        // A Connect server under a path prefix has its mount under it.
        let prefixed = Url::parse("https://c.example.com/rsc/").unwrap();
        let ok = "/e#/share/abc123?server=%2Frsc%2F__sat__%2Fquartohub%2Fsync%2Fws";
        assert_eq!(
            project_from_share_link(&prefixed, ok).unwrap().sync_url,
            "wss://c.example.com/rsc/__sat__/quartohub/sync/ws"
        );
        let outside = "/e#/share/abc123?server=%2F__sat__%2Fquartohub%2Fsync%2Fws";
        assert!(project_from_share_link(&prefixed, outside).is_err());
    }

    #[tokio::test]
    async fn a_token_is_not_sent_to_connect_in_cleartext() {
        let server = Url::parse("http://192.0.2.10/").unwrap();
        let tokens = crate::dialer::StaticTokenSource::new("tok");
        let err = open_content(&server, "0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0", &tokens)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("https://"), "{err}");
    }

    #[test]
    fn the_project_debug_hides_the_index_document_id() {
        let base = Url::parse("https://c.example.com/").unwrap();
        let project = project_from_share_link(&base, "/x/editor/index.html#/share/abc123").unwrap();
        let debug = format!("{project:?}");
        assert!(!debug.contains("abc123"), "index id in Debug: {debug}");
    }

    #[test]
    fn excerpts_drop_control_characters() {
        let out = excerpt("<p>\u{1b}[31mNope\u{1b}[0m</p>");
        assert!(
            !out.chars().any(char::is_control),
            "control chars in {out:?}"
        );
        assert!(out.contains("Nope"), "{out:?}");
    }

    #[test]
    fn excerpts_drop_markup() {
        assert_eq!(
            excerpt("<div><h2>Nope</h2>\n  <p>Not   here.</p></div>"),
            "Nope Not here."
        );
        assert!(excerpt(&"x".repeat(1000)).ends_with('…'));
    }

    /// A token source that is signed in or not, counting what it is asked.
    struct Fake {
        token: Option<&'static str>,
        asked: Arc<std::sync::atomic::AtomicUsize>,
        refused: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Fake {
        fn new(token: Option<&'static str>) -> Self {
            Self {
                token,
                asked: Arc::default(),
                refused: Arc::default(),
            }
        }
    }

    impl TokenSource for Fake {
        fn fresh_bearer(&self) -> BearerFuture {
            use std::sync::atomic::Ordering;
            self.asked.fetch_add(1, Ordering::SeqCst);
            let token = self.token;
            Box::pin(async move {
                token
                    .map(String::from)
                    .ok_or_else(|| TransportError::LoginRequired("log in".into()))
            })
        }

        fn note_unauthorized(&self) {
            self.refused
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    // posit-cli keys credentials by the URL as given to `posit connect
    // login`: signed in as `https://c/`, `--server https://c` says log in.
    #[tokio::test]
    async fn the_signed_in_spelling_is_found_and_kept() {
        use std::sync::atomic::Ordering;
        let (bare, slashed) = (Fake::new(None), Fake::new(Some("tok")));
        let (bare_asked, slashed_asked) = (bare.asked.clone(), slashed.asked.clone());
        let slashed_refused = slashed.refused.clone();
        let source = FirstSignedIn::new(vec![bare, slashed]);

        assert_eq!(source.fresh_bearer().await.unwrap(), "tok");
        assert_eq!(source.fresh_bearer().await.unwrap(), "tok");
        assert_eq!(
            bare_asked.load(Ordering::SeqCst),
            1,
            "asked only until chosen"
        );
        assert_eq!(slashed_asked.load(Ordering::SeqCst), 2);

        source.note_unauthorized();
        assert_eq!(slashed_refused.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn signed_in_nowhere_asks_to_log_in() {
        let source = FirstSignedIn::new(vec![Fake::new(None), Fake::new(None)]);
        let err = source.fresh_bearer().await.unwrap_err();
        assert!(matches!(err, TransportError::LoginRequired(_)), "{err:?}");
    }

    #[test]
    fn posit_is_asked_with_both_spellings() {
        let source = posit_token_source(&Url::parse("https://c.example.com/").unwrap());
        assert_eq!(source.sources.len(), 2);
    }
}
