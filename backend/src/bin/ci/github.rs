//! Bounded GitHub REST and sealed-GraphQL HTTP client with strict origin/path validation.

use super::CiError;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::{
    Client, StatusCode, Url,
    header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT},
    redirect::Policy,
};
use serde_json::Value;
use std::future::Future;
use std::time::Duration;

/// Canonical GitHub repository owning CI, PR metadata, and auto-merge automation.
pub const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
/// Canonical API path prefix for repository resources.
pub const REPO_PREFIX: &str = "/repos/Luminovia-Training-Consulting/Luminovia-Management-Tool";
/// Canonical GitHub API origin.
pub const GITHUB_API_ORIGIN: &str = "https://api.github.com";
/// Pinned GitHub REST API version header.
pub const GITHUB_API_VERSION: &str = "2026-03-10";
const GITHUB_USER_AGENT: &str = "Luminovia-CI/1";
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Sealed read-only GraphQL query for exact check-suite push attribution.
pub const PUSH_QUERY: &str = "query($id: ID!) { node(id: $id) { __typename ... on CheckSuite { id databaseId commit { oid repository { nameWithOwner } } push { nextSha previousSha pusher { __typename login ... on User { databaseId } ... on Bot { databaseId } } repository { nameWithOwner } } } } }";

/// Matches JavaScript `encodeURIComponent` unreserved set (`A-Za-z0-9 - _ . ! ~ * ' ( )`).
const URI_COMPONENT_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// Percent-encode a URI path/query component identically to JavaScript `encodeURIComponent`.
pub fn encode_uri_component(input: &str) -> String {
    utf8_percent_encode(input, URI_COMPONENT_ENCODE_SET).to_string()
}

/// Percent-encode a GitHub npm package name (`@scope/pkg` -> `%40scope/pkg`) for purls.
pub fn encode_purl_npm_name(name: &str) -> String {
    encode_uri_component(name).replace("%2F", "/")
}

/// HTTP methods permitted through the bounded GitHub transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
}

impl HttpMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
        }
    }
}

/// Per-request options for `GitHubTransport`.
#[derive(Clone, Copy, Debug)]
pub struct RequestOptions<'a> {
    pub method: HttpMethod,
    pub body: Option<&'a Value>,
    pub allow_missing: bool,
}

impl Default for RequestOptions<'_> {
    fn default() -> Self {
        Self {
            method: HttpMethod::Get,
            body: None,
            allow_missing: false,
        }
    }
}

/// Async transport abstraction for GitHub API requests (mocked cleanly in unit tests).
pub trait GitHubTransport {
    fn request(
        &self,
        path: &str,
        options: RequestOptions<'_>,
    ) -> impl Future<Output = Result<Option<Value>, CiError>>;
}

/// Validate that a GraphQL request is exclusively the sealed push-attribution read query.
pub fn is_push_read(path: &str, method: HttpMethod, body: Option<&Value>) -> bool {
    if path != "/graphql" || method != HttpMethod::Post {
        return false;
    }
    let Some(obj) = body.and_then(Value::as_object) else {
        return false;
    };
    if obj.len() != 2 {
        return false;
    }
    if obj.get("query").and_then(Value::as_str) != Some(PUSH_QUERY) {
        return false;
    }
    let Some(vars) = obj.get("variables").and_then(Value::as_object) else {
        return false;
    };
    if vars.len() != 1 {
        return false;
    }
    let Some(id) = vars.get("id").and_then(Value::as_str) else {
        return false;
    };
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'=' | b'-'))
}

/// Validate `path` against `base_origin` after WHATWG URL normalization, refusing traversal
/// or cross-origin redirects.
pub fn validate_api_url(
    base_origin: &str,
    path: &str,
    method: HttpMethod,
    body: Option<&Value>,
    allow_graphql: bool,
) -> Result<Url, CiError> {
    let push_read = allow_graphql && is_push_read(path, method, body);
    let repo_prefix_slash = format!("{REPO_PREFIX}/");
    if !push_read && !path.starts_with(&repo_prefix_slash) {
        return Err(CiError::GitHub(
            "Invalid or incomplete GitHub response.".to_owned(),
        ));
    }
    let base = Url::parse(base_origin)
        .map_err(|_| CiError::GitHub("Invalid GitHub base origin.".to_owned()))?;
    let url = base
        .join(path)
        .map_err(|_| CiError::GitHub("Invalid GitHub API request path.".to_owned()))?;
    if url.origin() != base.origin() {
        return Err(CiError::GitHub(
            "Foreign GitHub API origin refused.".to_owned(),
        ));
    }
    let normalized_path = url.path();
    let allowed = if push_read {
        normalized_path == "/graphql"
    } else {
        normalized_path.starts_with(&repo_prefix_slash)
    };
    if !allowed {
        return Err(CiError::GitHub(
            "Foreign GitHub API path refused.".to_owned(),
        ));
    }
    Ok(url)
}

/// Hardened `reqwest`-backed GitHub API client with explicit timeouts, disabled proxies,
/// disabled redirects, and bounded response buffering.
#[derive(Clone, Debug)]
pub struct ReqwestGitHubClient {
    client: Client,
    base_origin: String,
    token: String,
    allow_graphql: bool,
    err_context: &'static str,
}

impl ReqwestGitHubClient {
    /// Construct a production HTTPS-only GitHub API client.
    pub fn new(
        token: impl Into<String>,
        timeout: Duration,
        allow_graphql: bool,
        err_context: &'static str,
    ) -> Result<Self, CiError> {
        let token = token.into();
        if token.is_empty() {
            return Err(CiError::GitHub(format!(
                "{err_context}: missing GitHub token."
            )));
        }
        let client = Client::builder()
            .use_native_tls()
            .no_proxy()
            .redirect(Policy::none())
            .https_only(true)
            .connect_timeout(Duration::from_secs(10))
            .timeout(timeout)
            .build()
            .map_err(|_| {
                CiError::GitHub(format!("{err_context}: client initialization failed."))
            })?;
        Ok(Self {
            client,
            base_origin: GITHUB_API_ORIGIN.to_owned(),
            token,
            allow_graphql,
            err_context,
        })
    }

    #[cfg(test)]
    pub fn new_for_test(
        base_origin: impl Into<String>,
        token: impl Into<String>,
        timeout: Duration,
        allow_graphql: bool,
        err_context: &'static str,
    ) -> Result<Self, CiError> {
        let token = token.into();
        if token.is_empty() {
            return Err(CiError::GitHub(format!(
                "{err_context}: missing GitHub token."
            )));
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(timeout)
            .build()
            .map_err(|_| {
                CiError::GitHub(format!("{err_context}: client initialization failed."))
            })?;
        Ok(Self {
            client,
            base_origin: base_origin.into().trim_end_matches('/').to_owned(),
            token,
            allow_graphql,
            err_context,
        })
    }
}

impl GitHubTransport for ReqwestGitHubClient {
    async fn request(
        &self,
        path: &str,
        options: RequestOptions<'_>,
    ) -> Result<Option<Value>, CiError> {
        let url = validate_api_url(
            &self.base_origin,
            path,
            options.method,
            options.body,
            self.allow_graphql,
        )?;
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
        headers.insert(USER_AGENT, HeaderValue::from_static(GITHUB_USER_AGENT));
        headers.insert(
            "X-GitHub-Api-Version",
            HeaderValue::from_static(GITHUB_API_VERSION),
        );
        let auth_value = HeaderValue::from_str(&format!("Bearer {}", self.token))
            .map_err(|_| CiError::GitHub(format!("{}: invalid GitHub token.", self.err_context)))?;
        headers.insert(AUTHORIZATION, auth_value);
        if options.body.is_some() {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        }

        let req = match options.method {
            HttpMethod::Get => self.client.get(url),
            HttpMethod::Post => self.client.post(url),
            HttpMethod::Put => self.client.put(url),
        }
        .headers(headers);

        let req = if let Some(body) = options.body {
            let encoded = serde_json::to_vec(body).map_err(|_| {
                CiError::Json("Failed to serialize GitHub request body.".to_owned())
            })?;
            req.body(encoded)
        } else {
            req
        };

        let mut response = req
            .send()
            .await
            .map_err(|_| CiError::GitHub(format!("{} failed.", self.err_context)))?;
        let status = response.status();
        if options.allow_missing && status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if status == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(CiError::GitHub(format!(
                "{} rejected ({}); no merge confirmed.",
                self.err_context,
                status.as_u16()
            )));
        }

        if response
            .content_length()
            .is_some_and(|len| len > MAX_RESPONSE_BYTES as u64)
        {
            return Err(CiError::GitHub(format!(
                "{} returned an oversized response.",
                self.err_context
            )));
        }

        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| CiError::GitHub(format!("{} failed.", self.err_context)))?
        {
            let next = bytes
                .len()
                .checked_add(chunk.len())
                .ok_or_else(|| CiError::GitHub("GitHub response size overflow.".to_owned()))?;
            if next > MAX_RESPONSE_BYTES {
                return Err(CiError::GitHub(format!(
                    "{} returned an oversized response.",
                    self.err_context
                )));
            }
            bytes.extend_from_slice(&chunk);
        }

        if bytes.is_empty() {
            return Ok(None);
        }

        let parsed: Value = serde_json::from_slice(&bytes)
            .map_err(|_| CiError::Json("GitHub returned invalid JSON.".to_owned()))?;
        Ok(Some(parsed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_url_validation_blocks_traversal_and_foreign_origins() {
        for bad in [
            "https://evil.invalid",
            &format!("{REPO_PREFIX}/%2e%2e/other/pulls/31"),
            &format!("{REPO_PREFIX}/..\\other"),
            "/graphql",
        ] {
            assert!(
                validate_api_url(GITHUB_API_ORIGIN, bad, HttpMethod::Get, None, true).is_err(),
                "{bad}"
            );
        }
        assert!(
            validate_api_url(
                GITHUB_API_ORIGIN,
                &format!("{REPO_PREFIX}/compare/abc...def"),
                HttpMethod::Get,
                None,
                true
            )
            .is_ok()
        );
    }

    #[test]
    fn percent_encoding_matches_encode_uri_component() {
        assert_eq!(
            encode_uri_component("dependabot[bot]"),
            "dependabot%5Bbot%5D"
        );
        assert_eq!(encode_purl_npm_name("@example/edge"), "%40example/edge");
        assert_eq!(encode_uri_component("1.2.3+build.1"), "1.2.3%2Bbuild.1");
    }
}
