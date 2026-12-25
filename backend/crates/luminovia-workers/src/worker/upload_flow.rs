//! A single immutable version is reserved in the caller's security context.
//! Only the version re-read from quarantine may be promoted.
use super::{
    document_http::Service,
    upload_lease::ScanStep,
    upload_status::{current, terminal},
    uuid,
};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use hyper::body::Incoming;
use luminovia_db::invoice_repository::file_worker;
use luminovia_domain::{
    upload_lease::{UploadLeaseDependencies, UploadLeaseError, UploadWrites, with_upload_lease},
    upload_policy::validate_file,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::Instant,
};

type Failure = (u16, &'static str);
const FAILED: Failure = (503, "upload_failed");
const BAD: Failure = (400, "invalid_request");
const CONFLICT: Failure = (409, "idempotency_conflict");
const DENIED: Failure = (403, "access_denied");
const DELETION: Failure = (503, "deletion_unavailable");

const CLAMAV_FAILURE_THRESHOLD: u32 = 3;
const CLAMAV_COOLDOWN_MS: u64 = 30_000;

static CLAMAV_BREAKER: ClamAvBreaker = ClamAvBreaker::new();
static CLAMAV_EPOCH: OnceLock<Instant> = OnceLock::new();

fn monotonic_ms() -> u64 {
    let elapsed = CLAMAV_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis()
        .min((u64::MAX - 1) as u128) as u64;
    elapsed + 1
}

struct ClamAvBreaker {
    consecutive_failures: AtomicU32,
    open_until_ms: AtomicU64,
    probe_in_flight: AtomicBool,
}

impl ClamAvBreaker {
    const fn new() -> Self {
        Self {
            consecutive_failures: AtomicU32::new(0),
            open_until_ms: AtomicU64::new(0),
            probe_in_flight: AtomicBool::new(false),
        }
    }

    fn try_acquire(&self, now_ms: u64) -> Result<ProbeGuard<'_>, ()> {
        let open_until = self.open_until_ms.load(Ordering::Acquire);
        if open_until == 0 {
            return Ok(ProbeGuard {
                breaker: self,
                is_probe: false,
                disarmed: false,
            });
        }
        if now_ms < open_until {
            return Err(());
        }
        if self
            .probe_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Ok(ProbeGuard {
                breaker: self,
                is_probe: true,
                disarmed: false,
            })
        } else {
            Err(())
        }
    }
}

struct ProbeGuard<'a> {
    breaker: &'a ClamAvBreaker,
    is_probe: bool,
    disarmed: bool,
}

impl ProbeGuard<'_> {
    fn record_success(mut self) {
        self.disarmed = true;
        self.breaker
            .consecutive_failures
            .store(0, Ordering::Release);
        self.breaker.open_until_ms.store(0, Ordering::Release);
        if self.is_probe {
            self.breaker.probe_in_flight.store(false, Ordering::Release);
        }
    }

    fn record_failure(mut self, now_ms: u64) {
        self.disarmed = true;
        if self.is_probe {
            self.breaker
                .open_until_ms
                .store(now_ms.saturating_add(CLAMAV_COOLDOWN_MS), Ordering::Release);
            self.breaker.probe_in_flight.store(false, Ordering::Release);
            return;
        }
        let failures = self
            .breaker
            .consecutive_failures
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                Some(current.saturating_add(1))
            })
            .map_or(CLAMAV_FAILURE_THRESHOLD, |prev| prev.saturating_add(1));
        if failures >= CLAMAV_FAILURE_THRESHOLD {
            self.breaker
                .open_until_ms
                .store(now_ms.saturating_add(CLAMAV_COOLDOWN_MS), Ordering::Release);
        }
    }
}

impl Drop for ProbeGuard<'_> {
    fn drop(&mut self) {
        if !self.disarmed && self.is_probe {
            self.breaker.probe_in_flight.store(false, Ordering::Release);
        }
    }
}

async fn scan_with_breaker(bytes: &[u8]) -> Result<(bool, String), ()> {
    let guard = CLAMAV_BREAKER.try_acquire(monotonic_ms())?;
    let result = super::upload_scan::scan(bytes).await;
    match &result {
        Ok(_) => guard.record_success(),
        Err(()) => guard.record_failure(monotonic_ms()),
    }
    result
}

fn should_cleanup_clean(
    uploaded_clean: bool,
    record_status: u16,
    state_check: Option<Result<bool, u16>>,
) -> bool {
    if !uploaded_clean {
        return false;
    }
    if record_status != 503 {
        return true;
    }
    matches!(state_check, Some(Ok(false)) | Some(Err(409 | 422)))
}
struct LeaseError(Failure);
impl UploadLeaseError for LeaseError {
    fn deletion_unavailable() -> Self {
        Self(DELETION)
    }
}

struct Version<'a> {
    service: &'a Service,
    token: &'a str,
    plan: &'a Value,
    reservation: &'a Value,
    doc: &'a str,
    version: &'a str,
    path: &'a str,
    digest: &'a str,
    mime: &'a str,
}
impl UploadLeaseDependencies for Version<'_> {
    type Lease = String;
    type Error = LeaseError;
    async fn begin(&self) -> Result<String, LeaseError> {
        if let Some(scan) = self.plan["scan"].as_str() {
            self.service
                .protected_scan(
                    scan,
                    self.doc,
                    self.version,
                    ScanStep {
                        action: "begin",
                        lease_id: None,
                        sha256: Some(self.digest),
                        scanner_version: None,
                    },
                )
                .await
                .map_err(LeaseError)
        } else {
            self.service
                .deletion_upload_begin(self.doc, self.version)
                .await
                .map_err(LeaseError)
        }
    }
    async fn end(&self, lease: String) -> Result<(), LeaseError> {
        if let Some(scan) = self.plan["scan"].as_str() {
            self.service
                .protected_scan(
                    scan,
                    self.doc,
                    self.version,
                    ScanStep {
                        action: "end",
                        lease_id: Some(&lease),
                        sha256: None,
                        scanner_version: None,
                    },
                )
                .await
                .map(|_| ())
                .map_err(LeaseError)
        } else {
            self.service
                .deletion_upload_end(&lease)
                .await
                .map_err(LeaseError)
        }
    }
}

pub(super) async fn handle(
    service: &Service,
    token: &str,
    query: &str,
    content_type: &str,
    body: Incoming,
) -> Response {
    let mut document = None;
    match process(service, token, query, content_type, body, &mut document).await {
        Ok(doc) => Json(json!({"document":doc})).into_response(),
        Err((status, reason)) => {
            let doc_id = if matches!(reason, "scan_rejected" | "scanner_unavailable") {
                document.as_deref()
            } else {
                None
            };
            luminovia_domain::problem::ApiError::from_slug(
                StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                reason,
            )
            .with_document_id(doc_id)
            .into_response()
        }
    }
}
async fn process(
    service: &Service,
    token: &str,
    query: &str,
    content_type: &str,
    body: Incoming,
    document: &mut Option<String>,
) -> Result<Value, Failure> {
    let actor = service
        .authenticate(token)
        .await
        .map_err(|_| FAILED)?
        .ok_or((401, "authentication_required"))?;
    // Acquire active upload capacity only after authentication succeeds so
    // unauthenticated requests cannot saturate upload slots.
    static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let _permit = tokio::time::timeout(std::time::Duration::from_secs(10), SLOT.acquire())
        .await
        .map_err(|_| (429, "upload_busy"))?
        .map_err(|_| FAILED)?;
    let (limit, archive) = file_worker::multipart_limits(query).ok_or(BAD)?;
    let form = super::upload_form::parse(axum::body::Body::new(body), content_type, limit).await?;
    let size = form.bytes.len();
    let plan =
        file_worker::upload_input_parts(query, &form.name, &form.mime, &form.fields).ok_or(BAD)?;
    let avatar = plan["kind"] == "avatar";
    if size == 0 || size > limit || (avatar && size >= 1_000_000) {
        return Err((413, "file_size"));
    }
    let invalid = (415, "unsupported_type");
    let expected = plan["expectedMime"].as_str().ok_or(invalid)?;
    if plan["pdf"] == true && expected != "application/pdf" {
        return Err(invalid);
    }
    let name = form.name;
    let declared = form.mime;
    let (bytes, name, digest, mime) = tokio::task::spawn_blocking(move || {
        let bytes = form.bytes;
        let detection = if archive.is_none() {
            super::upload_format::detection(&bytes)
        } else {
            luminovia_domain::upload_policy::Detection::NoMatch
        };
        let mime =
            validate_file(&bytes, &name, &declared, detection, archive).map_err(|_| invalid)?;
        if avatar
            && (mime != "image/png"
                || file_worker::validate_avatar_bytes(&bytes, 1_000_000).is_none())
        {
            return Err((400, "avatar_image_invalid"));
        }
        let digest = luminovia_domain::hex::encode_lower(&Sha256::digest(&bytes));
        Ok((bytes, name, digest, mime))
    })
    .await
    .map_err(|_| FAILED)??;
    if mime != expected {
        return Err(invalid);
    }
    let reserve = &plan["reservation"];
    let mut args = reserve["args"].clone();
    args["p_name"] = json!(name);
    args["p_size"] = json!(size);
    args["p_client_id"] = plan["clientId"].clone();
    if reserve["mime"] == true {
        args["p_mime"] = json!(mime);
    }
    if reserve["digest"] == true {
        args["p_sha256"] = json!(digest);
    }
    let reservation = service
        .rpc(token, reserve["operation"].as_str().ok_or(BAD)?, &args)
        .await
        .map_err(|e| match e {
            408 => (408, "reservation_timeout"),
            409 => CONFLICT,
            400 | 401 | 403 => (403, "upload_not_allowed"),
            _ => FAILED,
        })?;
    let doc = reservation["document_id"]
        .as_str()
        .filter(|s| uuid(s))
        .ok_or(FAILED)?;
    let version = reservation["version_id"]
        .as_str()
        .filter(|s| uuid(s))
        .ok_or(FAILED)?;
    let path = reservation["object_path"].as_str().ok_or(FAILED)?;
    if reserve["digest"] == true && path != format!("{actor}/{doc}/{version}") {
        return Err(FAILED);
    }
    *document = Some(doc.to_owned());
    let item = Version {
        service,
        token,
        plan: &plan,
        reservation: &reservation,
        doc,
        version,
        path,
        digest: &digest,
        mime,
    };
    let (visible, settled) = item.state().await?;
    if settled {
        return item.finish().await;
    }
    let source = &item;
    with_upload_lease(source, |lease, writes| async move {
        source
            .write(&lease, writes, bytes, visible["kind"] == "invoice")
            .await
            .map_err(LeaseError)
    })
    .await
    .map_err(|e| e.0)
}
impl Version<'_> {
    async fn state(&self) -> Result<(Value, bool), Failure> {
        let (doc, observed) =
            current(self.service, self.token, self.plan, self.reservation).await?;
        if doc["id"] != self.doc {
            return Err(DENIED);
        }
        let settled = terminal(&doc, &observed, self.reservation, self.digest)?;
        Ok((doc, settled))
    }

    async fn finish(&self) -> Result<Value, Failure> {
        if self.service.remove_upload(false, self.path).await.is_err() {
            eprintln!("quarantine_cleanup_pending");
        }
        match self.state().await? {
            (doc, true) => Ok(doc),
            _ => Err(FAILED),
        }
    }

    async fn record(
        &self,
        lease: &str,
        action: &str,
        scanner: Option<&str>,
        invoice: bool,
    ) -> Result<(), Failure> {
        let hash = matches!(action, "clean" | "rejected").then_some(self.digest);
        if let Some(scan) = self.plan["scan"].as_str() {
            if action == "start" {
                return Ok(());
            }
            self.service
                .protected_scan(
                    scan,
                    self.doc,
                    self.version,
                    ScanStep {
                        action,
                        lease_id: Some(lease),
                        sha256: hash,
                        scanner_version: scanner,
                    },
                )
                .await?;
        } else {
            let mut args =
                json!({"p_document_id":self.doc,"p_version_id":self.version,"p_lease_id":lease});
            if action != "start" {
                args["p_sha256"] = json!(hash);
                args["p_scanner_version"] = json!(scanner);
            }
            let operation = match action {
                "start" => "start_document_upload_scan",
                "clean" if invoice => "complete_invoice_upload",
                "clean" => "complete_document_upload",
                "scan_error" | "rejected" => {
                    args["p_outcome"] = json!(action);
                    "record_document_upload_scan_failure"
                }
                _ => return Err(FAILED),
            };
            self.service.upload_scan_receipt(operation, &args).await?;
        }
        Ok(())
    }

    async fn write(
        &self,
        lease: &str,
        writes: UploadWrites,
        bytes: Vec<u8>,
        invoice: bool,
    ) -> Result<Value, Failure> {
        if self.plan["scan"].is_null() && self.state().await?.1 {
            return self.finish().await;
        }
        let size = bytes.len();
        // The validated upload and its SHA-256 originate in the same
        // blocking task. Reuse those immutable bytes only after proving
        // the quarantine object has exactly that size and digest.
        let stored = bytes::Bytes::from(bytes);
        let read = || {
            self.service
                .quarantine_matches(self.path, size, self.digest)
        };
        let map = |e| if e == 409 { CONFLICT } else { FAILED };
        if !read().await.map_err(map)? {
            let ack = writes.begin().map_err(|_| DELETION)?;
            self.service
                .upload(false, self.path, self.mime, stored.clone())
                .await
                .map_err(|_| FAILED)?;
            ack.acknowledge();
            if !read().await.map_err(map)? {
                return Err(FAILED);
            }
        }
        self.record(lease, "start", None, invoice).await?;
        let verdict = scan_with_breaker(&stored).await;
        let (latest, settled) = self.state().await?;
        if settled {
            return self.finish().await;
        }
        if (latest["kind"] == "invoice") != invoice {
            return Err(DENIED);
        }
        let version = match verdict {
            Err(()) => {
                self.record(lease, "scan_error", None, invoice).await?;
                return Err((503, "scanner_unavailable"));
            }
            Ok((false, v)) => {
                self.record(lease, "rejected", Some(&v), invoice).await?;
                self.cleanup_object(false, &writes, "quarantine_cleanup_pending")
                    .await;
                return Err((422, "scan_rejected"));
            }
            Ok((true, v)) => v,
        };
        if invoice
            && self
                .service
                .rpc(
                    self.token,
                    "can_finalize_invoice_upload",
                    &json!({"p_document_id":self.doc,"p_version_id":self.version}),
                )
                .await
                .map_err(|_| DENIED)?
                != true
        {
            return Err(DENIED);
        }
        let uploaded_clean = if self
            .service
            .clean_matches(self.path, size, self.digest)
            .await
            .map_err(map)?
        {
            drop(stored);
            false
        } else {
            let ack = writes.begin().map_err(|_| DELETION)?;
            self.service
                .upload(true, self.path, self.mime, stored)
                .await
                .map_err(|_| FAILED)?;
            ack.acknowledge();
            true
        };
        if let Err(failure) = self.record(lease, "clean", Some(&version), invoice).await {
            if self.plan["submissionRun"].is_string() && failure.0 == 403 {
                let ack = writes.begin().map_err(|_| DELETION)?;
                self.service
                    .remove_upload(true, self.path)
                    .await
                    .map_err(|_| DELETION)?;
                ack.acknowledge();
            } else {
                let state_check = if uploaded_clean && failure.0 == 503 {
                    Some(
                        self.state()
                            .await
                            .map(|(_, settled)| settled)
                            .map_err(|(status, _)| status),
                    )
                } else {
                    None
                };
                if should_cleanup_clean(uploaded_clean, failure.0, state_check) {
                    self.cleanup_object(true, &writes, "clean_cleanup_pending")
                        .await;
                } else if uploaded_clean {
                    eprintln!("clean_cleanup_skipped");
                }
            }
            return Err(failure);
        }
        self.finish().await
    }

    async fn cleanup_object(
        &self,
        clean: bool,
        writes: &UploadWrites,
        pending_label: &'static str,
    ) {
        let Ok(ack) = writes.begin() else {
            eprintln!("{pending_label}");
            return;
        };
        if self.service.remove_upload(clean, self.path).await.is_ok() {
            ack.acknowledge();
        } else {
            eprintln!("{pending_label}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_cleanup_preserves_preexisting_and_uncertain_commits() {
        assert!(!should_cleanup_clean(false, 403, None));
        assert!(!should_cleanup_clean(false, 409, None));
        assert!(!should_cleanup_clean(false, 503, Some(Ok(false))));
        assert!(should_cleanup_clean(true, 400, None));
        assert!(should_cleanup_clean(true, 403, None));
        assert!(should_cleanup_clean(true, 409, None));
        assert!(should_cleanup_clean(true, 422, None));
        assert!(should_cleanup_clean(true, 503, Some(Ok(false))));
        assert!(should_cleanup_clean(true, 503, Some(Err(409))));
        assert!(should_cleanup_clean(true, 503, Some(Err(422))));
        assert!(!should_cleanup_clean(true, 503, Some(Ok(true))));
        assert!(!should_cleanup_clean(true, 503, Some(Err(503))));
        assert!(!should_cleanup_clean(true, 503, Some(Err(403))));
    }

    #[test]
    fn clamav_breaker_opens_after_threshold_and_allows_single_probe() {
        let breaker = ClamAvBreaker::new();

        // Two failures keep the circuit closed; a success resets the streak.
        breaker.try_acquire(1).unwrap().record_failure(1);
        breaker.try_acquire(2).unwrap().record_failure(2);
        assert!(breaker.try_acquire(3).is_ok());
        breaker.try_acquire(3).unwrap().record_success();

        breaker.try_acquire(10).unwrap().record_failure(10);
        breaker.try_acquire(11).unwrap().record_failure(11);
        assert!(breaker.try_acquire(12).is_ok());
        breaker.try_acquire(12).unwrap().record_failure(12);

        // Breaker is open until cooldown elapses.
        assert!(breaker.try_acquire(13).is_err());
        assert!(breaker.try_acquire(12 + CLAMAV_COOLDOWN_MS - 1).is_err());

        // Exactly one half-open probe is permitted; dropping it releases the slot.
        let probe_at = 12 + CLAMAV_COOLDOWN_MS;
        let dropped_probe = breaker.try_acquire(probe_at).unwrap();
        assert!(breaker.try_acquire(probe_at + 1).is_err());
        drop(dropped_probe);

        // A failing probe re-opens the circuit for another full cooldown.
        let retry_probe = breaker.try_acquire(probe_at + 2).unwrap();
        retry_probe.record_failure(probe_at + 2);
        assert!(breaker.try_acquire(probe_at + 3).is_err());

        // A succeeding probe closes the circuit and resets failures.
        let recovery_at = probe_at + 2 + CLAMAV_COOLDOWN_MS;
        breaker.try_acquire(recovery_at).unwrap().record_success();
        assert!(breaker.try_acquire(recovery_at + 1).is_ok());
        assert_eq!(breaker.consecutive_failures.load(Ordering::Acquire), 0);
        assert_eq!(breaker.open_until_ms.load(Ordering::Acquire), 0);
    }
}
