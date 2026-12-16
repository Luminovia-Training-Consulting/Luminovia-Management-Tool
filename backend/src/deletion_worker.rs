//! Caller-bound orchestration for confirmed account deletion work.
//!
//! This dependency-free module owns ordering and validation only. Concrete
//! adapters provide authenticated caller and permit types and perform I/O.

use core::{future::Future, pin::Pin};

/// Boxed async service result without requiring a runtime or async-trait crate.
pub type ServiceFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, DeletionError>> + Send + 'a>>;

/// Fail-closed orchestration errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeletionError {
    Unavailable,
    Unauthorized,
    Dependency,
}

/// Operation result returned by the privileged database adapter.
#[derive(Clone, Eq, PartialEq)]
pub struct DeletionResult {
    pub operation_id: String,
    pub status: DeletionStatus,
    pub kind: String,
    pub id: String,
}

/// Database lifecycle states recognized by the legacy worker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeletionStatus {
    Pending,
    Failed,
    Completed,
}

/// Exact immutable-version object identity from the manifest.
#[derive(Clone, Eq, PartialEq)]
#[cfg_attr(
    feature = "finance-db",
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct DeletionObject {
    pub bucket: String,
    pub path: String,
}

/// Entire privileged work receipt; validate all members before any mutation.
#[derive(Clone, Eq, PartialEq)]
pub struct DeletionWork {
    pub operation_id: String,
    pub status: DeletionStatus,
    pub kind: String,
    pub id: String,
    pub objects: Vec<DeletionObject>,
    pub auth_user_id: Option<String>,
    pub pending_uploads: u64,
}

/// Service permit tied to the exact borrowed caller capability and operation.
/// Its permit representation belongs to the adapter; this wrapper is not Clone.
pub struct ScopedPermit<'a, C, P> {
    caller: &'a C,
    operation_id: &'a str,
    permit: P,
}

impl<'a, C, P> ScopedPermit<'a, C, P> {
    fn new(caller: &'a C, operation_id: &'a str, permit: P) -> Self {
        Self {
            caller,
            operation_id,
            permit,
        }
    }
    /// Caller capability whose authorization produced this permit.
    pub fn caller(&self) -> &'a C {
        self.caller
    }
    /// Operation this capability was issued for.
    pub fn operation_id(&self) -> &str {
        self.operation_id
    }
    /// Adapter's opaque permit handle.
    pub fn permit(&self) -> &P {
        &self.permit
    }
}

/// Injectable privileged boundary. Implementations must verify the caller and
/// operation on every fresh authorization and enforce adapter-side permit scope.
pub trait DeletionServices {
    /// Request-bound authenticated context supplied by the outer caller.
    type CallerCapability;
    /// Opaque privileged permit type supplied by the adapter.
    type Permit;
    fn authorize<'a>(
        &'a self,
        caller: &'a Self::CallerCapability,
        operation_id: &'a str,
    ) -> ServiceFuture<'a, Self::Permit>;
    fn work<'a>(
        &'a self,
        permit: &'a ScopedPermit<'a, Self::CallerCapability, Self::Permit>,
    ) -> ServiceFuture<'a, DeletionWork>;
    fn remove_object<'a>(
        &'a self,
        permit: &'a ScopedPermit<'a, Self::CallerCapability, Self::Permit>,
        object: &'a DeletionObject,
    ) -> ServiceFuture<'a, ()>;
    fn object_absent<'a>(
        &'a self,
        permit: &'a ScopedPermit<'a, Self::CallerCapability, Self::Permit>,
        object: &'a DeletionObject,
    ) -> ServiceFuture<'a, bool>;
    fn apply<'a>(
        &'a self,
        permit: &'a ScopedPermit<'a, Self::CallerCapability, Self::Permit>,
    ) -> ServiceFuture<'a, ()>;
    fn delete_auth_user<'a>(
        &'a self,
        permit: &'a ScopedPermit<'a, Self::CallerCapability, Self::Permit>,
        user_id: &'a str,
    ) -> ServiceFuture<'a, ()>;
    fn auth_user_absent<'a>(
        &'a self,
        permit: &'a ScopedPermit<'a, Self::CallerCapability, Self::Permit>,
        user_id: &'a str,
    ) -> ServiceFuture<'a, bool>;
    fn complete<'a>(
        &'a self,
        permit: &'a ScopedPermit<'a, Self::CallerCapability, Self::Permit>,
    ) -> ServiceFuture<'a, DeletionResult>;
}

async fn fresh_permit<'a, S: DeletionServices>(
    caller: &'a S::CallerCapability,
    operation_id: &'a str,
    services: &'a S,
) -> Result<ScopedPermit<'a, S::CallerCapability, S::Permit>, DeletionError> {
    let permit = services.authorize(caller, operation_id).await?;
    Ok(ScopedPermit::new(caller, operation_id, permit))
}

/// Executes work with a fresh caller-bound permit for each privileged phase.
pub async fn execute_deletion<S: DeletionServices>(
    caller: &S::CallerCapability,
    operation_id: &str,
    services: &S,
) -> Result<DeletionResult, DeletionError> {
    let permit = fresh_permit(caller, operation_id, services).await?;
    let work = services.work(&permit).await?;
    validate_work(operation_id, &work)?;
    if work.status == DeletionStatus::Completed || work.pending_uploads > 0 {
        return Ok(DeletionResult {
            operation_id: work.operation_id,
            status: if work.pending_uploads > 0 {
                DeletionStatus::Pending
            } else {
                work.status
            },
            kind: work.kind,
            id: work.id,
        });
    }

    for object in &work.objects {
        let permit = fresh_permit(caller, operation_id, services).await?;
        services.remove_object(&permit, object).await?;
        if !services.object_absent(&permit, object).await? {
            return Err(DeletionError::Unavailable);
        }
    }
    let permit = fresh_permit(caller, operation_id, services).await?;
    services.apply(&permit).await?;
    if let Some(user_id) = &work.auth_user_id {
        let permit = fresh_permit(caller, operation_id, services).await?;
        if !services.auth_user_absent(&permit, user_id).await? {
            services.delete_auth_user(&permit, user_id).await?;
            if !services.auth_user_absent(&permit, user_id).await? {
                return Err(DeletionError::Unavailable);
            }
        }
    }
    let permit = fresh_permit(caller, operation_id, services).await?;
    let completed = services.complete(&permit).await?;
    if completed.operation_id != operation_id
        || completed.kind != work.kind
        || completed.id != work.id
        || completed.status != DeletionStatus::Completed
    {
        return Err(DeletionError::Unavailable);
    }
    Ok(completed)
}

fn validate_work(operation_id: &str, work: &DeletionWork) -> Result<(), DeletionError> {
    if work.operation_id != operation_id
        || !valid_uuid(&work.operation_id)
        || !valid_kind(&work.kind)
        || !valid_uuid(&work.id)
        || work.auth_user_id.as_deref()
            != (work.kind == "account" && work.status != DeletionStatus::Completed)
                .then_some(work.id.as_str())
        || work
            .auth_user_id
            .as_deref()
            .is_some_and(|id| !valid_uuid(id))
    {
        return Err(DeletionError::Unavailable);
    }
    if work.status == DeletionStatus::Completed
        && (!work.objects.is_empty() || work.pending_uploads != 0)
    {
        return Err(DeletionError::Unavailable);
    }
    if !valid_objects(&work.objects) {
        return Err(DeletionError::Unavailable);
    }
    Ok(())
}

pub(crate) const BUCKETS: [&str; 2] = ["portal-clean", "portal-quarantine"];

pub(crate) fn valid_path(path: &str) -> bool {
    path.encode_utf16().take(1025).count() <= 1024
        && path.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && !part
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\\' | '%' | '?' | '#'))
        })
}

impl DeletionObject {
    pub(crate) fn valid(&self) -> bool {
        BUCKETS.contains(&self.bucket.as_str()) && valid_path(&self.path)
    }
}

/// A version can exist in both buckets, but each exact object must be unique.
pub(crate) fn valid_objects(objects: &[DeletionObject]) -> bool {
    let mut keys = std::collections::HashSet::with_capacity(objects.len());
    objects
        .iter()
        .all(|obj| obj.valid() && keys.insert((obj.bucket.as_str(), obj.path.as_str())))
}

fn valid_kind(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 40
        && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// Mirrors the TypeScript UUID regex: RFC variant and version 1–8.
fn valid_uuid(value: &str) -> bool {
    crate::identifiers::parse_uuid_bytes(value)
        .is_ok_and(|bytes| matches!(bytes[6] >> 4, 1..=8) && bytes[8] >> 6 == 2)
}

#[cfg(test)]
mod tests {
    //! Mock-only tests cover caller scope, ordering, validation and retries.
    use super::*;
    use core::task::{Context, Poll, Waker};
    use std::sync::{Arc, Mutex};
    const OP: &str = "44444444-4444-4444-8444-444444444444";
    const ID: &str = "55555555-5555-4555-8555-555555555555";
    #[derive(Default)]
    struct State {
        calls: Vec<String>,
        auth_count: usize,
        work: Option<DeletionWork>,
        absent: bool,
        auth_exists: bool,
        auth_stuck: bool,
        receipt: Option<DeletionResult>,
        fail: Option<&'static str>,
        deny_auth_number: Option<usize>,
    }
    struct Mock(Arc<Mutex<State>>);
    impl Mock {
        fn record<T>(&self, name: String, value: T) -> Result<T, DeletionError> {
            let mut s = self.0.lock().unwrap();
            s.calls.push(name.clone());
            if s.fail == Some(name.as_str()) {
                Err(DeletionError::Dependency)
            } else {
                Ok(value)
            }
        }
        fn check(&self, p: &ScopedPermit<'_, String, String>) -> Result<(), DeletionError> {
            let current = self.0.lock().unwrap().auth_count;
            let latest = format!("p{current}");
            if p.caller() == "caller" && p.operation_id() == OP && p.permit() == &latest {
                Ok(())
            } else {
                Err(DeletionError::Unauthorized)
            }
        }
    }
    impl DeletionServices for Mock {
        type CallerCapability = String;
        type Permit = String;
        fn authorize<'a>(&'a self, c: &'a String, op: &'a str) -> ServiceFuture<'a, String> {
            Box::pin(async move {
                if c != "caller" || op != OP {
                    return Err(DeletionError::Unauthorized);
                }
                let mut s = self.0.lock().unwrap();
                s.auth_count += 1;
                s.calls.push("authorize".into());
                if s.deny_auth_number == Some(s.auth_count) {
                    return Err(DeletionError::Unauthorized);
                }
                Ok(format!("p{}", s.auth_count))
            })
        }
        fn work<'a>(
            &'a self,
            p: &'a ScopedPermit<'a, String, String>,
        ) -> ServiceFuture<'a, DeletionWork> {
            Box::pin(async move {
                self.check(p)?;
                let w = self
                    .0
                    .lock()
                    .unwrap()
                    .work
                    .clone()
                    .ok_or(DeletionError::Dependency)?;
                self.record("work".into(), w)
            })
        }
        fn remove_object<'a>(
            &'a self,
            p: &'a ScopedPermit<'a, String, String>,
            o: &'a DeletionObject,
        ) -> ServiceFuture<'a, ()> {
            Box::pin(async move {
                self.check(p)?;
                self.record(format!("remove:{}:{}", o.bucket, o.path), ())
            })
        }
        fn object_absent<'a>(
            &'a self,
            p: &'a ScopedPermit<'a, String, String>,
            _: &'a DeletionObject,
        ) -> ServiceFuture<'a, bool> {
            Box::pin(async move {
                self.check(p)?;
                let v = self.0.lock().unwrap().absent;
                self.record("object-absent".into(), v)
            })
        }
        fn apply<'a>(&'a self, p: &'a ScopedPermit<'a, String, String>) -> ServiceFuture<'a, ()> {
            Box::pin(async move {
                self.check(p)?;
                self.record("apply".into(), ())
            })
        }
        fn delete_auth_user<'a>(
            &'a self,
            p: &'a ScopedPermit<'a, String, String>,
            u: &'a str,
        ) -> ServiceFuture<'a, ()> {
            Box::pin(async move {
                self.check(p)?;
                if u != ID {
                    return Err(DeletionError::Unavailable);
                }
                self.record("delete-auth".into(), ())?;
                let mut state = self.0.lock().unwrap();
                if !state.auth_stuck {
                    state.auth_exists = false;
                }
                Ok(())
            })
        }
        fn auth_user_absent<'a>(
            &'a self,
            p: &'a ScopedPermit<'a, String, String>,
            u: &'a str,
        ) -> ServiceFuture<'a, bool> {
            Box::pin(async move {
                self.check(p)?;
                if u != ID {
                    return Err(DeletionError::Unavailable);
                }
                let v = !self.0.lock().unwrap().auth_exists;
                self.record("auth-absent".into(), v)
            })
        }
        fn complete<'a>(
            &'a self,
            p: &'a ScopedPermit<'a, String, String>,
        ) -> ServiceFuture<'a, DeletionResult> {
            Box::pin(async move {
                self.check(p)?;
                let r = self
                    .0
                    .lock()
                    .unwrap()
                    .receipt
                    .clone()
                    .ok_or(DeletionError::Dependency)?;
                self.record("complete".into(), r)
            })
        }
    }
    fn work() -> DeletionWork {
        DeletionWork {
            operation_id: OP.into(),
            status: DeletionStatus::Pending,
            kind: "account".into(),
            id: ID.into(),
            objects: vec![
                DeletionObject {
                    bucket: "portal-clean".into(),
                    path: "reserved/a".into(),
                },
                DeletionObject {
                    bucket: "portal-quarantine".into(),
                    path: "reserved/b".into(),
                },
            ],
            auth_user_id: Some(ID.into()),
            pending_uploads: 0,
        }
    }
    fn receipt() -> DeletionResult {
        DeletionResult {
            operation_id: OP.into(),
            status: DeletionStatus::Completed,
            kind: "account".into(),
            id: ID.into(),
        }
    }
    fn fixture(w: DeletionWork) -> (String, Mock, Arc<Mutex<State>>) {
        let s = Arc::new(Mutex::new(State {
            work: Some(w),
            absent: true,
            auth_exists: true,
            receipt: Some(receipt()),
            ..State::default()
        }));
        ("caller".into(), Mock(s.clone()), s)
    }
    fn assert_send<T: Send>(_: &T) {}
    fn run<T>(f: impl Future<Output = T>) -> T {
        let mut c = Context::from_waker(Waker::noop());
        let mut f = Box::pin(f);
        match f.as_mut().poll(&mut c) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("fixture future pending"),
        }
    }
    #[test]
    fn orders_phases_and_refreshes_each_permit() {
        let (c, m, s) = fixture(work());
        assert_send(&execute_deletion(&c, OP, &m));
        assert!(run(execute_deletion(&c, OP, &m)).is_ok());
        let s = s.lock().unwrap();
        assert_eq!(s.auth_count, 6);
        assert_eq!(
            s.calls,
            [
                "authorize",
                "work",
                "authorize",
                "remove:portal-clean:reserved/a",
                "object-absent",
                "authorize",
                "remove:portal-quarantine:reserved/b",
                "object-absent",
                "authorize",
                "apply",
                "authorize",
                "auth-absent",
                "delete-auth",
                "auth-absent",
                "authorize",
                "complete",
            ]
        );
    }
    #[test]
    fn pending_upload_fence_stops_mutations() {
        let mut w = work();
        w.pending_uploads = 1;
        let (c, m, s) = fixture(w);
        assert_eq!(
            run(execute_deletion(&c, OP, &m)).unwrap().status,
            DeletionStatus::Pending
        );
        assert_eq!(s.lock().unwrap().calls, ["authorize", "work"]);
    }
    #[test]
    fn completed_receipt_is_empty_and_retry_does_no_work() {
        let mut w = work();
        w.status = DeletionStatus::Completed;
        w.objects.clear();
        w.auth_user_id = None;
        let (c, m, s) = fixture(w);
        assert_eq!(
            run(execute_deletion(&c, OP, &m)).unwrap().status,
            DeletionStatus::Completed
        );
        assert_eq!(s.lock().unwrap().calls, ["authorize", "work"]);
    }
    #[test]
    fn validates_full_manifest_before_first_write() {
        let mut w = work();
        w.objects[1].path = "../foreign".into();
        let (c, m, s) = fixture(w);
        assert!(matches!(
            run(execute_deletion(&c, OP, &m)),
            Err(DeletionError::Unavailable)
        ));
        assert!(
            !s.lock()
                .unwrap()
                .calls
                .iter()
                .any(|x| x.starts_with("remove:"))
        );
    }
    #[test]
    fn ambiguous_paths_and_duplicate_objects_stop_before_the_first_write() {
        for path in [
            "", "/leading", "a//b", "a/./b", "a/../b", "a/b/", "a%2fb", "a?b", "a#b", "a\\b",
            "a\nb",
        ] {
            let mut w = work();
            w.objects[1].path = path.into();
            let (caller, services, state) = fixture(w);
            assert!(
                matches!(
                    run(execute_deletion(&caller, OP, &services)),
                    Err(DeletionError::Unavailable)
                ),
                "{path:?}"
            );
            assert_eq!(state.lock().unwrap().calls, ["authorize", "work"]);
        }
        let mut w = work();
        w.objects[1].path = w.objects[0].path.clone();
        assert!(valid_objects(&w.objects));
        w.objects[1] = w.objects[0].clone();
        let (caller, services, state) = fixture(w);
        assert!(matches!(
            run(execute_deletion(&caller, OP, &services)),
            Err(DeletionError::Unavailable)
        ));
        assert_eq!(state.lock().unwrap().calls, ["authorize", "work"]);
        assert!(valid_path(&"🦀".repeat(512)));
    }

    #[test]
    fn validates_uuid_kind_bucket_utf16_and_completed_fence() {
        let mut cases = Vec::new();
        let mut w = work();
        w.id = "00000000-0000-0000-0000-000000000000".into();
        cases.push(w);
        let mut w = work();
        w.kind = "Account".into();
        cases.push(w);
        let mut w = work();
        w.objects[0].bucket = "public".into();
        cases.push(w);
        let mut w = work();
        w.objects[0].path = "🦀".repeat(513);
        cases.push(w);
        let mut w = work();
        w.status = DeletionStatus::Completed;
        w.objects.clear();
        w.pending_uploads = 1;
        cases.push(w);
        for w in cases {
            let (c, m, s) = fixture(w);
            assert!(matches!(
                run(execute_deletion(&c, OP, &m)),
                Err(DeletionError::Unavailable)
            ));
            assert!(
                !s.lock()
                    .unwrap()
                    .calls
                    .iter()
                    .any(|x| x.starts_with("remove:"))
            );
        }
    }
    #[test]
    fn failures_and_ambiguous_absence_do_not_complete() {
        for at in ["remove:portal-clean:reserved/a", "apply", "complete"] {
            let (c, m, s) = fixture(work());
            s.lock().unwrap().fail = Some(at);
            assert!(matches!(
                run(execute_deletion(&c, OP, &m)),
                Err(DeletionError::Dependency)
            ));
            if at != "complete" {
                assert!(!s.lock().unwrap().calls.iter().any(|x| x == "complete"));
            }
        }
        let (c, m, s) = fixture(work());
        s.lock().unwrap().absent = false;
        assert!(matches!(
            run(execute_deletion(&c, OP, &m)),
            Err(DeletionError::Unavailable)
        ));
        assert!(!s.lock().unwrap().calls.iter().any(|x| x == "apply"));
    }

    #[test]
    fn fresh_authorization_denial_stops_later_object_writes() {
        let (c, m, s) = fixture(work());
        s.lock().unwrap().deny_auth_number = Some(3);
        assert!(matches!(
            run(execute_deletion(&c, OP, &m)),
            Err(DeletionError::Unauthorized)
        ));
        let state = s.lock().unwrap();
        assert_eq!(
            state
                .calls
                .iter()
                .filter(|x| x.starts_with("remove:"))
                .count(),
            1
        );
        assert!(!state.calls.iter().any(|x| x == "apply" || x == "complete"));
    }
    #[test]
    fn absent_auth_is_checked_once_and_bad_completion_rejected() {
        let mut w = work();
        w.objects.clear();
        let (c, m, s) = fixture(w);
        s.lock().unwrap().auth_exists = false;
        assert!(run(execute_deletion(&c, OP, &m)).is_ok());
        assert_eq!(
            s.lock()
                .unwrap()
                .calls
                .iter()
                .filter(|x| *x == "auth-absent")
                .count(),
            1
        );
        let (c, m, s) = fixture(work());
        s.lock().unwrap().receipt = Some(DeletionResult {
            id: OP.into(),
            ..receipt()
        });
        assert!(matches!(
            run(execute_deletion(&c, OP, &m)),
            Err(DeletionError::Unavailable)
        ));
    }

    #[test]
    fn auth_persistence_after_delete_prevents_completion() {
        let (c, m, s) = fixture(work());
        s.lock().unwrap().auth_stuck = true;
        assert!(matches!(
            run(execute_deletion(&c, OP, &m)),
            Err(DeletionError::Unavailable)
        ));
        assert!(s.lock().unwrap().calls.iter().any(|x| x == "delete-auth"));
        assert!(!s.lock().unwrap().calls.iter().any(|x| x == "complete"));
    }
}
