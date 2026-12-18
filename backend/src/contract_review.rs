//! Bounded orchestration for staff contract-review downloads.
//!
//! The HTTP/database/storage adapters supply the current grant and version,
//! stream bounded bytes. SHA-256 is computed locally from the returned bytes. This
//! module releases bytes only after the same grant is rechecked on both sides
//! of the audit receipt.

use sha2::{Digest, Sha256};
use std::future::Future;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct UserId([u8; 16]);

impl UserId {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct VersionId([u8; 16]);

impl VersionId {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DocumentId([u8; 16]);

impl DocumentId {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
}

#[derive(Clone, Copy)]
pub struct DownloadRequest {
    /// Authenticated staff actor; never infer authority from the owner ID.
    pub actor: UserId,
    /// Owner whose current contract-review grant is checked on every selection.
    pub owner: UserId,
    /// Exact requested version, parsed and canonicalized by the HTTP boundary.
    pub version_id: VersionId,
    pub max_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    pub document_id: DocumentId,
    pub version_id: VersionId,
    pub file_name: String,
    /// Canonical lowercase SHA-256 hex as selected by the current grant query.
    pub sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Version {
    pub id: VersionId,
    pub document_id: DocumentId,
    pub object_path: String,
    pub clean: bool,
    pub mime_type: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
}

/// A storage response stream. Adapters must honor `max_bytes` when producing
/// each chunk; cancellation must promptly stop the underlying read.
pub trait ContractObjectStream: Send {
    type Error: Send;

    fn next_chunk(
        &mut self,
        max_bytes: usize,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>> + Send;

    fn cancel(&mut self);
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleasedContract {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadError {
    AccessDenied,
    DownloadUnavailable,
}

/// Ports for the application service. `current_selection` must bind its
/// authorization lookup to the authenticated session for the supplied actor,
/// then re-evaluate that actor's staff grant, target owner, exact pending
/// version and current document/version mapping on every invocation. The
/// adapter must not substitute a different actor/session.
pub trait ContractReviewDependencies: Send + Sync {
    type Error: Send;
    type ObjectStream: ContractObjectStream<Error = Self::Error> + Send;

    fn current_selection(
        &self,
        actor: UserId,
        owner: UserId,
        version_id: VersionId,
        document_id: Option<DocumentId>,
    ) -> impl Future<Output = Result<Option<Selection>, Self::Error>> + Send;

    fn version(
        &self,
        version_id: VersionId,
    ) -> impl Future<Output = Result<Option<Version>, Self::Error>> + Send;

    fn read_clean_object(
        &self,
        object_path: String,
        exact_byte_cap: u64,
    ) -> impl Future<Output = Result<Option<Self::ObjectStream>, Self::Error>> + Send;

    fn record_download(
        &self,
        actor: UserId,
        version_id: VersionId,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

/// Select, verify, audit, and release a contract-review download.
///
/// Selection errors, stale grants, missing metadata, and Storage/hash/size
/// failures all fail closed as `AccessDenied`. An unsuccessful audit receipt
/// is `DownloadUnavailable`; the post-receipt grant check still runs only
/// after a successful receipt. No bytes are returned before that final check.
pub async fn download_contract<D: ContractReviewDependencies>(
    dependencies: &D,
    request: DownloadRequest,
) -> Result<ReleasedContract, DownloadError> {
    if request.max_bytes == 0 {
        return Err(DownloadError::AccessDenied);
    }

    // The route performs an outer current-grant lookup before entering this
    // helper. Preserve it here as a distinct check, then repeat the exact
    // selection before loading version metadata.
    let initial = current_selection(
        dependencies,
        request.actor,
        request.owner,
        request.version_id,
        None,
    )
    .await?;
    if initial.version_id != request.version_id {
        return Err(DownloadError::AccessDenied);
    }

    let selected = current_selection(
        dependencies,
        request.actor,
        request.owner,
        request.version_id,
        Some(initial.document_id),
    )
    .await?;
    if selected.document_id != initial.document_id
        || selected.version_id != request.version_id
        || !crate::hex::is_lower_hex(&selected.sha256, 64)
    {
        return Err(DownloadError::AccessDenied);
    }

    let version = dependencies
        .version(selected.version_id)
        .await
        .map_err(|_| DownloadError::AccessDenied)?
        .ok_or(DownloadError::AccessDenied)?;
    if version.document_id != selected.document_id
        || version.id != selected.version_id
        || !version.clean
        || version.mime_type != "application/pdf"
        || version.sha256.as_deref() != Some(selected.sha256.as_str())
        || version.size_bytes == 0
        || version.size_bytes > request.max_bytes
    {
        return Err(DownloadError::AccessDenied);
    }

    let mut stream = dependencies
        .read_clean_object(version.object_path, version.size_bytes)
        .await
        .map_err(|_| DownloadError::AccessDenied)?
        .ok_or(DownloadError::AccessDenied)?;
    let bytes = read_exact_stream(&mut stream, version.size_bytes).await?;
    let selected_digest = parse_sha256_hex(&selected.sha256).ok_or(DownloadError::AccessDenied)?;
    if <[u8; 32]>::from(Sha256::digest(&bytes)) != selected_digest {
        return Err(DownloadError::AccessDenied);
    }

    ensure_same_selection(dependencies, request, &selected).await?;
    let recorded = dependencies
        .record_download(request.actor, selected.version_id)
        .await
        .map_err(|_| DownloadError::DownloadUnavailable)?;
    if !recorded {
        return Err(DownloadError::DownloadUnavailable);
    }
    ensure_same_selection(dependencies, request, &selected).await?;

    Ok(ReleasedContract {
        name: selected.file_name,
        bytes,
    })
}

async fn read_exact_stream<S: ContractObjectStream>(
    stream: &mut S,
    exact_byte_cap: u64,
) -> Result<Vec<u8>, DownloadError> {
    let capacity = match usize::try_from(exact_byte_cap) {
        Ok(capacity) => capacity,
        Err(_) => {
            stream.cancel();
            return Err(DownloadError::AccessDenied);
        }
    };
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(capacity).is_err() {
        stream.cancel();
        return Err(DownloadError::AccessDenied);
    }
    let mut empty_chunks = 0_u8;
    loop {
        let remaining = capacity - bytes.len();
        let chunk_limit = remaining.clamp(1, 64 * 1024);
        let chunk = stream.next_chunk(chunk_limit).await.map_err(|_| {
            stream.cancel();
            DownloadError::AccessDenied
        })?;
        let Some(chunk) = chunk else {
            if bytes.len() == capacity {
                return Ok(bytes);
            }
            stream.cancel();
            return Err(DownloadError::AccessDenied);
        };
        if chunk.len() > chunk_limit || chunk.len() > remaining {
            stream.cancel();
            return Err(DownloadError::AccessDenied);
        }
        if chunk.is_empty() {
            empty_chunks = empty_chunks.saturating_add(1);
            if empty_chunks >= 8 {
                stream.cancel();
                return Err(DownloadError::AccessDenied);
            }
            continue;
        }
        empty_chunks = 0;
        bytes.extend_from_slice(&chunk);
    }
}

async fn current_selection<D: ContractReviewDependencies>(
    dependencies: &D,
    actor: UserId,
    owner: UserId,
    version_id: VersionId,
    document_id: Option<DocumentId>,
) -> Result<Selection, DownloadError> {
    dependencies
        .current_selection(actor, owner, version_id, document_id)
        .await
        .map_err(|_| DownloadError::AccessDenied)?
        .ok_or(DownloadError::AccessDenied)
}

async fn ensure_same_selection<D: ContractReviewDependencies>(
    dependencies: &D,
    request: DownloadRequest,
    expected: &Selection,
) -> Result<(), DownloadError> {
    let current = current_selection(
        dependencies,
        request.actor,
        request.owner,
        request.version_id,
        Some(expected.document_id),
    )
    .await?;
    if current.document_id != expected.document_id
        || current.version_id != expected.version_id
        || current.sha256 != expected.sha256
        || current.file_name != expected.file_name
    {
        return Err(DownloadError::AccessDenied);
    }
    Ok(())
}

fn parse_sha256_hex(value: &str) -> Option<[u8; 32]> {
    if !crate::hex::is_lower_hex(value, 64) {
        return None;
    }
    let mut digest = [0_u8; 32];
    for (index, pair) in value.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let high = hex_nibble(pair[0])?;
        let low = hex_nibble(pair[1])?;
        digest[index] = (high << 4) | low;
    }
    Some(digest)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        future::{Future, ready},
        pin::pin,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        task::{Context, Poll, Waker},
    };

    const MAX_BYTES: u64 = 1024;

    fn user(byte: u8) -> UserId {
        UserId::from_bytes([byte; 16])
    }

    fn version_id(byte: u8) -> VersionId {
        VersionId::from_bytes([byte; 16])
    }

    fn document_id(byte: u8) -> DocumentId {
        DocumentId::from_bytes([byte; 16])
    }

    fn request() -> DownloadRequest {
        DownloadRequest {
            actor: user(1),
            owner: user(2),
            version_id: version_id(3),
            max_bytes: MAX_BYTES,
        }
    }

    fn version(sha256: String, size_bytes: u64) -> Version {
        Version {
            id: version_id(3),
            document_id: document_id(4),
            object_path: "private/path".to_owned(),
            clean: true,
            mime_type: "application/pdf".to_owned(),
            size_bytes,
            sha256: Some(sha256),
        }
    }

    fn selection(sha256: String) -> Selection {
        Selection {
            document_id: document_id(4),
            version_id: version_id(3),
            file_name: "Agreement.pdf".to_owned(),
            sha256,
        }
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    enum Call {
        Selection(UserId, UserId, VersionId, Option<DocumentId>),
        Version(VersionId),
        Download(String, u64),
        Audit(UserId, VersionId),
    }

    type FakeChunks = VecDeque<Result<Option<Vec<u8>>, ()>>;

    struct Fake {
        selections: Mutex<VecDeque<Result<Option<Selection>, ()>>>,
        version: Mutex<Result<Option<Version>, ()>>,
        object: Mutex<Result<Option<FakeChunks>, ()>>,
        cancelled: Arc<AtomicBool>,
        audit: Mutex<Result<bool, ()>>,
        calls: Mutex<Vec<Call>>,
    }

    impl Fake {
        fn new(content: &[u8]) -> (Self, String) {
            let sha256 = crate::hex::sha256_hex(content);
            (
                Self {
                    selections: Mutex::new(VecDeque::new()),
                    version: Mutex::new(Ok(Some(version(sha256.clone(), content.len() as u64)))),
                    object: Mutex::new(Ok(Some(
                        content
                            .chunks(7)
                            .map(|part| Ok(Some(part.to_vec())))
                            .collect(),
                    ))),
                    cancelled: Arc::new(AtomicBool::new(false)),
                    audit: Mutex::new(Ok(true)),
                    calls: Mutex::new(Vec::new()),
                },
                sha256,
            )
        }

        fn queue_selections(
            &self,
            values: impl IntoIterator<Item = Result<Option<Selection>, ()>>,
        ) {
            *self.selections.lock().unwrap() = values.into_iter().collect();
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }
    }

    struct FakeStream {
        chunks: FakeChunks,
        cancelled: Arc<AtomicBool>,
    }

    impl ContractObjectStream for FakeStream {
        type Error = ();

        fn next_chunk(
            &mut self,
            _max_bytes: usize,
        ) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>> + Send {
            ready(self.chunks.pop_front().unwrap_or(Ok(None)))
        }

        fn cancel(&mut self) {
            self.cancelled.store(true, Ordering::SeqCst);
        }
    }

    impl ContractReviewDependencies for Fake {
        type Error = ();
        type ObjectStream = FakeStream;

        fn current_selection(
            &self,
            actor: UserId,
            owner: UserId,
            version_id: VersionId,
            document_id: Option<DocumentId>,
        ) -> impl Future<Output = Result<Option<Selection>, Self::Error>> + Send {
            self.calls
                .lock()
                .unwrap()
                .push(Call::Selection(actor, owner, version_id, document_id));
            let value = self
                .selections
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Ok(Some(selection(crate::hex::sha256_hex(b"fictional pdf")))));
            ready(value)
        }

        fn version(
            &self,
            version_id: VersionId,
        ) -> impl Future<Output = Result<Option<Version>, Self::Error>> + Send {
            self.calls.lock().unwrap().push(Call::Version(version_id));
            let value = self.version.lock().unwrap().clone();
            ready(value)
        }

        fn read_clean_object(
            &self,
            object_path: String,
            exact_byte_cap: u64,
        ) -> impl Future<Output = Result<Option<Self::ObjectStream>, Self::Error>> + Send {
            self.calls
                .lock()
                .unwrap()
                .push(Call::Download(object_path, exact_byte_cap));
            let value = self.object.lock().unwrap().clone().map(|chunks| {
                chunks.map(|chunks| FakeStream {
                    chunks,
                    cancelled: self.cancelled.clone(),
                })
            });
            ready(value)
        }

        fn record_download(
            &self,
            actor: UserId,
            version_id: VersionId,
        ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
            self.calls
                .lock()
                .unwrap()
                .push(Call::Audit(actor, version_id));
            let value = *self.audit.lock().unwrap();
            ready(value)
        }
    }

    fn run<F: Future>(future: F) -> F::Output {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        match pin!(future).as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("test future unexpectedly pending"),
        }
    }

    #[test]
    fn releases_exact_verified_bytes_only_after_four_live_selection_checks_and_audit() {
        let bytes = b"%PDF-1.4 fictional agreement";
        let (fake, sha) = Fake::new(bytes);
        let selected = selection(sha);
        fake.queue_selections([
            Ok(Some(selected.clone())),
            Ok(Some(selected.clone())),
            Ok(Some(selected.clone())),
            Ok(Some(selected.clone())),
        ]);

        let result = run(download_contract(&fake, request())).unwrap();
        assert_eq!(result.name, "Agreement.pdf");
        assert_eq!(result.bytes, bytes);
        assert_eq!(
            fake.calls(),
            [
                Call::Selection(user(1), user(2), version_id(3), None),
                Call::Selection(user(1), user(2), version_id(3), Some(document_id(4)),),
                Call::Version(version_id(3)),
                Call::Download("private/path".to_owned(), bytes.len() as u64),
                Call::Selection(user(1), user(2), version_id(3), Some(document_id(4)),),
                Call::Audit(user(1), version_id(3)),
                Call::Selection(user(1), user(2), version_id(3), Some(document_id(4)),),
            ],
        );
    }

    #[test]
    fn invalid_or_missing_initial_grant_stops_before_version_and_storage() {
        let (fake, _sha) = Fake::new(b"pdf");
        fake.queue_selections([Ok(None)]);
        assert_eq!(
            run(download_contract(&fake, request())),
            Err(DownloadError::AccessDenied)
        );
        assert_eq!(
            fake.calls(),
            [Call::Selection(user(1), user(2), version_id(3), None)]
        );

        let (fake, sha) = Fake::new(b"pdf");
        let mut wrong = selection(sha);
        wrong.version_id = version_id(9);
        fake.queue_selections([Ok(Some(wrong))]);
        assert_eq!(
            run(download_contract(&fake, request())),
            Err(DownloadError::AccessDenied)
        );
        assert_eq!(
            fake.calls(),
            [Call::Selection(user(1), user(2), version_id(3), None)]
        );
    }

    #[test]
    fn rejects_nonclean_wrong_type_bad_digest_and_out_of_bound_version_before_read() {
        for mutate in [0_u8, 1, 2, 3, 4] {
            let bytes = b"pdf";
            let (fake, sha) = Fake::new(bytes);
            fake.queue_selections([
                Ok(Some(selection(sha.clone()))),
                Ok(Some(selection(sha.clone()))),
            ]);
            let mut metadata = version(sha, bytes.len() as u64);
            match mutate {
                0 => metadata.clean = false,
                1 => metadata.mime_type = "application/octet-stream".to_owned(),
                2 => metadata.sha256 = Some("f".repeat(64)),
                3 => metadata.size_bytes = 0,
                _ => metadata.size_bytes = MAX_BYTES + 1,
            }
            *fake.version.lock().unwrap() = Ok(Some(metadata));
            assert_eq!(
                run(download_contract(&fake, request())),
                Err(DownloadError::AccessDenied)
            );
            assert_eq!(fake.calls().len(), 3);
        }

        let (fake, _) = Fake::new(b"pdf");
        assert_eq!(
            run(download_contract(
                &fake,
                DownloadRequest {
                    max_bytes: 0,
                    ..request()
                }
            )),
            Err(DownloadError::AccessDenied),
        );
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn rejects_short_overlong_and_same_length_corrupt_storage_without_audit() {
        for object_bytes in [b"pd".to_vec(), b"pdf!".to_vec(), b"bad".to_vec()] {
            let (fake, sha) = Fake::new(b"pdf");
            fake.queue_selections([
                Ok(Some(selection(sha.clone()))),
                Ok(Some(selection(sha.clone()))),
            ]);
            *fake.object.lock().unwrap() = Ok(Some(
                object_bytes
                    .chunks(2)
                    .map(|part| Ok(Some(part.to_vec())))
                    .collect(),
            ));
            assert_eq!(
                run(download_contract(&fake, request())),
                Err(DownloadError::AccessDenied)
            );
            assert!(
                !fake
                    .calls()
                    .iter()
                    .any(|call| matches!(call, Call::Audit(..)))
            );
        }

        for missing in [false, true] {
            let (fake, sha) = Fake::new(b"pdf");
            fake.queue_selections([Ok(Some(selection(sha.clone()))), Ok(Some(selection(sha)))]);
            *fake.object.lock().unwrap() = if missing { Ok(None) } else { Err(()) };
            assert_eq!(
                run(download_contract(&fake, request())),
                Err(DownloadError::AccessDenied)
            );
            assert_eq!(fake.calls().len(), 4);
            assert!(
                !fake
                    .calls()
                    .iter()
                    .any(|call| matches!(call, Call::Audit(..)))
            );
        }
    }

    #[test]
    fn cancels_overrun_and_rejects_stream_error_or_premature_eof_without_audit() {
        // The metadata declares three bytes; two chunks fit but the third
        // pushes the stream beyond the exact cap and must trigger cancel.
        let (fake, sha) = Fake::new(b"pdf");
        fake.queue_selections([Ok(Some(selection(sha.clone()))), Ok(Some(selection(sha)))]);
        *fake.object.lock().unwrap() = Ok(Some(VecDeque::from([
            Ok(Some(b"pd".to_vec())),
            Ok(Some(b"fx".to_vec())),
        ])));
        assert_eq!(
            run(download_contract(&fake, request())),
            Err(DownloadError::AccessDenied)
        );
        assert!(fake.cancelled.load(Ordering::SeqCst));
        assert!(
            !fake
                .calls()
                .iter()
                .any(|call| matches!(call, Call::Audit(..)))
        );

        for (chunks, cancelled) in [
            (VecDeque::from([Ok(Some(b"pd".to_vec())), Ok(None)]), true),
            (VecDeque::from([Ok(Some(b"pd".to_vec())), Err(())]), true),
            (
                (0..8)
                    .map(|_| Ok(Some(Vec::new())))
                    .collect::<VecDeque<_>>(),
                true,
            ),
        ] {
            let (fake, sha) = Fake::new(b"pdf");
            fake.queue_selections([Ok(Some(selection(sha.clone()))), Ok(Some(selection(sha)))]);
            *fake.object.lock().unwrap() = Ok(Some(chunks));
            assert_eq!(
                run(download_contract(&fake, request())),
                Err(DownloadError::AccessDenied)
            );
            assert!(
                !fake
                    .calls()
                    .iter()
                    .any(|call| matches!(call, Call::Audit(..)))
            );
            assert_eq!(fake.cancelled.load(Ordering::SeqCst), cancelled);
        }

        let (fake, sha) = Fake::new(b"pdf");
        fake.queue_selections([Ok(Some(selection(sha.clone()))), Ok(Some(selection(sha)))]);
        *fake.version.lock().unwrap() = Ok(Some(version(crate::hex::sha256_hex(b"pdf"), u64::MAX)));
        assert_eq!(
            run(download_contract(
                &fake,
                DownloadRequest {
                    max_bytes: u64::MAX,
                    ..request()
                }
            )),
            Err(DownloadError::AccessDenied)
        );
        assert!(fake.cancelled.load(Ordering::SeqCst));
    }

    #[test]
    fn revoked_or_changed_selection_after_read_or_receipt_never_releases_bytes() {
        let (fake, sha) = Fake::new(b"pdf");
        let selected = selection(sha.clone());
        fake.queue_selections([
            Ok(Some(selected.clone())),
            Ok(Some(selected.clone())),
            Ok(None),
        ]);
        assert_eq!(
            run(download_contract(&fake, request())),
            Err(DownloadError::AccessDenied)
        );
        assert!(
            !fake
                .calls()
                .iter()
                .any(|call| matches!(call, Call::Audit(..)))
        );

        for final_selection in [
            Ok(None),
            Ok(Some(Selection {
                file_name: "Changed.pdf".to_owned(),
                ..selected.clone()
            })),
        ] {
            let (fake, sha) = Fake::new(b"pdf");
            let selected = selection(sha);
            fake.queue_selections([
                Ok(Some(selected.clone())),
                Ok(Some(selected.clone())),
                Ok(Some(selected.clone())),
                final_selection,
            ]);
            assert_eq!(
                run(download_contract(&fake, request())),
                Err(DownloadError::AccessDenied)
            );
            assert!(
                fake.calls()
                    .iter()
                    .any(|call| matches!(call, Call::Audit(..)))
            );
        }
    }

    #[test]
    fn audit_failure_is_unavailable_and_stops_before_final_authorization_check() {
        for failed in [Ok(false), Err(())] {
            let (fake, sha) = Fake::new(b"pdf");
            let selected = selection(sha);
            fake.queue_selections([
                Ok(Some(selected.clone())),
                Ok(Some(selected.clone())),
                Ok(Some(selected.clone())),
            ]);
            *fake.audit.lock().unwrap() = failed;
            assert_eq!(
                run(download_contract(&fake, request())),
                Err(DownloadError::DownloadUnavailable)
            );
            assert_eq!(fake.calls().len(), 6);
        }
    }
}
