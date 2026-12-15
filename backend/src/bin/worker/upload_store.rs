//! Private immutable upload objects used by the native files worker.
impl super::document_http::Service {
    pub(super) fn object_url(
        &self,
        bucket: &str,
        path: &str,
        info: bool,
    ) -> Result<reqwest::Url, u16> {
        if self.secret.is_empty()
            || self.secret.len() > 8192
            || !matches!(bucket, "portal-clean" | "portal-quarantine")
            || path.is_empty()
            || path.len() > 2048
            || path.contains(['\\', '?', '#'])
            || path.chars().any(char::is_control)
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
        {
            return Err(503);
        }
        let mut url = self.root.clone();
        let mut segments = url.path_segments_mut().map_err(|_| 503u16)?;
        segments.pop_if_empty();
        segments.extend(["backend", "storage", "v1", "object"]);
        if info {
            segments.push("info");
        }
        segments.push(bucket);
        for part in path.split('/') {
            segments.push(part);
        }
        drop(segments);
        Ok(url)
    }

    pub(super) async fn upload(
        &self,
        clean: bool,
        path: &str,
        mime: &str,
        bytes: bytes::Bytes,
    ) -> Result<(), u16> {
        if mime.is_empty() || mime.len() > 128 || mime.bytes().any(|b| b.is_ascii_control()) {
            return Err(503);
        }
        let url = self.object_url(
            if clean {
                "portal-clean"
            } else {
                "portal-quarantine"
            },
            path,
            false,
        )?;
        let resp = self
            .client
            .post(url)
            .timeout(std::time::Duration::from_secs(28))
            .header("apikey", self.secret.as_str())
            .bearer_auth(self.secret.as_str())
            .header(reqwest::header::CONTENT_TYPE, mime)
            .header("x-upsert", "false")
            .header("cache-control", "max-age=0")
            .body(bytes)
            .send()
            .await
            .map_err(|_| 503u16)?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(503)
        }
    }

    pub(super) async fn quarantine(
        &self,
        path: &str,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, u16> {
        if limit == 0 || limit > 100 * 1024 * 1024 {
            return Err(503);
        }
        let url = self.object_url("portal-quarantine", path, false)?;
        let mut resp = self
            .client
            .get(url)
            .timeout(std::time::Duration::from_secs(28))
            .header("apikey", self.secret.as_str())
            .bearer_auth(self.secret.as_str())
            .send()
            .await
            .map_err(|_| 503u16)?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            missing(resp).await?;
            return Ok(None);
        }
        if resp.status() != reqwest::StatusCode::OK {
            return Err(503);
        }
        if resp.content_length().is_some_and(|n| n > limit as u64) {
            return Err(409);
        }
        let mut data = Vec::with_capacity(limit.min(64 * 1024));
        while let Some(chunk) = resp.chunk().await.map_err(|_| 503u16)? {
            if data.len().saturating_add(chunk.len()) > limit {
                return Err(409);
            }
            data.extend_from_slice(&chunk);
        }
        Ok(Some(data))
    }

    pub(super) async fn remove_upload(&self, clean: bool, path: &str) -> Result<(), u16> {
        let url = self.object_url(
            if clean {
                "portal-clean"
            } else {
                "portal-quarantine"
            },
            path,
            false,
        )?;
        let resp = self
            .client
            .delete(url)
            .timeout(std::time::Duration::from_secs(8))
            .header("apikey", self.secret.as_str())
            .bearer_auth(self.secret.as_str())
            .send()
            .await
            .map_err(|_| 503u16)?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return missing(resp).await;
        }
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(503)
        }
    }
}

// A route error must never be mistaken for an absent immutable object.
pub(super) async fn missing(mut response: reqwest::Response) -> Result<(), u16> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| 503u16)? {
        if bytes.len().saturating_add(chunk.len()) > 4096 {
            return Err(503);
        }
        bytes.extend_from_slice(&chunk);
    }
    let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| 503u16)?;
    if body["code"] == "NoSuchKey" {
        Ok(())
    } else {
        Err(503)
    }
}
