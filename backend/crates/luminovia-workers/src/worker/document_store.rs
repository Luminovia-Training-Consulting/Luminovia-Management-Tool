use sha2::{Digest, Sha256};
use std::{
    future::Future,
    io,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use luminovia_domain::upload_policy::MAX_FILE_SIZE as MAX_DOCUMENT_BYTES;

const STREAM_HEADER_TIMEOUT: Duration = Duration::from_secs(28);
const STREAM_REQUEST_TIMEOUT: Duration = Duration::from_secs(200);
const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

type ChunkFuture = Pin<
    Box<dyn Future<Output = (reqwest::Response, reqwest::Result<Option<bytes::Bytes>>)> + Send>,
>;

enum StreamState {
    Idle(reqwest::Response),
    Reading(ChunkFuture),
    Done,
}

/// Streaming clean-object body that verifies byte bounds, exact length,
/// non-emptiness, and SHA-256 integrity incrementally without buffering the full
/// file in RAM.
pub(super) struct CleanStream {
    state: StreamState,
    pending_first: Option<bytes::Bytes>,
    maximum: usize,
    exact: bool,
    non_empty: bool,
    sent: usize,
    declared_len: Option<u64>,
    digest: Option<(Sha256, String)>,
    idle_timeout: Duration,
    timer_active: bool,
    sleep: Pin<Box<tokio::time::Sleep>>,
}

impl CleanStream {
    pub(super) fn content_length(&self) -> Option<u64> {
        self.declared_len
    }

    pub(super) fn etag(&self) -> Option<String> {
        self.digest.as_ref().map(|(_, sha)| format!("\"{sha}\""))
    }

    fn emitted_bytes(&self) -> usize {
        self.sent
            .saturating_sub(self.pending_first.as_ref().map_or(0, bytes::Bytes::len))
    }
}

impl http_body::Body for CleanStream {
    type Data = bytes::Bytes;
    type Error = io::Error;

    fn is_end_stream(&self) -> bool {
        matches!(self.state, StreamState::Done) && self.pending_first.is_none()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        let emitted = self.emitted_bytes() as u64;
        if let Some(total) = self.declared_len {
            http_body::SizeHint::with_exact(total.saturating_sub(emitted))
        } else {
            let mut hint = http_body::SizeHint::new();
            hint.set_upper((self.maximum as u64).saturating_sub(emitted));
            hint
        }
    }

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        loop {
            if let Some(first) = this.pending_first.take() {
                return Poll::Ready(Some(Ok(http_body::Frame::data(first))));
            }
            match std::mem::replace(&mut this.state, StreamState::Done) {
                StreamState::Done => return Poll::Ready(None),
                StreamState::Idle(mut response) => {
                    if !this.timer_active {
                        this.sleep
                            .as_mut()
                            .reset(tokio::time::Instant::now() + this.idle_timeout);
                        this.timer_active = true;
                    }
                    let fut = Box::pin(async move {
                        let result = response.chunk().await;
                        (response, result)
                    });
                    this.state = StreamState::Reading(fut);
                }
                StreamState::Reading(mut fut) => match fut.as_mut().poll(cx) {
                    Poll::Pending => {
                        if this.sleep.as_mut().poll(cx).is_ready() {
                            return Poll::Ready(Some(Err(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "download stream timed out",
                            ))));
                        }
                        this.state = StreamState::Reading(fut);
                        return Poll::Pending;
                    }
                    Poll::Ready((response, Err(_))) => {
                        drop(response);
                        return Poll::Ready(Some(Err(io::Error::new(
                            io::ErrorKind::BrokenPipe,
                            "download stream failed",
                        ))));
                    }
                    Poll::Ready((response, Ok(Some(chunk)))) => {
                        if chunk.is_empty() {
                            // Empty frames must not reset the idle deadline.
                            this.state = StreamState::Idle(response);
                            continue;
                        }
                        if chunk.len() > this.maximum.saturating_sub(this.sent) {
                            drop(response);
                            return Poll::Ready(Some(Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "download exceeded byte limit",
                            ))));
                        }
                        if let Some((hasher, _)) = &mut this.digest {
                            hasher.update(&chunk);
                        }
                        this.sent += chunk.len();
                        this.timer_active = false;
                        this.state = StreamState::Idle(response);
                        return Poll::Ready(Some(Ok(http_body::Frame::data(chunk))));
                    }
                    Poll::Ready((response, Ok(None))) => {
                        drop(response);
                        if this.non_empty && this.sent == 0 {
                            return Poll::Ready(Some(Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "download was empty",
                            ))));
                        }
                        if this.exact && this.sent != this.maximum {
                            return Poll::Ready(Some(Err(io::Error::new(
                                io::ErrorKind::UnexpectedEof,
                                "download truncated",
                            ))));
                        }
                        if let Some((hasher, expected)) = this.digest.take()
                            && !matches_hash(&hasher.finalize(), &expected)
                        {
                            return Poll::Ready(Some(Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "download integrity mismatch",
                            ))));
                        }
                        return Poll::Ready(None);
                    }
                },
            }
        }
    }
}

pub(super) enum CleanError {
    Storage(u16),
    Integrity,
}

impl CleanError {
    pub(super) fn status(self) -> u16 {
        match self {
            Self::Storage(code) => code,
            Self::Integrity => 409,
        }
    }
}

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
        self.checked_clean(
            object_path,
            exact_size.unwrap_or(MAX_DOCUMENT_BYTES),
            exact_size.is_some(),
            Some(expected_sha256),
        )
        .await
        .map_err(|_| ())
    }

    pub(super) async fn open_clean_stream(
        &self,
        path: &str,
        maximum: usize,
        exact: bool,
        non_empty: bool,
        expected: Option<&str>,
    ) -> Result<CleanStream, CleanError> {
        if expected.is_some_and(|sha| !valid_digest(sha)) {
            return Err(CleanError::Integrity);
        }
        if !(1..=MAX_DOCUMENT_BYTES).contains(&maximum) {
            return Err(CleanError::Storage(503));
        }
        let url = self
            .object_url("portal-clean", path, false)
            .map_err(CleanError::Storage)?;
        let credential = self.secret.as_str();
        let mut response = tokio::time::timeout(
            STREAM_HEADER_TIMEOUT,
            self.client
                .get(url)
                .timeout(STREAM_REQUEST_TIMEOUT)
                .header("apikey", credential)
                .bearer_auth(credential)
                .send(),
        )
        .await
        .map_err(|_| CleanError::Storage(503))?
        .map_err(|_| CleanError::Storage(503))?;
        match response.status().as_u16() {
            200 => (),
            404 => return Err(CleanError::Storage(404)),
            400 => {
                super::upload_store::missing(response)
                    .await
                    .map_err(CleanError::Storage)?;
                return Err(CleanError::Storage(404));
            }
            _ => return Err(CleanError::Storage(503)),
        }
        if let Some(len) = response.content_length() {
            if len > maximum as u64 {
                return Err(CleanError::Storage(409));
            }
            if exact && len != maximum as u64 {
                return Err(CleanError::Integrity);
            }
            if non_empty && len == 0 {
                return Err(CleanError::Integrity);
            }
        }
        let declared_len = if exact {
            Some(maximum as u64)
        } else {
            response.content_length()
        };
        let mut digest = expected.map(|sha| (Sha256::new(), sha.to_ascii_lowercase()));
        let mut pending_first = None;
        let mut sent = 0usize;
        if non_empty {
            let first = tokio::time::timeout(STREAM_HEADER_TIMEOUT, async {
                loop {
                    match response.chunk().await {
                        Ok(Some(chunk)) if chunk.is_empty() => continue,
                        Ok(Some(chunk)) => return Ok(chunk),
                        Ok(None) => return Err(CleanError::Integrity),
                        Err(_) => return Err(CleanError::Storage(503)),
                    }
                }
            })
            .await
            .map_err(|_| CleanError::Storage(503))??;
            if first.len() > maximum {
                return Err(CleanError::Storage(409));
            }
            if let Some((hasher, _)) = &mut digest {
                hasher.update(&first);
            }
            sent = first.len();
            pending_first = Some(first);
        }
        Ok(CleanStream {
            state: StreamState::Idle(response),
            pending_first,
            maximum,
            exact,
            non_empty,
            sent,
            declared_len,
            digest,
            idle_timeout: STREAM_IDLE_TIMEOUT,
            timer_active: false,
            sleep: Box::pin(tokio::time::sleep(STREAM_IDLE_TIMEOUT)),
        })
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
            400 | 404 => super::upload_store::missing(response).await.map(|_| false),
            _ => Err(503),
        }
    }
    pub(super) async fn clean(&self, path: &str, maximum: usize) -> Result<Vec<u8>, u16> {
        self.checked_clean(path, maximum, false, None)
            .await
            .map_err(CleanError::status)
    }

    // Keep the response private until the bounded stream ends and both
    // declared length and digest have been checked. Some historic records
    // provide only a size cap, or have no stored checksum.
    pub(super) async fn checked_clean(
        &self,
        path: &str,
        maximum: usize,
        exact: bool,
        expected: Option<&str>,
    ) -> Result<Vec<u8>, CleanError> {
        if expected.is_some_and(|sha| !valid_digest(sha)) {
            return Err(CleanError::Integrity);
        }
        let mut digest = expected.map(|sha| (Sha256::new(), sha));
        let mut bytes = Vec::with_capacity(maximum.min(64 * 1024));
        let size = self
            .stream_object(ObjectRead::Download, path, maximum, |chunk| {
                if let Some((hasher, _)) = &mut digest {
                    hasher.update(chunk);
                }
                bytes.extend_from_slice(chunk);
            })
            .await
            .map_err(CleanError::Storage)?
            .ok_or(CleanError::Storage(404))?;
        if (exact && size != maximum)
            || digest.is_some_and(|(hasher, sha)| !matches_hash(&hasher.finalize(), sha))
        {
            return Err(CleanError::Integrity);
        }
        Ok(bytes)
    }

    pub(super) async fn quarantine_matches(
        &self,
        path: &str,
        size: usize,
        expected: &str,
    ) -> Result<bool, u16> {
        self.object_matches(ObjectRead::Quarantine, path, size, expected)
            .await
    }

    // A retry only needs proof of identical contents. Never allocate a
    // second file-sized buffer or trust an unverified 404 as permission to write.
    pub(super) async fn clean_matches(
        &self,
        path: &str,
        size: usize,
        expected: &str,
    ) -> Result<bool, u16> {
        self.object_matches(ObjectRead::VerifyExisting, path, size, expected)
            .await
    }

    async fn object_matches(
        &self,
        mode: ObjectRead,
        path: &str,
        size: usize,
        expected: &str,
    ) -> Result<bool, u16> {
        if !valid_digest(expected) {
            return Err(409);
        }
        let mut digest = Sha256::new();
        let Some(actual) = self
            .stream_object(mode, path, size, |chunk| digest.update(chunk))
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
        receive: impl FnMut(&[u8]),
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
        let response = self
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
            400 if matches!(mode, ObjectRead::Download) => {
                super::upload_store::missing(response).await?;
                return Err(404);
            }
            400 | 404 => return super::upload_store::missing(response).await.map(|_| None),
            _ => return Err(503),
        }
        super::response::consume(response, maximum, receive)
            .await
            .map(Some)
            .map_err(|e| e.status(409))
    }
}
fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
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
            .file_command("record_admin_file_download", &request)
            .await
            .map(|_| ())
            .map_err(|_| ())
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
        match self.worker.download_plan(request, &grant).await {
            Ok(data) => Ok((!data.is_null()).then_some(data)),
            Err("42501" | "22023") => Ok(None),
            Err(_) => Err(()),
        }
    }
}
