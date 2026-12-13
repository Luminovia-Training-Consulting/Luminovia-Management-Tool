//! Holds a deletion barrier until every remote write has definitely settled.
//!
//! An unacknowledged write is deliberately indistinguishable from an in-flight
//! write: dropping its acknowledgement token retains the lease. Callers must
//! acknowledge only after receiving a definite response from the storage API.

use std::{
    future::Future,
    sync::{Arc, Mutex},
};

/// Operations that acquire and release the database deletion barrier.
pub trait UploadLeaseDependencies: Send + Sync {
    type Lease: Clone + Send;
    type Error: Send;

    fn begin(&self) -> impl Future<Output = Result<Self::Lease, Self::Error>> + Send;
    fn end(&self, lease: Self::Lease) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Error returned when the writer finishes successfully with unsettled writes.
pub trait UploadLeaseError: Sized {
    fn deletion_unavailable() -> Self;
}

/// Tracks remote writes made under one lease. Each write must consume its own
/// acknowledgement token after a definite response.
#[derive(Clone)]
pub struct UploadWrites {
    state: Arc<Mutex<WriteState>>,
}

#[derive(Default)]
struct WriteState {
    unacknowledged: usize,
    closed: bool,
}

impl UploadWrites {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(WriteState::default())),
        }
    }

    /// Marks a remote write as potentially active and returns its acknowledgement.
    pub fn begin(&self) -> Result<WriteAcknowledgement, WritesClosed> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.closed {
            return Err(WritesClosed);
        }
        state.unacknowledged += 1;
        Ok(WriteAcknowledgement {
            state: Arc::clone(&self.state),
        })
    }

    fn close_and_has_unacknowledged(&self) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
        state.unacknowledged > 0
    }
}

/// Returned when a writer attempts to register work after it has settled.
#[derive(Debug, PartialEq, Eq)]
pub struct WritesClosed;

/// A definite response that this particular remote write has settled.
///
/// This token is neither `Clone` nor `Debug`, so acknowledgements cannot be
/// duplicated and diagnostic formatting cannot expose lease-related values.
pub struct WriteAcknowledgement {
    state: Arc<Mutex<WriteState>>,
}

impl WriteAcknowledgement {
    /// Acknowledge the write after a definite success or failure response.
    pub fn acknowledge(self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        debug_assert!(state.unacknowledged > 0);
        state.unacknowledged -= 1;
    }
}

struct LeaseGuard<'a, D: UploadLeaseDependencies> {
    dependencies: &'a D,
    lease: Option<D::Lease>,
    writes: UploadWrites,
}

impl<D: UploadLeaseDependencies> LeaseGuard<'_, D> {
    async fn release(mut self) -> Result<(), D::Error> {
        self.writes.close_and_has_unacknowledged();
        self.dependencies
            .end(self.lease.take().expect("lease is present"))
            .await
    }
}

impl<D: UploadLeaseDependencies> Drop for LeaseGuard<'_, D> {
    fn drop(&mut self) {
        // Cancellation must close every clone while preserving the database
        // lease itself for recovery.
        self.writes.close_and_has_unacknowledged();
    }
}

/// Execute work while holding a deletion lease.
///
/// The lease is released after the writer and its cleanup settle only if every
/// remote write was acknowledged. Cancellation, panic, or an unacknowledged
/// write retains the lease. A settled writer failure is returned after release.
pub async fn with_upload_lease<D, W, F, T>(dependencies: &D, write: W) -> Result<T, D::Error>
where
    D: UploadLeaseDependencies,
    D::Error: UploadLeaseError,
    W: FnOnce(D::Lease, UploadWrites) -> F,
    F: Future<Output = Result<T, D::Error>> + Send,
    T: Send,
{
    let lease = dependencies.begin().await?;
    let writes = UploadWrites::new();
    let guard = LeaseGuard {
        dependencies,
        lease: Some(lease),
        writes: writes.clone(),
    };
    let result = write(
        guard.lease.as_ref().expect("lease is present").clone(),
        writes.clone(),
    )
    .await;

    if writes.close_and_has_unacknowledged() {
        return match result {
            Err(error) => Err(error),
            Ok(_) => Err(D::Error::deletion_unavailable()),
        };
    }

    guard.release().await?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct MockDependencies {
        calls: Arc<Mutex<Vec<&'static str>>>,
        ended_leases: Arc<Mutex<Vec<u64>>>,
        fail_begin: bool,
        fail_end: bool,
    }

    impl UploadLeaseDependencies for MockDependencies {
        type Lease = u64;
        type Error = TestError;

        async fn begin(&self) -> Result<Self::Lease, Self::Error> {
            self.calls.lock().unwrap().push("begin");
            if self.fail_begin {
                return Err(TestError::Acquisition);
            }
            Ok(42)
        }

        async fn end(&self, lease: Self::Lease) -> Result<(), Self::Error> {
            self.calls.lock().unwrap().push("end");
            self.ended_leases.lock().unwrap().push(lease);
            if self.fail_end {
                Err(TestError::Release)
            } else {
                Ok(())
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum TestError {
        Acquisition,
        Writer,
        DeletionUnavailable,
        Release,
    }

    impl UploadLeaseError for TestError {
        fn deletion_unavailable() -> Self {
            Self::DeletionUnavailable
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        use std::{
            pin::pin,
            task::{Context, Poll, Waker},
        };
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = pin!(future);
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
        }
    }

    #[test]
    fn acquisition_failure_never_invokes_writer_or_release() {
        let deps = MockDependencies {
            fail_begin: true,
            ..MockDependencies::default()
        };
        let result: Result<(), TestError> = block_on(with_upload_lease(&deps, |_, _| async {
            panic!("writer cannot run before a lease is acquired")
        }));
        assert_eq!(result, Err(TestError::Acquisition));
        assert_eq!(*deps.calls.lock().unwrap(), ["begin"]);
    }

    #[test]
    fn multiple_acknowledgements_are_independent_and_ordered() {
        let deps = MockDependencies::default();
        let writes = UploadWrites::new();
        let first = writes.begin().unwrap();
        let second = writes.begin().unwrap();
        first.acknowledge();
        assert!(writes.close_and_has_unacknowledged());
        assert!(writes.begin().is_err());
        second.acknowledge();
        assert!(!writes.close_and_has_unacknowledged());

        let result = block_on(with_upload_lease(&deps, |lease, writes| async move {
            assert_eq!(lease, 42);
            let quarantine = writes.begin().unwrap();
            let promote = writes.begin().unwrap();
            promote.acknowledge();
            quarantine.acknowledge();
            Ok::<_, TestError>(42)
        }));
        assert_eq!(result, Ok(42));
        assert_eq!(*deps.calls.lock().unwrap(), ["begin", "end"]);
        assert_eq!(*deps.ended_leases.lock().unwrap(), [42]);
    }

    #[test]
    fn unacknowledged_success_retains_lease_and_reports_unavailable() {
        let deps = MockDependencies::default();
        let result = block_on(with_upload_lease(&deps, |_, writes| async move {
            let _unknown_remote_write = writes.begin().unwrap();
            Ok::<_, TestError>(())
        }));
        assert_eq!(result, Err(TestError::DeletionUnavailable));
        assert_eq!(*deps.calls.lock().unwrap(), ["begin"]);
    }

    #[test]
    fn settled_writer_error_releases_lease_and_preserves_error() {
        let deps = MockDependencies::default();
        let result = block_on(with_upload_lease(&deps, |_, writes| async move {
            writes.begin().unwrap().acknowledge();
            Err::<(), _>(TestError::Writer)
        }));
        assert_eq!(result, Err(TestError::Writer));
        assert_eq!(*deps.calls.lock().unwrap(), ["begin", "end"]);
    }

    #[test]
    fn unacknowledged_writer_error_retains_lease() {
        let deps = MockDependencies::default();
        let result = block_on(with_upload_lease(&deps, |_, writes| async move {
            let _uncertain = writes.begin().unwrap();
            Err::<(), _>(TestError::Writer)
        }));
        assert_eq!(result, Err(TestError::Writer));
        assert_eq!(*deps.calls.lock().unwrap(), ["begin"]);
    }

    #[test]
    fn release_failure_overrides_settled_writer_failure() {
        let deps = MockDependencies {
            fail_end: true,
            ..MockDependencies::default()
        };
        let result = block_on(with_upload_lease(&deps, |_, writes| async move {
            writes.begin().unwrap().acknowledge();
            Err::<(), _>(TestError::Writer)
        }));
        assert_eq!(result, Err(TestError::Release));
        assert_eq!(*deps.calls.lock().unwrap(), ["begin", "end"]);
    }

    #[test]
    fn cancelled_writer_retains_lease() {
        use std::task::{Context, Poll, Waker};
        let deps = MockDependencies::default();
        let retained = Arc::new(Mutex::new(None));
        let retained_in_writer = Arc::clone(&retained);
        let mut future = Box::pin(with_upload_lease(&deps, |_, writes| async move {
            *retained_in_writer.lock().unwrap() = Some(writes.clone());
            let _uncertain = writes.begin().unwrap();
            std::future::pending::<Result<(), TestError>>().await
        }));
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        assert!(matches!(future.as_mut().poll(&mut context), Poll::Pending));
        drop(future);
        assert_eq!(*deps.calls.lock().unwrap(), ["begin"]);
        assert!(retained.lock().unwrap().as_ref().unwrap().begin().is_err());
    }

    #[test]
    fn completion_closes_a_retained_tracker_clone() {
        let deps = MockDependencies::default();
        let retained = Arc::new(Mutex::new(None));
        let retained_in_writer = Arc::clone(&retained);
        let result = block_on(with_upload_lease(&deps, |_, writes| async move {
            *retained_in_writer.lock().unwrap() = Some(writes.clone());
            Ok::<_, TestError>(())
        }));
        assert_eq!(result, Ok(()));
        assert!(retained.lock().unwrap().as_ref().unwrap().begin().is_err());
    }

    #[test]
    fn delayed_cleanup_finishes_before_lease_release_and_future_is_send() {
        use std::{
            future::poll_fn,
            task::{Context, Poll, Waker},
        };

        let deps = MockDependencies::default();
        let ready = Arc::new(Mutex::new(false));
        let ready_for_writer = Arc::clone(&ready);
        let events = Arc::new(Mutex::new(Vec::new()));
        let events_for_writer = Arc::clone(&events);
        let future = with_upload_lease(&deps, move |_, writes| async move {
            events_for_writer.lock().unwrap().push("write-start");
            poll_fn(|context| {
                if *ready_for_writer.lock().unwrap() {
                    Poll::Ready(())
                } else {
                    context.waker().wake_by_ref();
                    Poll::Pending
                }
            })
            .await;
            events_for_writer.lock().unwrap().push("cleanup");
            writes.begin().unwrap().acknowledge();
            Ok::<_, TestError>(())
        });
        fn assert_send<T: Send>(_: &T) {}
        assert_send(&future);

        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        assert!(matches!(future.as_mut().poll(&mut context), Poll::Pending));
        assert_eq!(*deps.calls.lock().unwrap(), ["begin"]);
        *ready.lock().unwrap() = true;
        assert!(matches!(
            future.as_mut().poll(&mut context),
            Poll::Ready(Ok(()))
        ));
        assert_eq!(*events.lock().unwrap(), ["write-start", "cleanup"]);
        assert_eq!(*deps.calls.lock().unwrap(), ["begin", "end"]);
    }
}
