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
//! Both requests carry the bearer token. A 401 asks the token source for a
//! fresh token once (`posit connect token --refresh`).
//!
//! See `claude-notes/plans/2026-12-07-hub-sync-with-connect.md`.

use std::time::Duration;

use reqwest::StatusCode;
use url::Url;

use crate::dialer::{CommandTokenSource, TokenSource, TransportError};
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectProject {
    /// The satellite's sync endpoint, `ws://` or `wss://`.
    pub sync_url: String,
    /// The project's index document id. A bearer token: never log it.
    pub index_doc_id: String,
}

/// `posit connect token` for `server`: refreshed with `--refresh` after a
/// 401, and telling the user to log in when posit-cli says so.
pub fn posit_token_source(server: &Url) -> CommandTokenSource {
    let server = server.as_str().trim_end_matches('/');
    CommandTokenSource::new(
        ["posit", "connect", "token", "--server", server]
            .map(String::from)
            .to_vec(),
    )
    .expect("the command is not empty")
    .with_refresh_arg("--refresh")
    .with_login_hint(format!(
        "you are not signed in to {server}: run `posit connect login --server {server}`, \
         then start q2 hub again"
    ))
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
            // Relative to the server, as the browser resolves it.
            let mut url = base.join(&server).map_err(|_| unreadable())?;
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
/// shortened for an error message.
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
            find_guid(&format!("https://c.example.com/connect/#/apps/{GUID}/access")),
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
        assert_eq!(got.sync_url, "wss://c.example.com/__sat__/quartohub/sync/ws");

        let no_server = "/x/editor/index.html#/share/abc123";
        assert_eq!(
            project_from_share_link(&base, no_server).unwrap().sync_url,
            "wss://c.example.com/__sat__/quartohub/sync/ws"
        );
        assert!(project_from_share_link(&base, "/editor/index.html").is_err());
        assert!(project_from_share_link(&base, "/e#/share/../x?server=/").is_err());
    }

    #[test]
    fn excerpts_drop_markup() {
        assert_eq!(
            excerpt("<div><h2>Nope</h2>\n  <p>Not   here.</p></div>"),
            "Nope Not here."
        );
        assert!(excerpt(&"x".repeat(1000)).ends_with('…'));
    }

}
