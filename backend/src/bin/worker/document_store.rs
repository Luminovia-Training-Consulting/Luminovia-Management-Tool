use sha2::{Digest, Sha256};

const MAX_DOCUMENT_BYTES: usize = 100 * 1024 * 1024;

enum ObjectRead {
    Download,
    VerifyExisting,
    Quarantine,
}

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

    pub(super) async fn exists(&self, path: &str) -> Result<bool, u16> {
        let url = self.object_url("portal-clean", path, true)?;
        let response = self
            .client
            .get(url)
            .timeout(std::time::Duration::from_secs(8))
            .header("apikey", self.secret.as_str())
            .bearer_auth(self.secret.as_str())
            .send()
            .await
            .map_err(|_| 503u16)?;
        match response.status().as_u16() {
            200 => Ok(true),
            404 => super::upload_store::missing(response).await.map(|_| false),
            _ => Err(503),
        }
    }
    pub(super) async fn clean(&self, path: &str, maximum: usize) -> Result<Vec<u8>, u16> {
        let mut bytes = Vec::with_capacity(maximum.min(64 * 1024));
        self.stream_object(ObjectRead::Download, path, maximum, |chunk| {
            bytes.extend_from_slice(chunk)
        })
        .await?
        .ok_or(404u16)?;
        Ok(bytes)
    }

    pub(super) async fn quarantine(
        &self,
        path: &str,
        maximum: usize,
    ) -> Result<Option<Vec<u8>>, u16> {
        let mut bytes = Vec::with_capacity(maximum.min(64 * 1024));
        let size = self
            .stream_object(ObjectRead::Quarantine, path, maximum, |chunk| {
                bytes.extend_from_slice(chunk)
            })
            .await?;
        Ok(size.map(|_| bytes))
    }

    // A retry only needs proof of identical contents. Never allocate a
    // second file-sized buffer or trust an unverified 404 as permission to write.
    pub(super) async fn clean_matches(
        &self,
        path: &str,
        size: usize,
        expected: &str,
    ) -> Result<bool, u16> {
        if !valid_digest(expected) {
            return Err(409);
        }
        let mut digest = Sha256::new();
        let Some(actual) = self
            .stream_object(ObjectRead::VerifyExisting, path, size, |chunk| {
                digest.update(chunk)
            })
            .await?
        else {
            return Ok(false);
        };
        if actual != size || !matches_hash(&digest.finalize(), expected) {
            return Err(409);
        }
        Ok(true)
    }

    async fn stream_object(
        &self,
        mode: ObjectRead,
        path: &str,
        maximum: usize,
        mut receive: impl FnMut(&[u8]),
    ) -> Result<Option<usize>, u16> {
        if !(1..=MAX_DOCUMENT_BYTES).contains(&maximum) {
            return Err(503);
        }
        let bucket = match mode {
            ObjectRead::Download | ObjectRead::VerifyExisting => "portal-clean",
            ObjectRead::Quarantine => "portal-quarantine",
        };
        let url = self.object_url(bucket, path, false)?;
        let credential = self.secret.as_str();
        let mut response = self
            .client
            .get(url)
            .timeout(std::time::Duration::from_secs(28))
            .header("apikey", credential)
            .bearer_auth(credential)
            .send()
            .await
            .map_err(|_| 503u16)?;
        match response.status().as_u16() {
            200 => (),
            404 if matches!(mode, ObjectRead::Download) => return Err(404),
            404 => return super::upload_store::missing(response).await.map(|_| None),
            _ => return Err(503),
        }
        if response
            .content_length()
            .is_some_and(|len| len > maximum as u64)
        {
            return Err(409);
        }
        let mut size = 0usize;
        while let Some(chunk) = response.chunk().await.map_err(|_| 503u16)? {
            if chunk.len() > maximum - size {
                return Err(409);
            }
            size += chunk.len();
            receive(&chunk);
        }
        Ok(Some(size))
    }
}
fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn digest_matches(bytes: &[u8], expected: &str) -> bool {
    matches_hash(&Sha256::digest(bytes), expected)
}

fn matches_hash(digest: &sha2::digest::Output<Sha256>, expected: &str) -> bool {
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
