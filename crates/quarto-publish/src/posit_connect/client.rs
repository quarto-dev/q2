//! Typed client for the parts of the Posit Connect API a publish uses
//! (`/__api__/v1/…`). All requests go through [`PublishHost::http`], so
//! tests drive the whole flow against canned responses.
//!
//! Auth header: `Authorization: Key <api key>` for an API key (what Q1
//! and rsconnect send), `Authorization: Bearer <token>` for an OAuth
//! access token from `posit connect token`. See [`ConnectAuth`].

use serde::Deserialize;

use crate::host::{HttpBody, HttpMethod, HttpRequest, HttpResponse, PublishHost};
use crate::types::PublishError;

use super::PROVIDER_NAME;

/// `GET /v1/user`.
#[derive(Debug, Clone, Deserialize)]
pub struct User {
    pub username: String,
    #[serde(default)]
    pub user_role: Option<String>,
}

/// A content item (`GET/POST /v1/content`).
#[derive(Debug, Clone, Deserialize)]
pub struct Content {
    pub guid: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content_url: Option<String>,
    #[serde(default)]
    pub dashboard_url: Option<String>,
}

/// `POST /v1/content/{guid}/bundles`.
#[derive(Debug, Clone, Deserialize)]
pub struct Bundle {
    pub id: String,
}

/// `POST /v1/content/{guid}/deploy`.
#[derive(Debug, Clone, Deserialize)]
pub struct Deploy {
    pub task_id: String,
}

/// `GET /v1/tasks/{id}`.
#[derive(Debug, Clone, Deserialize)]
pub struct Task {
    #[serde(default)]
    pub output: Vec<String>,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub code: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
    /// Index to pass as `first` on the next poll.
    #[serde(default)]
    pub last: Option<u64>,
}

/// Outcome of `POST /v1/content` (create may collide on `name`).
pub enum CreateResult {
    Created(Content),
    NameTaken,
}

/// What a request authenticates with.
#[derive(Clone, PartialEq, Eq)]
pub enum ConnectAuth {
    /// A Connect API key.
    ApiKey(String),
    /// An OAuth access token.
    Bearer(String),
}

impl ConnectAuth {
    /// The `Authorization` header value.
    pub fn header_value(&self) -> String {
        match self {
            ConnectAuth::ApiKey(key) => format!("Key {key}"),
            ConnectAuth::Bearer(token) => format!("Bearer {token}"),
        }
    }
}

impl std::fmt::Debug for ConnectAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ConnectAuth::ApiKey(_) => "ApiKey(<redacted>)",
            ConnectAuth::Bearer(_) => "Bearer(<redacted>)",
        })
    }
}

pub struct ConnectClient<'h> {
    host: &'h dyn PublishHost,
    /// Normalized server URL (scheme, trailing slash).
    server: String,
    /// The `Authorization` header value ([`ConnectAuth::header_value`]).
    authorization: String,
}

impl<'h> ConnectClient<'h> {
    /// `authorization` is the whole `Authorization` header value, as
    /// [`ConnectAuth::header_value`] gives it.
    pub fn new(host: &'h dyn PublishHost, server: &str, authorization: &str) -> Self {
        Self {
            host,
            server: server.to_string(),
            authorization: authorization.to_string(),
        }
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    fn request(&self, method: HttpMethod, path: &str) -> HttpRequest {
        HttpRequest::new(method, format!("{}__api__/v1/{path}", self.server))
            .header("Authorization", self.authorization.clone())
            .header("Accept", "application/json")
    }

    async fn send(&self, req: HttpRequest) -> Result<HttpResponse, PublishError> {
        let what = format!("{} {}", req.method.as_str(), req.url);
        self.host
            .http(req)
            .await
            .map_err(|e| PublishError::UnableToPublish {
                provider: PROVIDER_NAME,
                message: format!("could not reach Posit Connect ({what}): {e}"),
            })
    }

    /// The account the credential belongs to.
    pub async fn whoami(&self) -> Result<User, PublishError> {
        let resp = self.send(self.request(HttpMethod::Get, "user")).await?;
        if resp.status == 401 {
            return Err(PublishError::Unauthorized {
                provider: PROVIDER_NAME,
                source: anyhow::anyhow!(
                    "Posit Connect at {} rejected the {} (HTTP 401)",
                    self.server,
                    if self.authorization.starts_with("Bearer ") {
                        "access token"
                    } else {
                        "API key"
                    }
                ),
            });
        }
        parse(&resp, "GET user")
    }

    /// `Ok(None)` when the content no longer exists (404).
    pub async fn get_content(&self, guid: &str) -> Result<Option<Content>, PublishError> {
        let resp = self
            .send(self.request(HttpMethod::Get, &format!("content/{guid}")))
            .await?;
        if resp.status == 404 {
            return Ok(None);
        }
        parse(&resp, "GET content").map(Some)
    }

    pub async fn create_content(
        &self,
        name: &str,
        title: &str,
    ) -> Result<CreateResult, PublishError> {
        let req = self
            .request(HttpMethod::Post, "content")
            .json(serde_json::json!({"name": name, "title": title}));
        let resp = self.send(req).await?;
        if resp.status == 409 {
            return Ok(CreateResult::NameTaken);
        }
        parse(&resp, "POST content").map(CreateResult::Created)
    }

    pub async fn set_title(&self, guid: &str, title: &str) -> Result<(), PublishError> {
        let req = self
            .request(HttpMethod::Patch, &format!("content/{guid}"))
            .json(serde_json::json!({"title": title}));
        let resp = self.send(req).await?;
        parse::<serde_json::Value>(&resp, "PATCH content").map(|_| ())
    }

    pub async fn upload_bundle(
        &self,
        guid: &str,
        bundle: &std::path::Path,
    ) -> Result<Bundle, PublishError> {
        let req = self
            .request(HttpMethod::Post, &format!("content/{guid}/bundles"))
            .body(HttpBody::File {
                content_type: "application/gzip".to_string(),
                path: bundle.to_path_buf(),
            });
        let resp = self.send(req).await?;
        parse(&resp, "POST bundles")
    }

    pub async fn deploy(&self, guid: &str, bundle_id: &str) -> Result<Deploy, PublishError> {
        let req = self
            .request(HttpMethod::Post, &format!("content/{guid}/deploy"))
            .json(serde_json::json!({"bundle_id": bundle_id}));
        let resp = self.send(req).await?;
        parse(&resp, "POST deploy")
    }

    /// One long-poll of a task: Connect holds the request until there
    /// is new output or the task finishes (`wait`, at most 20 s).
    pub async fn poll_task(&self, task_id: &str, first: u64) -> Result<Task, PublishError> {
        let resp = self
            .send(self.request(
                HttpMethod::Get,
                &format!("tasks/{task_id}?first={first}&wait=1"),
            ))
            .await?;
        parse(&resp, "GET task")
    }
}

/// Decode a 2xx response, or turn a non-2xx into a `PublishError`
/// carrying Connect's own error message when it sent one
/// (`{"code": …, "error": "…"}`).
fn parse<T: serde::de::DeserializeOwned>(
    resp: &HttpResponse,
    what: &str,
) -> Result<T, PublishError> {
    if resp.is_success() {
        return resp.json().map_err(|e| PublishError::UnableToPublish {
            provider: PROVIDER_NAME,
            message: format!("unexpected response to {what}: {e}"),
        });
    }
    let detail = serde_json::from_slice::<serde_json::Value>(&resp.body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
        .unwrap_or_else(|| {
            let text = resp.body_text();
            let text = text.trim();
            if text.len() > 200 {
                format!("{}…", &text[..text.floor_char_boundary(200)])
            } else {
                text.to_string()
            }
        });
    let message = format!("{what} failed (HTTP {}): {detail}", resp.status);
    Err(match resp.status {
        401 | 403 => PublishError::Unauthorized {
            provider: PROVIDER_NAME,
            source: anyhow::anyhow!(message),
        },
        404 => PublishError::NotFound {
            provider: PROVIDER_NAME,
            source: anyhow::anyhow!(message),
        },
        _ => PublishError::UnableToPublish {
            provider: PROVIDER_NAME,
            message,
        },
    })
}
