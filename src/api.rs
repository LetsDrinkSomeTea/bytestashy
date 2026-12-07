//! Typed client for the ByteStash HTTP API.

use crate::error::{Error, Result};
use crate::files::MAX_BODY_BYTES;
use crate::models::{Page, Snippet, SnippetInput, SortOrder};
use reqwest::StatusCode;
use reqwest::blocking::{RequestBuilder, Response};
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, USER_AGENT};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use std::time::Duration;

/// Filters for the snippet list.
#[derive(Debug, Clone, Default)]
pub struct ListQuery {
    pub limit: u32,
    pub offset: u64,
    pub search: Option<String>,
    pub search_code: bool,
    pub language: Option<String>,
    pub categories: Vec<String>,
    pub favorites: bool,
    pub pinned: bool,
    pub recycled: bool,
    pub sort: Option<SortOrder>,
}

impl ListQuery {
    fn params(&self) -> Vec<(&'static str, String)> {
        let mut p = vec![
            ("limit", self.limit.to_string()),
            ("offset", self.offset.to_string()),
        ];
        if let Some(s) = &self.search {
            p.push(("search", s.clone()));
        }
        if self.search_code {
            p.push(("searchCode", "true".into()));
        }
        if let Some(l) = &self.language {
            p.push(("language", l.clone()));
        }
        if !self.categories.is_empty() {
            p.push(("category", self.categories.join(",")));
        }
        if self.favorites {
            p.push(("favorites", "true".into()));
        }
        if self.pinned {
            p.push(("pinned", "true".into()));
        }
        if self.recycled {
            p.push(("recycled", "true".into()));
        }
        if let Some(s) = self.sort {
            p.push(("sort", s.as_param().into()));
        }
        p
    }
}

pub struct Client {
    http: reqwest::blocking::Client,
    base: String,
}

#[derive(Deserialize)]
struct LoginResponse {
    token: String,
}

#[derive(Deserialize)]
struct KeyResponse {
    key: String,
}

impl Client {
    /// Build a client for `base_url` (any URL, including one with a base path).
    /// The API key, if any, is sent as `x-api-key` and marked sensitive.
    pub fn new(base_url: &str, api_key: Option<&str>) -> Result<Client> {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static(concat!("bytestashy/", env!("CARGO_PKG_VERSION"))),
        );
        if let Some(key) = api_key {
            let mut value = HeaderValue::from_str(key)
                .map_err(|_| Error::config("the API key contains invalid characters"))?;
            value.set_sensitive(true);
            headers.insert(HeaderName::from_static("x-api-key"), value);
        }
        let http = reqwest::blocking::Client::builder()
            .default_headers(headers)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            // Never follow redirects: they could carry the API key to another host.
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Client {
            http,
            base: crate::config::normalize_url(base_url)?,
        })
    }

    /// Web UI address of a snippet.
    pub fn snippet_url(&self, id: u64) -> String {
        format!("{}/snippets/{id}", self.base)
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/{path}", self.base)
    }

    fn send(&self, req: RequestBuilder) -> Result<Response> {
        check(req.send()?, true)
    }

    fn send_json<T: DeserializeOwned>(&self, req: RequestBuilder) -> Result<T> {
        parse(self.send(req)?)
    }

    /// Fetch one page of snippets.
    pub fn list_snippets(&self, q: &ListQuery) -> Result<Page> {
        self.send_json(self.http.get(self.url("snippets")).query(&q.params()))
    }

    /// Check that the credentials are accepted.
    pub fn verify(&self) -> Result<()> {
        self.list_snippets(&ListQuery {
            limit: 1,
            ..Default::default()
        })
        .map(|_| ())
    }

    pub fn get_snippet(&self, id: u64) -> Result<Snippet> {
        self.send_json(self.http.get(self.url(&format!("snippets/{id}"))))
    }

    pub fn create_snippet(&self, input: &SnippetInput) -> Result<Snippet> {
        let body = encode_body(input)?;
        self.send_json(
            self.http
                .post(self.url("snippets"))
                .header(CONTENT_TYPE, "application/json")
                .body(body),
        )
    }

    pub fn update_snippet(&self, id: u64, input: &SnippetInput) -> Result<Snippet> {
        let body = encode_body(input)?;
        self.send_json(
            self.http
                .put(self.url(&format!("snippets/{id}")))
                .header(CONTENT_TYPE, "application/json")
                .body(body),
        )
    }

    pub fn delete_snippet(&self, id: u64) -> Result<()> {
        self.send(self.http.delete(self.url(&format!("snippets/{id}"))))
            .map(|_| ())
    }

    pub fn recycle_snippet(&self, id: u64) -> Result<()> {
        self.send(self.http.patch(self.url(&format!("snippets/{id}/recycle"))))
            .map(|_| ())
    }

    pub fn restore_snippet(&self, id: u64) -> Result<()> {
        self.send(self.http.patch(self.url(&format!("snippets/{id}/restore"))))
            .map(|_| ())
    }

    pub fn set_pinned(&self, id: u64, pinned: bool) -> Result<()> {
        self.send(
            self.http
                .patch(self.url(&format!("snippets/{id}/pin")))
                .json(&json!({ "is_pinned": pinned })),
        )
        .map(|_| ())
    }

    pub fn set_favorite(&self, id: u64, favorite: bool) -> Result<()> {
        self.send(
            self.http
                .patch(self.url(&format!("snippets/{id}/favorite")))
                .json(&json!({ "is_favorite": favorite })),
        )
        .map(|_| ())
    }

    /// Log in with username and password; returns a JWT.
    pub fn login(&self, username: &str, password: &str) -> Result<String> {
        let resp = self
            .http
            .post(self.url("auth/login"))
            .json(&json!({ "username": username, "password": password }))
            .send()?;
        if resp.status() == StatusCode::UNAUTHORIZED {
            return Err(Error::Unauthorized("invalid username or password".into()));
        }
        let data: LoginResponse = parse(check(resp, false)?)?;
        Ok(data.token)
    }

    /// Create a new API key using a JWT from [`Client::login`].
    pub fn create_api_key(&self, jwt: &str, name: &str) -> Result<String> {
        let mut auth = HeaderValue::from_str(&format!("bearer {jwt}"))
            .map_err(|_| Error::config("the server returned an invalid token"))?;
        auth.set_sensitive(true);
        let resp = self
            .http
            .post(self.url("keys"))
            .header(HeaderName::from_static("bytestashauth"), auth)
            .json(&json!({ "name": name }))
            .send()?;
        let data: KeyResponse = parse(check(resp, false)?)?;
        Ok(data.key)
    }
}

/// Serialize a request body and enforce the server's size limit on the real
/// JSON length (escaping can make it much larger than the raw code).
fn encode_body(input: &SnippetInput) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(input)
        .map_err(|e| Error::invalid(format!("cannot encode the snippet: {e}")))?;
    if body.len() >= MAX_BODY_BYTES {
        return Err(Error::invalid(format!(
            "snippet too large: the request would be {} bytes, the server limit is about 2 MB",
            body.len()
        )));
    }
    Ok(body)
}

/// Extract the human readable message from an error body.
fn error_message(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    ["error", "message"]
        .iter()
        .find_map(|k| v.get(k).and_then(|m| m.as_str()))
        .map(str::to_string)
}

/// Turn non-success responses into errors.
fn check(resp: Response, auth_hint: bool) -> Result<Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    if status.is_redirection() {
        let target = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("another address")
            .to_string();
        let target = crate::ui::truncate(&target, 200);
        return Err(Error::Api {
            status: status.as_u16(),
            message: format!("server redirected to {target}; use that address as the URL"),
        });
    }
    let body = resp.text().unwrap_or_default();
    // The message comes from the server: never show control characters.
    let message = error_message(&body)
        .map(|m| crate::ui::truncate(&m, 300))
        .unwrap_or_else(|| {
            let t = crate::ui::truncate(body.trim(), 200);
            if t.is_empty() {
                status.canonical_reason().unwrap_or("request failed").into()
            } else {
                t
            }
        });
    Err(match status {
        StatusCode::UNAUTHORIZED if auth_hint => Error::Unauthorized(format!(
            "authentication failed: {message} (check BYTESTASH_API_KEY or run `bytestashy login`)"
        )),
        StatusCode::UNAUTHORIZED => Error::Unauthorized(message),
        StatusCode::NOT_FOUND => Error::NotFound(message),
        StatusCode::PAYLOAD_TOO_LARGE => Error::Api {
            status: 413,
            message: "snippet too large (the server accepts about 2 MB per request)".into(),
        },
        _ => Error::Api {
            status: status.as_u16(),
            message,
        },
    })
}

fn parse<T: DeserializeOwned>(resp: Response) -> Result<T> {
    let status = resp.status().as_u16();
    resp.json().map_err(|e| Error::Api {
        status,
        message: format!("unexpected response from server: {}", e.without_url()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_message_from_json() {
        assert_eq!(
            error_message(r#"{"error":"nope"}"#).as_deref(),
            Some("nope")
        );
        assert_eq!(error_message(r#"{"message":"m"}"#).as_deref(), Some("m"));
        assert_eq!(error_message("<html>"), None);
    }

    #[test]
    fn query_params() {
        let q = ListQuery {
            limit: 20,
            offset: 40,
            search: Some("a b".into()),
            search_code: true,
            categories: vec!["x".into(), "y".into()],
            sort: Some(SortOrder::AlphaDesc),
            favorites: true,
            ..Default::default()
        };
        let p = q.params();
        assert!(p.contains(&("offset", "40".into())));
        assert!(p.contains(&("searchCode", "true".into())));
        assert!(p.contains(&("category", "x,y".into())));
        assert!(p.contains(&("sort", "alpha-desc".into())));
        assert!(p.contains(&("favorites", "true".into())));
        assert!(!p.iter().any(|(k, _)| *k == "pinned"));
    }

    #[test]
    fn urls_with_base_path() {
        let c = Client::new("https://h.example/bytestash/", None).unwrap();
        assert_eq!(
            c.url("snippets"),
            "https://h.example/bytestash/api/snippets"
        );
        assert_eq!(c.snippet_url(5), "https://h.example/bytestash/snippets/5");
    }

    #[test]
    fn body_limit_uses_serialized_length() {
        let input = |code: String| SnippetInput {
            title: "t".into(),
            description: String::new(),
            is_public: false,
            categories: vec![],
            fragments: vec![crate::models::FragmentInput {
                file_name: "a".into(),
                code,
                language: "plaintext".into(),
                position: 0,
            }],
        };
        assert!(encode_body(&input("x".repeat(1_000_000))).is_ok());
        // 1 MB of quotes is 2 MB of JSON
        let err = encode_body(&input("\"".repeat(1_000_000))).unwrap_err();
        assert!(err.to_string().contains("too large"));
        assert_eq!(err.exit_code(), 2);
    }

    #[test]
    fn invalid_key_error_does_not_leak_key() {
        let err = Client::new("https://h.example", Some("bad\nkey"))
            .err()
            .unwrap();
        assert!(!err.to_string().contains("bad"));
    }
}
