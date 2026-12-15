use sha2::{Digest, Sha256};

const MAX_DOCUMENT_BYTES: usize = 100 * 1024 * 1024;

/// Download one authorized object from the private clean bucket and verify it
/// before exposing bytes to the PDF/document response layer.
impl super::document_http::Service {
    pub(super) async fn download(
        &self,
        object_path: &str,
        exact_size: Option<usize>,
        expected_sha256: &str,
    ) -> Result<Vec<u8>, ()> {
        const UNAVAILABLE: () = ();
        if !valid_digest(expected_sha256) {
            return Err(());
        }
        let bytes = self
            .clean(object_path, exact_size.unwrap_or(MAX_DOCUMENT_BYTES))
            .await
            .map_err(|_| ())?;
        if exact_size.is_some_and(|size| bytes.len() != size)
            || !digest_matches(&bytes, expected_sha256)
        {
            return Err(UNAVAILABLE);
        }
        Ok(bytes)
    }

    fn clean_url(&self, object_path: &str) -> Result<reqwest::Url, u16> {
        let credential = self.secret.as_str();
        const UNAVAILABLE: u16 = 503;
        if credential.is_empty()
            || credential.len() > 8192
            || credential.bytes().any(|c| c.is_ascii_whitespace())
            || object_path.is_empty()
            || object_path.len() > 2048
            || object_path.contains(['\\', '?', '#'])
            || object_path.chars().any(char::is_control)
            || object_path
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(UNAVAILABLE);
        }
        let mut url = self.root.clone();
        {
            let mut segments = url.path_segments_mut().map_err(|_| UNAVAILABLE)?;
            segments.pop_if_empty();
            segments
                .push("backend")
                .push("storage")
                .push("v1")
                .push("object")
                .push("portal-clean");
            for segment in object_path.split('/') {
                segments.push(segment);
            }
        }
        Ok(url)
    }
    pub(super) async fn exists(&self, path: &str) -> Result<bool, u16> {
        let url = self.clean_url(path)?;
        let response = self
            .client
            .head(url)
            .timeout(std::time::Duration::from_secs(8))
            .header("apikey", self.secret.as_str())
            .bearer_auth(self.secret.as_str())
            .send()
            .await
            .map_err(|_| 503u16)?;
        match response.status().as_u16() {
            200 => Ok(true),
            404 => Ok(false),
            _ => Err(503),
        }
    }
    pub(super) async fn clean(&self, object_path: &str, maximum: usize) -> Result<Vec<u8>, u16> {
        const UNAVAILABLE: u16 = 503;
        if maximum == 0 || maximum > MAX_DOCUMENT_BYTES {
            return Err(503);
        }
        let url = self.clean_url(object_path)?;
        let credential = self.secret.as_str();
        let mut response = self
            .client
            .get(url)
            .timeout(std::time::Duration::from_secs(28))
            .header("apikey", credential)
            .bearer_auth(credential)
            .send()
            .await
            .map_err(|_| UNAVAILABLE)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(404);
        }
        if response.status() != reqwest::StatusCode::OK {
            return Err(UNAVAILABLE);
        }
        if response
            .content_length()
            .is_some_and(|length| length > maximum as u64)
        {
            return Err(409);
        }
        let mut bytes = Vec::with_capacity(maximum.min(64 * 1024));
        while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
            if bytes.len().saturating_add(chunk.len()) > maximum {
                return Err(409);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}
fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn digest_matches(bytes: &[u8], expected: &str) -> bool {
    let digest = Sha256::digest(bytes);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = [0u8; 64];
    for (index, byte) in digest.iter().enumerate() {
        encoded[index * 2] = HEX[(byte >> 4) as usize];
        encoded[index * 2 + 1] = HEX[(byte & 0x0f) as usize];
    }
    expected.eq_ignore_ascii_case(std::str::from_utf8(&encoded).unwrap_or_default())
}

use serde_json::{Value, json};
impl super::document_http::Service {
    pub(super) async fn record_download(&self, actor: &str, resource: &str) -> Result<(), ()> {
        let request = json!({"p_actor_id":actor,"p_resource_id":resource});
        self.worker
            .call(
                "record_admin_file_download",
                &serde_json::to_vec(&request).map_err(|_| ())?,
            )
            .await
            .map(|_| ())
            .map_err(|_| ())
    }

    pub(super) async fn document_input(&self, body: &Value) -> Result<Option<Value>, ()> {
        let result = self
            .worker
            .call("document_input", &serde_json::to_vec(body).map_err(|_| ())?)
            .await
            .map_err(|_| ())?;
        Ok((!result.is_null()).then_some(result))
    }

    pub(super) async fn document_download(
        &self,
        request: &Value,
        facts: &Value,
    ) -> Result<Option<Value>, ()> {
        let mut grant = json!({});
        for key in [
            "version_id",
            "sha256",
            "size_bytes",
            "object_path",
            "name",
            "mime_type",
        ] {
            if let Some(value) = facts.get(key) {
                grant[key] = value.clone();
            }
        }
        let bytes =
            serde_json::to_vec(&json!({"request":request,"facts":grant})).map_err(|_| ())?;
        match self.worker.call("document_download", &bytes).await {
            Ok(data) => Ok((!data.is_null()).then_some(data)),
            Err("42501" | "22023") => Ok(None),
            Err(_) => Err(()),
        }
    }
}
