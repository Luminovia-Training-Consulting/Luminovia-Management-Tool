//! Caller-bound orchestration for authorized job-source downloads.
//!
//! This module deliberately owns no storage client, identity, hashing implementation,
//! or global state. The caller supplies an adapter bound to the current request.

use std::future::Future;

pub const MAX_SOURCE_BYTES: usize = 10 * 1024 * 1024;
pub const SOURCE_PREFIX: &str = "course-sources/";
pub const SOURCE_SUFFIX: &str = ".pdf";

#[derive(Clone, PartialEq, Eq)]
pub struct AuthorizedSource {
    pub sha256: String,
    pub file_name: String,
}

impl std::fmt::Debug for AuthorizedSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthorizedSource")
            .field("sha256", &"[REDACTED]")
            .field("file_name", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DownloadedSource {
    bytes: Vec<u8>,
}

impl DownloadedSource {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }
}

impl std::fmt::Debug for DownloadedSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DownloadedSource")
            .field("bytes", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeliveredSource {
    pub bytes: Vec<u8>,
    pub name: String,
}

impl std::fmt::Debug for DeliveredSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeliveredSource")
            .field("bytes", &"[REDACTED]")
            .field("name", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobSourceResult {
    Forbidden,
    Available,
    NotFound,
    Conflict,
    Unavailable,
    Delivered(DeliveredSource),
}

/// Methods must be bound to the current caller's authorization context. Storage
/// methods receive only the path derived here from an authorized SHA-256 digest.
pub trait JobSourceAdapter: Send + Sync {
    type Error;

    fn select_authorized_source(
        &self,
    ) -> impl Future<Output = Result<Option<AuthorizedSource>, Self::Error>> + Send;
    fn exists<'a>(
        &'a self,
        path: &'a str,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send + 'a;
    fn download<'a>(
        &'a self,
        path: &'a str,
    ) -> impl Future<Output = Result<Option<DownloadedSource>, Self::Error>> + Send + 'a;
    fn record_download(&self) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

pub trait AuditedDownloadAdapter: Send + Sync {
    type Error;

    fn still_authorized(&self) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    fn record_download(&self) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

fn same_source(current: Option<AuthorizedSource>, expected: &AuthorizedSource) -> bool {
    current.is_some_and(|source| {
        source.sha256 == expected.sha256 && source.file_name == expected.file_name
    })
}

fn source_path(source: &AuthorizedSource) -> String {
    format!("{SOURCE_PREFIX}{}{SOURCE_SUFFIX}", source.sha256)
}

/// Adapter failures are kept separate from explicit status outcomes.
#[derive(Clone, PartialEq, Eq)]
pub enum JobSourceError<E> {
    Adapter(E),
}

impl<E> std::fmt::Debug for JobSourceError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JobSourceError::Adapter([REDACTED])")
    }
}

/// Reads a job source while preserving the legacy authorization, storage and
/// audit ordering. `sha256_hex` must be a trusted SHA-256 implementation.
pub async fn read_job_source<A, H>(
    availability_only: bool,
    adapter: &A,
    sha256_hex: H,
) -> Result<JobSourceResult, JobSourceError<A::Error>>
where
    A: JobSourceAdapter,
    H: Fn(&[u8]) -> String + Send,
{
    let Some(source) = adapter
        .select_authorized_source()
        .await
        .map_err(JobSourceError::Adapter)?
    else {
        return Ok(JobSourceResult::Forbidden);
    };
    if !crate::hex::is_lower_hex(&source.sha256, 64) {
        return Ok(JobSourceResult::Forbidden);
    }
    let path = source_path(&source);

    if availability_only {
        let available = adapter
            .exists(&path)
            .await
            .map_err(JobSourceError::Adapter)?;
        if !same_source(
            adapter
                .select_authorized_source()
                .await
                .map_err(JobSourceError::Adapter)?,
            &source,
        ) {
            return Ok(JobSourceResult::Forbidden);
        }
        return if available {
            Ok(JobSourceResult::Available)
        } else {
            Ok(JobSourceResult::NotFound)
        };
    }

    let Some(file) = adapter
        .download(&path)
        .await
        .map_err(JobSourceError::Adapter)?
    else {
        return Ok(JobSourceResult::NotFound);
    };
    if file.bytes.is_empty() || file.bytes.len() > MAX_SOURCE_BYTES {
        return Ok(JobSourceResult::Conflict);
    }
    if sha256_hex(&file.bytes) != source.sha256 {
        return Ok(JobSourceResult::Conflict);
    }
    if !same_source(
        adapter
            .select_authorized_source()
            .await
            .map_err(JobSourceError::Adapter)?,
        &source,
    ) {
        return Ok(JobSourceResult::Forbidden);
    }
    if !adapter
        .record_download()
        .await
        .map_err(JobSourceError::Adapter)?
    {
        return Ok(JobSourceResult::Unavailable);
    }
    if !same_source(
        adapter
            .select_authorized_source()
            .await
            .map_err(JobSourceError::Adapter)?,
        &source,
    ) {
        return Ok(JobSourceResult::Forbidden);
    }
    Ok(JobSourceResult::Delivered(DeliveredSource {
        bytes: file.bytes,
        name: source.file_name,
    }))
}

/// Reauthorization and audit sequence used by prepared private downloads.
/// Error strings intentionally match the TypeScript caller contract.
#[derive(Clone, PartialEq, Eq)]
pub enum AuditedDownloadError<E> {
    AccessDenied,
    DownloadUnavailable,
    Adapter(E),
}

impl<E> std::fmt::Debug for AuditedDownloadError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AccessDenied => f.write_str("AccessDenied"),
            Self::DownloadUnavailable => f.write_str("DownloadUnavailable"),
            Self::Adapter(_) => f.write_str("Adapter([REDACTED])"),
        }
    }
}

impl<E> AuditedDownloadError<E> {
    pub fn legacy_code(&self) -> Option<&'static str> {
        match self {
            Self::AccessDenied => Some("access_denied"),
            Self::DownloadUnavailable => Some("download_unavailable"),
            Self::Adapter(_) => None,
        }
    }
}

pub async fn finish_audited_download<A>(adapter: &A) -> Result<(), AuditedDownloadError<A::Error>>
where
    A: AuditedDownloadAdapter,
{
    if !adapter
        .still_authorized()
        .await
        .map_err(AuditedDownloadError::Adapter)?
    {
        return Err(AuditedDownloadError::AccessDenied);
    }
    if !adapter
        .record_download()
        .await
        .map_err(AuditedDownloadError::Adapter)?
    {
        return Err(AuditedDownloadError::DownloadUnavailable);
    }
    if !adapter
        .still_authorized()
        .await
        .map_err(AuditedDownloadError::Adapter)?
    {
        return Err(AuditedDownloadError::AccessDenied);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const DIGEST: &str = "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb";

    fn source() -> AuthorizedSource {
        AuthorizedSource {
            sha256: DIGEST.into(),
            file_name: "source.pdf".into(),
        }
    }

    struct Mock {
        selected: Mutex<Vec<Option<AuthorizedSource>>>,
        exists: bool,
        file: Option<DownloadedSource>,
        receipt: bool,
        fail_on: Option<&'static str>,
        calls: Mutex<Vec<String>>,
    }

    impl Mock {
        fn new(source: Option<AuthorizedSource>) -> Self {
            Self {
                selected: Mutex::new(vec![source]),
                exists: true,
                file: Some(DownloadedSource::new(b"a".to_vec())),
                receipt: true,
                fail_on: None,
                calls: Mutex::new(Vec::new()),
            }
        }
        fn call(&self, value: &str) -> bool {
            self.calls.lock().unwrap().push(value.into());
            self.fail_on
                .is_some_and(|failure| value.starts_with(failure))
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl JobSourceAdapter for Mock {
        type Error = &'static str;

        fn select_authorized_source(
            &self,
        ) -> impl Future<Output = Result<Option<AuthorizedSource>, Self::Error>> + Send {
            let select_count = self
                .calls
                .lock()
                .unwrap()
                .iter()
                .filter(|call| *call == "select")
                .count();
            let failed_now = self.call("select");
            let failed_second_select = self.fail_on == Some("select_second") && select_count == 1;
            let failed_after_receipt = self.fail_on == Some("select_after_receipt")
                && self
                    .calls
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|call| call == "receipt");
            let failed = failed_now || failed_after_receipt || failed_second_select;
            let value = {
                let mut selected = self.selected.lock().unwrap();
                if selected.len() > 1 {
                    selected.remove(0)
                } else {
                    selected[0].clone()
                }
            };
            async move {
                if failed {
                    Err("select failure")
                } else {
                    Ok(value)
                }
            }
        }
        fn exists<'a>(
            &'a self,
            path: &'a str,
        ) -> impl Future<Output = Result<bool, Self::Error>> + Send + 'a {
            let failed = self.call(&format!("exists:{path}"));
            let result = self.exists;
            async move {
                if failed {
                    Err("exists failure")
                } else {
                    Ok(result)
                }
            }
        }
        fn download<'a>(
            &'a self,
            path: &'a str,
        ) -> impl Future<Output = Result<Option<DownloadedSource>, Self::Error>> + Send + 'a
        {
            let failed = self.call(&format!("download:{path}"));
            let file = self.file.clone();
            async move {
                if failed {
                    Err("download failure")
                } else {
                    Ok(file)
                }
            }
        }
        fn record_download(&self) -> impl Future<Output = Result<bool, Self::Error>> + Send {
            let failed = self.call("receipt");
            let result = self.receipt;
            async move {
                if failed {
                    Err("receipt failure")
                } else {
                    Ok(result)
                }
            }
        }
    }

    struct AuditMock {
        allowed: Mutex<Vec<bool>>,
        receipt: bool,
        fail_on: Option<&'static str>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl AuditedDownloadAdapter for AuditMock {
        type Error = &'static str;

        fn still_authorized(&self) -> impl Future<Output = Result<bool, Self::Error>> + Send {
            let after_receipt = self.calls.lock().unwrap().contains(&"receipt");
            self.calls.lock().unwrap().push("authorize");
            let failed = self.fail_on == Some("authorize")
                || (self.fail_on == Some("authorize_after_receipt") && after_receipt);
            let allowed = {
                let mut values = self.allowed.lock().unwrap();
                if values.len() > 1 {
                    values.remove(0)
                } else {
                    values[0]
                }
            };
            async move {
                if failed {
                    Err("authorize failure")
                } else {
                    Ok(allowed)
                }
            }
        }
        fn record_download(&self) -> impl Future<Output = Result<bool, Self::Error>> + Send {
            self.calls.lock().unwrap().push("receipt");
            let failed = self.fail_on == Some("receipt");
            let receipt = self.receipt;
            async move {
                if failed {
                    Err("receipt failure")
                } else {
                    Ok(receipt)
                }
            }
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
        }
    }

    fn digest(bytes: &[u8]) -> String {
        if bytes == b"a" {
            DIGEST.into()
        } else {
            "b".repeat(64)
        }
    }

    #[test]
    fn permission_precedes_storage_and_availability_rechecks_selection() {
        let denied = Mock::new(None);
        assert_eq!(
            block_on(read_job_source(true, &denied, digest)),
            Ok(JobSourceResult::Forbidden)
        );
        assert_eq!(denied.calls(), ["select"]);

        let allowed = Mock::new(Some(source()));
        assert_eq!(
            block_on(read_job_source(true, &allowed, digest)),
            Ok(JobSourceResult::Available)
        );
        assert_eq!(
            allowed.calls(),
            [
                "select",
                &format!("exists:course-sources/{DIGEST}.pdf"),
                "select"
            ]
        );
    }

    #[test]
    fn delivery_checks_digest_then_authority_receipt_and_authority_again() {
        let allowed = Mock::new(Some(source()));
        assert!(matches!(
            block_on(read_job_source(false, &allowed, digest)),
            Ok(JobSourceResult::Delivered(_))
        ));
        assert_eq!(
            allowed.calls(),
            [
                "select",
                &format!("download:course-sources/{DIGEST}.pdf"),
                "select",
                "receipt",
                "select"
            ]
        );

        let changed_bytes = Mock {
            file: Some(DownloadedSource::new(b"changed".to_vec())),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &changed_bytes, digest)),
            Ok(JobSourceResult::Conflict)
        );
        assert_eq!(changed_bytes.calls().len(), 2);
    }

    #[test]
    fn denied_transitions_and_receipt_failures_stop_release() {
        let revoked = Mock {
            selected: Mutex::new(vec![Some(source()), None]),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(true, &revoked, digest)),
            Ok(JobSourceResult::Forbidden)
        );

        let receipt_denied = Mock {
            receipt: false,
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &receipt_denied, digest)),
            Ok(JobSourceResult::Unavailable)
        );
        assert_eq!(receipt_denied.calls().last().unwrap(), "receipt");

        let post_receipt_revoked = Mock {
            selected: Mutex::new(vec![Some(source()), Some(source()), None]),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &post_receipt_revoked, digest)),
            Ok(JobSourceResult::Forbidden)
        );
        assert_eq!(
            post_receipt_revoked.calls(),
            [
                "select",
                &format!("download:course-sources/{DIGEST}.pdf"),
                "select",
                "receipt",
                "select"
            ]
        );
    }

    #[test]
    fn size_and_digest_validation_match_legacy_limits() {
        let empty = Mock {
            file: Some(DownloadedSource::new(Vec::new())),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &empty, digest)),
            Ok(JobSourceResult::Conflict)
        );
        let oversized = Mock {
            file: Some(DownloadedSource::new(vec![0; MAX_SOURCE_BYTES + 1])),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &oversized, digest)),
            Ok(JobSourceResult::Conflict)
        );
        let exact_limit = Mock {
            file: Some(DownloadedSource::new(vec![0; MAX_SOURCE_BYTES])),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &exact_limit, |_| DIGEST.into())),
            Ok(JobSourceResult::Delivered(DeliveredSource {
                bytes: vec![0; MAX_SOURCE_BYTES],
                name: "source.pdf".into()
            }))
        );
        let invalid = Mock::new(Some(AuthorizedSource {
            sha256: "../private".into(),
            file_name: "x".into(),
        }));
        assert_eq!(
            block_on(read_job_source(false, &invalid, digest)),
            Ok(JobSourceResult::Forbidden)
        );
        assert_eq!(invalid.calls(), ["select"]);
    }

    #[test]
    fn audited_download_reauthorizes_before_and_after_receipt() {
        let initially_denied = AuditMock {
            allowed: Mutex::new(vec![false]),
            receipt: true,
            fail_on: None,
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            block_on(finish_audited_download(&initially_denied)),
            Err(AuditedDownloadError::AccessDenied)
        );
        assert_eq!(*initially_denied.calls.lock().unwrap(), ["authorize"]);

        let receipt_failed = AuditMock {
            allowed: Mutex::new(vec![true]),
            receipt: false,
            fail_on: None,
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            block_on(finish_audited_download(&receipt_failed)),
            Err(AuditedDownloadError::DownloadUnavailable)
        );
        assert_eq!(
            *receipt_failed.calls.lock().unwrap(),
            ["authorize", "receipt"]
        );

        let revoked_after = AuditMock {
            allowed: Mutex::new(vec![true, false]),
            receipt: true,
            fail_on: None,
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            block_on(finish_audited_download(&revoked_after)),
            Err(AuditedDownloadError::AccessDenied)
        );
        assert_eq!(
            *revoked_after.calls.lock().unwrap(),
            ["authorize", "receipt", "authorize"]
        );

        let stable = AuditMock {
            allowed: Mutex::new(vec![true]),
            receipt: true,
            fail_on: None,
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(block_on(finish_audited_download(&stable)), Ok(()));
        assert_eq!(
            *stable.calls.lock().unwrap(),
            ["authorize", "receipt", "authorize"]
        );
    }

    #[test]
    fn request_future_is_send() {
        fn assert_send<T: Send>(_: T) {}
        let mock = Mock::new(Some(source()));
        assert_send(read_job_source(false, &mock, digest));
    }

    #[test]
    fn adapter_errors_propagate_before_and_after_audit_without_release() {
        let before_storage = Mock {
            fail_on: Some("select"),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &before_storage, digest)),
            Err(JobSourceError::Adapter("select failure"))
        );
        assert_eq!(before_storage.calls(), ["select"]);

        let before_receipt = Mock {
            fail_on: Some("select_second"),
            selected: Mutex::new(vec![Some(source()), Some(source())]),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &before_receipt, digest)),
            Err(JobSourceError::Adapter("select failure"))
        );
        assert_eq!(
            before_receipt.calls(),
            [
                "select",
                &format!("download:course-sources/{DIGEST}.pdf"),
                "select"
            ]
        );

        let after_receipt = Mock {
            fail_on: Some("select_after_receipt"),
            selected: Mutex::new(vec![Some(source()), Some(source()), Some(source())]),
            ..Mock::new(Some(source()))
        };
        assert_eq!(
            block_on(read_job_source(false, &after_receipt, digest)),
            Err(JobSourceError::Adapter("select failure"))
        );
        assert_eq!(after_receipt.calls().last().unwrap(), "select");

        let audit_error = AuditMock {
            allowed: Mutex::new(vec![true]),
            receipt: true,
            fail_on: Some("receipt"),
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            block_on(finish_audited_download(&audit_error)),
            Err(AuditedDownloadError::Adapter("receipt failure"))
        );
        assert_eq!(*audit_error.calls.lock().unwrap(), ["authorize", "receipt"]);

        let authorization_error = AuditMock {
            allowed: Mutex::new(vec![true]),
            receipt: true,
            fail_on: Some("authorize"),
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            block_on(finish_audited_download(&authorization_error)),
            Err(AuditedDownloadError::Adapter("authorize failure"))
        );
        assert_eq!(*authorization_error.calls.lock().unwrap(), ["authorize"]);

        let authorization_after_receipt_error = AuditMock {
            allowed: Mutex::new(vec![true, true]),
            receipt: true,
            fail_on: Some("authorize_after_receipt"),
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            block_on(finish_audited_download(&authorization_after_receipt_error)),
            Err(AuditedDownloadError::Adapter("authorize failure"))
        );
        assert_eq!(
            *authorization_after_receipt_error.calls.lock().unwrap(),
            ["authorize", "receipt", "authorize"]
        );
        assert_eq!(
            AuditedDownloadError::<()>::AccessDenied.legacy_code(),
            Some("access_denied")
        );
        assert_eq!(
            AuditedDownloadError::<()>::DownloadUnavailable.legacy_code(),
            Some("download_unavailable")
        );
    }
}
