use super::*;
use reqwest::{Client, StatusCode, Url, header::HeaderValue};
use std::time::Duration;

/// Fixed Storage API origin and a dedicated, bucket-scoped token. Neither is
/// supplied by the request. Redirects and HTTP proxy discovery are disabled.
pub struct ObjectStorage {
    api: Url,
    client: Client,
    token: HeaderValue,
    api_key: HeaderValue,
}
impl ObjectStorage {
    pub fn new(origin: &str, token: &str, api_key: &str) -> Result<Self> {
        preflight::enabled()?;
        let api = Url::parse(origin).map_err(|_| BAD)?;
        if api.scheme() != "https"
            || api.host_str().is_none()
            || api.path() != "/"
            || !api.username().is_empty()
            || api.password().is_some()
            || api.query().is_some()
            || api.fragment().is_some()
            || token.trim().is_empty()
            || api_key.trim().is_empty()
        {
            return Err(BAD);
        }
        let mut token = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| BAD)?;
        let mut api_key = HeaderValue::from_str(api_key).map_err(|_| BAD)?;
        token.set_sensitive(true);
        api_key.set_sensitive(true);
        let client = Client::builder()
            .no_proxy()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|_| ReadError::Unavailable)?;
        Ok(Self {
            api,
            client,
            token,
            api_key,
        })
    }
    fn url(&self, item: &DeletionObject, info: bool) -> Result<Url> {
        validate(item)?;
        let mut url = self.api.clone();
        let mut path = url.path_segments_mut().map_err(|_| BAD)?;
        path.clear().extend(["storage", "v1", "object"]);
        if info {
            path.push("info");
        }
        path.push(&item.bucket).extend(item.path.split('/'));
        drop(path);
        Ok(url)
    }
    async fn call(&self, item: &DeletionObject, info: bool) -> Result<reqwest::Response> {
        let url = self.url(item, info)?;
        let req = if info {
            self.client.get(url)
        } else {
            self.client.delete(url)
        };
        req.header("apikey", self.api_key.clone())
            .header("authorization", self.token.clone())
            .send()
            .await
            .map_err(|_| ReadError::Unavailable)
    }
    pub(super) async fn remove(&self, item: &DeletionObject) -> Result<()> {
        if self.absent(item).await? {
            return Ok(());
        }
        let result = self.call(item, false).await?;
        if result.status().is_success() {
            Ok(())
        } else {
            Err(ReadError::Unavailable)
        }
    }
    pub(super) async fn absent(&self, item: &DeletionObject) -> Result<bool> {
        let mut response = self.call(item, true).await?;
        if response.status().is_success() {
            return Ok(false);
        }
        if response.status() != StatusCode::NOT_FOUND {
            return Err(ReadError::Unavailable);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| ReadError::Unavailable)? {
            if chunk.len() > 8192 - body.len() {
                return Err(ReadError::Unavailable);
            }
            body.extend_from_slice(&chunk);
        }
        let payload: Value = serde_json::from_slice(&body).map_err(|_| ReadError::Unavailable)?;
        if payload.get("code").and_then(Value::as_str) == Some("NoSuchKey") {
            Ok(true)
        } else {
            Err(ReadError::Unavailable)
        }
    }
}
pub(super) fn validate(item: &DeletionObject) -> Result<()> {
    if !matches!(item.bucket.as_str(), "portal-clean" | "portal-quarantine")
        || item.path.encode_utf16().count() > 1024
        || item.path.split('/').any(|p| {
            matches!(p, "" | "." | "..")
                || p.chars()
                    .any(|c| c.is_control() || matches!(c, '\\' | '%' | '?' | '#'))
        })
    {
        return Err(INVALID);
    }
    Ok(())
}
