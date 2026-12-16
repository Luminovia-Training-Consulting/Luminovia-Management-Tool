use super::super::health_policy::{JWKS_LIMIT, REST_LIMIT, internal_rest_ready, public_jwks};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

const ORIGIN: &str = "https://cms.luminovia.org";
const MAX_BYTES: usize = 2 * 1024 * 1024;

fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .timeout(Duration::from_secs(8))
        .build()
        .ok()
}

async fn probe(
    client: &reqwest::Client,
    path: &str,
    key: Option<&str>,
    limit: usize,
) -> Option<Vec<u8>> {
    let url = format!("{ORIGIN}{path}");
    let mut request = client
        .get(url)
        .header("Cache-Control", "no-cache")
        .header("User-Agent", "Luminovia-Deployment-Monitor/1");
    if let Some(key) = key {
        request = request.header("apikey", key);
    }
    let mut response = request.send().await.ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len().checked_add(chunk.len())? > limit {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

fn publishable(root: &Path) -> Option<String> {
    let bytes = zeroize::Zeroizing::new(
        super::files::limited(&root.join("private/selfhost.env"), true).ok()?,
    );
    let text = std::str::from_utf8(&bytes).ok()?;
    let mut matches = text
        .lines()
        .filter_map(|line| line.strip_prefix("SUPABASE_PUBLISHABLE_KEY="));
    let value = matches.next()?.trim().trim_matches(['"', '\'']);
    if matches.next().is_some()
        || !value.strip_prefix("sb_publishable_").is_some_and(|tail| {
            !tail.is_empty()
                && tail
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
    {
        return None;
    }
    Some(value.to_owned())
}

pub(super) async fn health(root: &Path, installed: Option<&str>) -> Value {
    let Some(client) = client() else {
        return json!({"frontend":"unverified", "auth":"unverified","rest":"unverified"});
    };
    let key = publishable(root);
    let (body, auth, rest) = match key.as_deref() {
        Some(key) => {
            let (body, auth, jwks, capabilities) = tokio::join!(
                probe(&client, "", None, MAX_BYTES),
                probe(&client, "/backend/auth/v1/health", Some(key), MAX_BYTES),
                probe(
                    &client,
                    "/backend/auth/v1/.well-known/jwks.json",
                    Some(key),
                    JWKS_LIMIT
                ),
                probe(
                    &client,
                    "/backend/rest/v1/rpc/installation_capabilities",
                    Some(key),
                    REST_LIMIT
                ),
            );
            (
                body,
                if auth.is_some() && jwks.as_deref().is_some_and(public_jwks) {
                    "ok"
                } else {
                    "unreachable"
                },
                if capabilities.as_deref().is_some_and(internal_rest_ready) {
                    "ok"
                } else {
                    "unreachable"
                },
            )
        }
        None => (
            probe(&client, "", None, MAX_BYTES).await,
            "unverified",
            "unverified",
        ),
    };
    let mut frontend = if body.is_some() {
        "unverified"
    } else {
        "unreachable"
    };
    if let (Some(body), Some(installed)) = (body.as_ref(), installed) {
        let expected = root.join("www/releases").join(installed).join("index.html");
        if let Ok(bytes) = super::files::limited(&expected, false) {
            frontend = if !bytes.is_empty() && bytes == *body {
                "ok"
            } else {
                "drift"
            };
        }
    }

    json!({"frontend":frontend,"auth":auth,"rest":rest})
}
