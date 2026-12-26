//! In the database-backed binary Supabase verifies the session. All business
//! requests use the scoped Rust repository, even when a connection fails.

mod direct {
    //! Optional, explicit Unix socket wiring. No owner URL, service key or
    //! fallback to another credential source on a partial configuration.
    use luminovia_db::invoice_repository::InvoiceRepository;
    use std::ffi::OsString;

    pub(super) enum Query {
        Portal(luminovia_db::invoice_repository::PortalRequest),
        Framework(luminovia_db::invoice_repository::FrameworkRequest),
        Overview(bool),
        Preparation(luminovia_db::invoice_repository::PreparationRequest),
        Exchange(luminovia_db::invoice_repository::ExchangeRequest),
        Pricing(luminovia_db::invoice_repository::PricingRequest),
        Work(luminovia_db::invoice_repository::WorkRequest),
        Delivery(luminovia_db::invoice_repository::DeliveryRequest),
        Training(luminovia_db::invoice_repository::TrainingRequest),
        AssignmentExport(luminovia_db::invoice_repository::AssignmentExport),
        Reconcile(luminovia_db::invoice_repository::ReconcileRequest),
        Settlement(luminovia_db::invoice_repository::SettlementRequest),
        Control(luminovia_db::invoice_repository::ControlRequest),
        Learning(luminovia_db::invoice_repository::LearningRequest),
        Analytics(luminovia_db::invoice_repository::AnalyticsRequest),
        Staff(luminovia_db::invoice_repository::StaffRequest),
        Forecast(luminovia_domain::forecast_wire::Forecast),
        Summary { inputs: bool },
        Commission(luminovia_db::invoice_repository::CommissionRequest),
        Earnings(luminovia_db::invoice_repository::EarningsRequest),
        Timeline(luminovia_db::invoice_repository::PaymentRequest),
        Records(Box<luminovia_db::invoice_repository::RecordRequest>),
    }

    pub(super) async fn connect(
        config: [Option<OsString>; 4],
        connections: u32,
    ) -> Result<InvoiceRepository, &'static str> {
        let options =
            luminovia_db::storage::options(config, "Invalid invoice database configuration")?;
        InvoiceRepository::connect(options, connections)
            .await
            .map_err(|_| "Could not initialize invoice database reader")
    }

    pub(super) async fn connect_writer(
        config: [Option<OsString>; 4],
        connections: u32,
    ) -> Result<InvoiceRepository, &'static str> {
        let options =
            luminovia_db::storage::options(config, "Invalid invoice database configuration")?;
        InvoiceRepository::connect_writer(options, connections)
            .await
            .map_err(|_| "Could not initialize invoice database writer")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[tokio::test]
        async fn partial_configuration_stops_startup() {
            for i in 0..4 {
                let mut config = [None, None, None, None];
                config[i] = Some("partial".into());
                assert!(connect(config, 8).await.is_err());
            }
        }
    }
}
mod mail_admin;
pub(crate) mod portal;
mod repository {
    //! Supabase authenticates the caller. Finance reads and commands execute
    //! through the session-scoped Rust repository.
    use luminovia_auth::account_auth;
    use reqwest::{
        Client, StatusCode, Url,
        header::{AUTHORIZATION, HeaderValue},
    };

    #[derive(Clone)]
    pub(crate) struct DashboardRepository {
        client: Client,
        endpoint: Url,
        key: HeaderValue,
    }

    impl DashboardRepository {
        // A bad or duplicate bearer must never be treated as an anonymous probe.
        pub(super) fn public_probe(&self, headers: &axum::http::HeaderMap) -> bool {
            let mut keys = headers.get_all("apikey").iter();
            if keys.next() != Some(&self.key) || keys.next().is_some() {
                return false;
            }
            let mut auth = headers.get_all(AUTHORIZATION).iter();
            let Some(token) = auth.next() else {
                return true;
            };
            auth.next().is_none()
                && token.as_bytes().strip_prefix(b"Bearer ") == Some(self.key.as_bytes())
        }
        pub(super) fn new(base: &str, key: &str) -> Option<Self> {
            Some(Self {
                endpoint: account_auth::endpoint(base)?,
                key: account_auth::publishable_key(key)?,
                client: account_auth::client()?,
            })
        }

        pub(super) async fn direct_session(
            &self,
            authorization: HeaderValue,
        ) -> Result<luminovia_db::invoice_repository::InvoiceSession, StatusCode> {
            account_auth::authenticate(
                &self.client,
                &self.endpoint,
                &self.key,
                authorization,
                false,
                false,
            )
            .await
            .map(|(session, _)| session)
        }

        pub(super) async fn logout(
            &self,
            authorization: HeaderValue,
            scope: &str,
        ) -> Result<StatusCode, StatusCode> {
            let mut url = account_auth::resource(&self.endpoint, "/auth/v1/logout");
            url.set_query(Some(&format!("scope={scope}")));
            let response = self
                .client
                .post(url)
                .header("apikey", self.key.clone())
                .header(AUTHORIZATION, authorization)
                .send()
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            Ok(response.status())
        }

        pub(super) async fn session_with_email(
            &self,
            authorization: HeaderValue,
        ) -> Result<
            (
                luminovia_db::invoice_repository::InvoiceSession,
                Option<String>,
            ),
            StatusCode,
        > {
            account_auth::authenticate(
                &self.client,
                &self.endpoint,
                &self.key,
                authorization,
                true,
                true,
            )
            .await
        }

        pub(super) async fn run(
            reader: &luminovia_db::invoice_repository::InvoiceRepository,
            session: luminovia_db::invoice_repository::InvoiceSession,
            query: super::direct::Query,
        ) -> Result<Vec<u8>, luminovia_db::invoice_repository::ReadError> {
            match query {
                super::direct::Query::Overview(all) => reader.overview(session, all).await,
                super::direct::Query::Timeline(args) => reader.timeline(session, args).await,
                super::direct::Query::Earnings(args) => reader.earnings(session, args).await,
                super::direct::Query::Commission(args) => reader.commission(session, args).await,
                super::direct::Query::Forecast(args) => reader.forecast(session, args).await,
                super::direct::Query::Preparation(args) => reader.preparation(session, args).await,
                super::direct::Query::Exchange(args) => reader.exchange(session, args).await,
                super::direct::Query::Portal(args) => args.execute(reader, session).await,
                super::direct::Query::Framework(args) => reader.framework(session, args).await,
                super::direct::Query::Pricing(args) => reader.pricing(session, args).await,
                super::direct::Query::Work(args) => reader.work(session, args).await,
                super::direct::Query::Delivery(args) => reader.delivery(session, args).await,
                super::direct::Query::Training(args) => reader.training(session, args).await,
                super::direct::Query::AssignmentExport(args) => {
                    reader.assignment_export(session, args).await
                }
                super::direct::Query::Reconcile(args) => reader.reconcile(session, args).await,
                super::direct::Query::Settlement(args) => reader.settlement(session, args).await,
                super::direct::Query::Control(args) => reader.control(session, args).await,
                super::direct::Query::Learning(args) => reader.learning(session, args).await,
                super::direct::Query::Analytics(args) => reader.analytics(session, args).await,
                super::direct::Query::Staff(args) => reader.staff(session, args).await,
                super::direct::Query::Summary { inputs } => {
                    reader.dashboard_summary(session, inputs).await
                }
                super::direct::Query::Records(request) => reader.records(session, *request).await,
            }
        }
        pub(super) fn status(error: luminovia_db::invoice_repository::ReadError) -> StatusCode {
            use luminovia_db::invoice_repository::ReadError;
            match error {
                ReadError::InvoiceNotReady | ReadError::InvoiceReviewRequired => {
                    StatusCode::BAD_REQUEST
                }
                ReadError::ActiveInvoice | ReadError::InvoiceNumberConflict => StatusCode::CONFLICT,
                ReadError::ExistingCourse => StatusCode::CONFLICT,
                ReadError::PasswordSetup => StatusCode::PRECONDITION_REQUIRED,
                ReadError::AuthenticatorRequired => StatusCode::PRECONDITION_FAILED,
                ReadError::Conflict
                | ReadError::AcademySeatLimit
                | ReadError::AcademyCourseUnpublished
                | ReadError::AcademyCourseCapacityReached => StatusCode::CONFLICT,
                ReadError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
                ReadError::FinancialReview => StatusCode::UNPROCESSABLE_ENTITY,
                ReadError::BadRequest => StatusCode::BAD_REQUEST,
                ReadError::Denied => StatusCode::FORBIDDEN,
                ReadError::Invalid => StatusCode::BAD_GATEWAY,
                ReadError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
                ReadError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            }
        }
    }
}
#[cfg(test)]
mod tests;

use std::{ffi::OsString, sync::Arc};
use tokio::sync::Semaphore;

use crate::server::{RequestId, api_error};
use axum::{
    Extension, Router,
    body::{Body, Bytes, HttpBody as _},
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::any,
};
use luminovia_domain::problem::ApiError;
use repository::DashboardRepository;

// Limit simultaneously buffered snapshots per router, including CPU work
// that may outlive a disconnected client.
const IN_FLIGHT: usize = 128;
const MAX_WAITING: usize = 128;
const SLOT_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

fn busy_error(code: &'static str, id: RequestId) -> Response {
    let mut response = api_error(StatusCode::SERVICE_UNAVAILABLE, code, id);
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    response
}

// Several panels can arrive together on navigation. Queue at most one more
// wave briefly before starting any work. Dropping the request releases its
// place and never replays a command or holds a database connection.
async fn request_slot_for(
    capacity: Arc<Semaphore>,
    wait: std::time::Duration,
) -> Option<tokio::sync::OwnedSemaphorePermit> {
    static WAITING: Semaphore = Semaphore::const_new(MAX_WAITING);
    if let Ok(permit) = capacity.clone().try_acquire_owned() {
        return Some(permit);
    }
    let _waiting = WAITING.try_acquire().ok()?;
    tokio::time::timeout(wait, capacity.acquire_owned())
        .await
        .ok()?
        .ok()
}

async fn request_slot(capacity: Arc<Semaphore>) -> Option<tokio::sync::OwnedSemaphorePermit> {
    request_slot_for(capacity, SLOT_WAIT).await
}
pub(crate) mod read_cache {
    use axum::body::Bytes;
    use luminovia_domain::{Assurance, InvoiceSession};
    use moka::future::Cache;
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        sync::{
            Arc, Mutex, Weak,
            atomic::{AtomicU64, Ordering},
        },
        time::Duration,
    };

    const PUBLIC_CACHE_TTL: Duration = Duration::from_secs(60);
    const PUBLIC_CACHE_CAPACITY: u64 = 64;
    const USER_CACHE_TTL: Duration = Duration::from_secs(3);
    const USER_CACHE_CAPACITY: u64 = 2048;
    const MAX_USER_EPOCHS: usize = 4096;
    const DOMAIN_COUNT: usize = 5;

    static ACTIVE_CACHE: Mutex<Option<Weak<ReadCache>>> = Mutex::new(None);

    pub(crate) fn register_active(cache: &Arc<ReadCache>) {
        *ACTIVE_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::downgrade(cache));
    }

    pub(crate) fn active_read_cache() -> Option<Arc<ReadCache>> {
        ACTIVE_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .and_then(Weak::upgrade)
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum CacheDomain {
        Courses = 0,
        Calendar = 1,
        Jobs = 2,
        Finance = 3,
        Portal = 4,
    }

    impl CacheDomain {
        pub(crate) const fn as_index(self) -> usize {
            self as usize
        }

        pub(crate) const fn notify_payload(self) -> &'static str {
            match self {
                Self::Courses => "domain:courses",
                Self::Calendar => "domain:calendar",
                Self::Jobs => "domain:jobs",
                Self::Finance => "domain:finance",
                Self::Portal => "domain:portal",
            }
        }

        fn parse_notify(payload: &str) -> Option<Self> {
            match payload {
                "domain:courses" => Some(Self::Courses),
                "domain:calendar" => Some(Self::Calendar),
                "domain:jobs" => Some(Self::Jobs),
                "domain:finance" => Some(Self::Finance),
                "domain:portal" => Some(Self::Portal),
                _ => None,
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    struct PublicCacheKey {
        public_epoch: u64,
        path: &'static str,
        body_sha256: [u8; 32],
    }

    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    struct UserCacheKey {
        user_id: String,
        assurance: u8,
        session_id: String,
        global_epoch: u64,
        domain_epoch: u64,
        user_epoch: u64,
        path: &'static str,
        body_sha256: [u8; 32],
    }

    pub(super) struct UserScope {
        user_id: String,
        assurance: u8,
        session_id: String,
    }

    impl UserScope {
        pub(super) fn from_session(session: &InvoiceSession) -> Self {
            Self {
                user_id: session.actor.to_string(),
                assurance: match session.assurance {
                    Assurance::Aal1 => 1,
                    Assurance::Aal2 => 2,
                },
                session_id: session.session_id.clone(),
            }
        }
    }

    pub(super) fn public_cache_path(path: &str) -> Option<&'static str> {
        match path {
            "/rest/v1/rpc/installation_capabilities" => {
                Some("/rest/v1/rpc/installation_capabilities")
            }
            "/rest/v1/rpc/academy_public_branding" => Some("/rest/v1/rpc/academy_public_branding"),
            "/rest/v1/rpc/academy_public_brand_links" => {
                Some("/rest/v1/rpc/academy_public_brand_links")
            }
            "/rest/v1/rpc/academy_public_logo" => Some("/rest/v1/rpc/academy_public_logo"),
            "/rest/v1/rpc/academy_pwa_icon" => Some("/rest/v1/rpc/academy_pwa_icon"),
            _ => None,
        }
    }

    pub(super) fn user_cache_path(path: &str) -> Option<&'static str> {
        match path {
            "/rest/v1/rpc/calendar_course_runs" => Some("/rest/v1/rpc/calendar_course_runs"),
            "/rest/v1/rpc/course_library" => Some("/rest/v1/rpc/course_library"),
            "/rest/v1/rpc/job_dashboard" => Some("/rest/v1/rpc/job_dashboard"),
            "/rest/v1/rpc/dashboard_financial_summary" => {
                Some("/rest/v1/rpc/dashboard_financial_summary")
            }
            "/rest/v1/rpc/portal_bootstrap" => Some("/rest/v1/rpc/portal_bootstrap"),
            _ => None,
        }
    }

    pub(super) fn domain_for_user_path(path: &str) -> CacheDomain {
        match path {
            "/rest/v1/rpc/course_library" => CacheDomain::Courses,
            "/rest/v1/rpc/calendar_course_runs" => CacheDomain::Calendar,
            "/rest/v1/rpc/job_dashboard" => CacheDomain::Jobs,
            "/rest/v1/rpc/dashboard_financial_summary" => CacheDomain::Finance,
            _ => CacheDomain::Portal,
        }
    }

    fn canonical_body_hash(body: &[u8]) -> [u8; 32] {
        let normalized = if body.iter().all(u8::is_ascii_whitespace) {
            b"{}".to_vec()
        } else if let Ok(value) = serde_json::from_slice::<serde_json::Value>(body)
            && let Ok(canonical) = serde_json::to_vec(&value)
        {
            canonical
        } else {
            body.to_vec()
        };
        Sha256::digest(normalized).into()
    }

    pub(crate) struct ReadCache {
        public: Cache<PublicCacheKey, Bytes>,
        user: Cache<UserCacheKey, Bytes>,
        public_epoch: AtomicU64,
        global_epoch: AtomicU64,
        domain_epochs: [AtomicU64; DOMAIN_COUNT],
        user_epoch_seq: AtomicU64,
        user_epochs: Mutex<HashMap<String, u64>>,
    }

    impl ReadCache {
        pub(crate) fn new() -> Self {
            Self {
                public: Cache::builder()
                    .max_capacity(PUBLIC_CACHE_CAPACITY)
                    .time_to_live(PUBLIC_CACHE_TTL)
                    .build(),
                user: Cache::builder()
                    .max_capacity(USER_CACHE_CAPACITY)
                    .time_to_live(USER_CACHE_TTL)
                    .build(),
                public_epoch: AtomicU64::new(0),
                global_epoch: AtomicU64::new(0),
                domain_epochs: [
                    AtomicU64::new(0),
                    AtomicU64::new(0),
                    AtomicU64::new(0),
                    AtomicU64::new(0),
                    AtomicU64::new(0),
                ],
                user_epoch_seq: AtomicU64::new(0),
                user_epochs: Mutex::new(HashMap::new()),
            }
        }

        pub(crate) fn invalidate_public(&self) {
            self.public_epoch.fetch_add(1, Ordering::AcqRel);
            self.public.invalidate_all();
        }

        pub(crate) fn invalidate_all(&self) {
            self.global_epoch.fetch_add(1, Ordering::AcqRel);
            self.user.invalidate_all();
        }

        pub(crate) fn invalidate_domain(&self, domain: CacheDomain) {
            self.domain_epochs[domain.as_index()].fetch_add(1, Ordering::AcqRel);
        }

        pub(crate) fn invalidate_user(&self, user_id: &str) {
            let next = self.user_epoch_seq.fetch_add(1, Ordering::AcqRel) + 1;
            let mut epochs = self
                .user_epochs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if epochs.len() >= MAX_USER_EPOCHS && !epochs.contains_key(user_id) {
                epochs.clear();
                drop(epochs);
                self.invalidate_all();
                return;
            }
            epochs.insert(user_id.to_owned(), next);
        }

        pub(crate) fn handle_notify(&self, payload: &str) {
            if let Some(domain) = CacheDomain::parse_notify(payload) {
                self.invalidate_domain(domain);
                return;
            }
            match payload {
                "all" | "global" => self.invalidate_all(),
                "public" => self.invalidate_public(),
                _ => {
                    if let Some(raw) = payload.strip_prefix("user:")
                        && let Ok(uuid) = luminovia_domain::identifiers::uuid_lower(raw)
                    {
                        self.invalidate_user(&uuid);
                    }
                }
            }
        }

        pub(super) async fn get_or_load_public<E, F, Fut>(
            &self,
            path: &'static str,
            body: &[u8],
            loader: F,
        ) -> Result<Bytes, Arc<E>>
        where
            E: Send + Sync + 'static,
            F: FnOnce() -> Fut,
            Fut: std::future::Future<Output = Result<Bytes, E>>,
        {
            let key = PublicCacheKey {
                public_epoch: self.public_epoch.load(Ordering::Acquire),
                path,
                body_sha256: canonical_body_hash(body),
            };
            self.public.try_get_with(key, loader()).await
        }

        pub(super) async fn get_or_load_user<E, F, Fut>(
            &self,
            scope: &UserScope,
            path: &'static str,
            body: &[u8],
            loader: F,
        ) -> Result<Bytes, Arc<E>>
        where
            E: Send + Sync + 'static,
            F: FnOnce() -> Fut,
            Fut: std::future::Future<Output = Result<Bytes, E>>,
        {
            let domain = domain_for_user_path(path);
            let user_epoch = self
                .user_epochs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&scope.user_id)
                .copied()
                .unwrap_or(0);
            let key = UserCacheKey {
                user_id: scope.user_id.clone(),
                assurance: scope.assurance,
                session_id: scope.session_id.clone(),
                global_epoch: self.global_epoch.load(Ordering::Acquire),
                domain_epoch: self.domain_epochs[domain.as_index()].load(Ordering::Acquire),
                user_epoch,
                path,
                body_sha256: canonical_body_hash(body),
            };
            self.user.try_get_with(key, loader()).await
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::atomic::AtomicUsize;

        fn test_scope(uid: &str, assurance: Assurance, sid: &str) -> UserScope {
            let session = InvoiceSession {
                actor: luminovia_domain::identifiers::UserId::from_bytes(
                    luminovia_domain::identifiers::parse_uuid_bytes(uid).unwrap(),
                ),
                session_id: sid.to_owned(),
                assurance,
            };
            UserScope::from_session(&session)
        }

        #[tokio::test]
        async fn single_flight_coalesces_concurrent_reads_and_invalidation_clears_immediately() {
            let cache = Arc::new(ReadCache::new());
            let loads = Arc::new(AtomicUsize::new(0));
            let scope = Arc::new(test_scope(
                "00000000-0000-4000-8000-000000000001",
                Assurance::Aal2,
                "sess-1",
            ));

            let mut tasks = Vec::with_capacity(30);
            for _ in 0..30 {
                let cache = Arc::clone(&cache);
                let loads = Arc::clone(&loads);
                let scope = Arc::clone(&scope);
                tasks.push(tokio::spawn(async move {
                    cache
                        .get_or_load_user(
                            &scope,
                            "/rest/v1/rpc/course_library",
                            br#"{"b":2,"a":1}"#,
                            || async move {
                                let n = loads.fetch_add(1, Ordering::SeqCst) + 1;
                                tokio::time::sleep(Duration::from_millis(40)).await;
                                Ok::<_, &'static str>(Bytes::from(format!("v{n}")))
                            },
                        )
                        .await
                        .unwrap()
                }));
            }
            for task in tasks {
                assert_eq!(task.await.unwrap(), Bytes::from_static(b"v1"));
            }
            assert_eq!(loads.load(Ordering::SeqCst), 1);

            // Canonical JSON key ordering hits the cached entry without reloading.
            let hit = cache
                .get_or_load_user(
                    &scope,
                    "/rest/v1/rpc/course_library",
                    br#"{ "a": 1, "b": 2 }"#,
                    || async {
                        loads.fetch_add(1, Ordering::SeqCst);
                        Ok::<_, &'static str>(Bytes::from_static(b"unexpected"))
                    },
                )
                .await
                .unwrap();
            assert_eq!(hit, Bytes::from_static(b"v1"));
            assert_eq!(loads.load(Ordering::SeqCst), 1);

            // Different assurance level must not share the cached value.
            let aal1 = test_scope(
                "00000000-0000-4000-8000-000000000001",
                Assurance::Aal1,
                "sess-1",
            );
            let miss_aal1 = cache
                .get_or_load_user(
                    &aal1,
                    "/rest/v1/rpc/course_library",
                    br#"{"a":1,"b":2}"#,
                    || async {
                        let n = loads.fetch_add(1, Ordering::SeqCst) + 1;
                        Ok::<_, &'static str>(Bytes::from(format!("v{n}")))
                    },
                )
                .await
                .unwrap();
            assert_eq!(miss_aal1, Bytes::from_static(b"v2"));

            // Synchronous user invalidation clears cached value immediately.
            cache.invalidate_user("00000000-0000-4000-8000-000000000001");
            let after_user_inv = cache
                .get_or_load_user(
                    &scope,
                    "/rest/v1/rpc/course_library",
                    br#"{"a":1,"b":2}"#,
                    || async {
                        let n = loads.fetch_add(1, Ordering::SeqCst) + 1;
                        Ok::<_, &'static str>(Bytes::from(format!("v{n}")))
                    },
                )
                .await
                .unwrap();
            assert_eq!(after_user_inv, Bytes::from_static(b"v3"));

            // Global invalidation clears immediately.
            cache.invalidate_all();
            let after_all_inv = cache
                .get_or_load_user(
                    &scope,
                    "/rest/v1/rpc/course_library",
                    br#"{"a":1,"b":2}"#,
                    || async {
                        let n = loads.fetch_add(1, Ordering::SeqCst) + 1;
                        Ok::<_, &'static str>(Bytes::from(format!("v{n}")))
                    },
                )
                .await
                .unwrap();
            assert_eq!(after_all_inv, Bytes::from_static(b"v4"));

            // Public cache never caches errors and clears immediately on invalidate_public.
            let pub_loads = Arc::new(AtomicUsize::new(0));
            let first_err = cache
                .get_or_load_public("/rest/v1/rpc/installation_capabilities", b"", || {
                    let pub_loads = Arc::clone(&pub_loads);
                    async move {
                        pub_loads.fetch_add(1, Ordering::SeqCst);
                        Err::<Bytes, &'static str>("boom")
                    }
                })
                .await;
            assert!(first_err.is_err());
            let first_ok = cache
                .get_or_load_public("/rest/v1/rpc/installation_capabilities", b"{}", || {
                    let pub_loads = Arc::clone(&pub_loads);
                    async move {
                        let n = pub_loads.fetch_add(1, Ordering::SeqCst) + 1;
                        Ok::<_, &'static str>(Bytes::from(format!("p{n}")))
                    }
                })
                .await
                .unwrap();
            assert_eq!(first_ok, Bytes::from_static(b"p2"));
            let cached_ok = cache
                .get_or_load_public("/rest/v1/rpc/installation_capabilities", b"", || {
                    let pub_loads = Arc::clone(&pub_loads);
                    async move {
                        let n = pub_loads.fetch_add(1, Ordering::SeqCst) + 1;
                        Ok::<_, &'static str>(Bytes::from(format!("p{n}")))
                    }
                })
                .await
                .unwrap();
            assert_eq!(cached_ok, Bytes::from_static(b"p2"));
            cache.handle_notify("public");
            let reloaded_ok = cache
                .get_or_load_public("/rest/v1/rpc/installation_capabilities", b"{}", || {
                    let pub_loads = Arc::clone(&pub_loads);
                    async move {
                        let n = pub_loads.fetch_add(1, Ordering::SeqCst) + 1;
                        Ok::<_, &'static str>(Bytes::from(format!("p{n}")))
                    }
                })
                .await
                .unwrap();
            assert_eq!(reloaded_ok, Bytes::from_static(b"p3"));
            assert_eq!(pub_loads.load(Ordering::SeqCst), 3);
        }

        #[test]
        fn canonical_body_hash_normalizes_empty_and_json_key_order() {
            assert_eq!(canonical_body_hash(b""), canonical_body_hash(b"{}"));
            assert_eq!(canonical_body_hash(b"  \n\t "), canonical_body_hash(b"{}"));
            assert_eq!(
                canonical_body_hash(br#"{"b":2,"a":{"y":1,"x":0}}"#),
                canonical_body_hash(br#"{ "a": { "x": 0, "y": 1 }, "b": 2 }"#)
            );
            assert_ne!(
                canonical_body_hash(br#"{"a":1}"#),
                canonical_body_hash(br#"{"a":2}"#)
            );
        }

        #[tokio::test]
        async fn domain_epoch_invalidation_preserves_unrelated_domains() {
            let cache = ReadCache::new();
            let scope = test_scope(
                "00000000-0000-4000-8000-000000000009",
                Assurance::Aal2,
                "sess-domain",
            );
            let course_loads = AtomicUsize::new(0);
            let finance_loads = AtomicUsize::new(0);

            let c1 = cache
                .get_or_load_user(&scope, "/rest/v1/rpc/course_library", b"{}", || async {
                    Ok::<_, &'static str>(Bytes::from(format!(
                        "c{}",
                        course_loads.fetch_add(1, Ordering::SeqCst) + 1
                    )))
                })
                .await
                .unwrap();
            let f1 = cache
                .get_or_load_user(
                    &scope,
                    "/rest/v1/rpc/dashboard_financial_summary",
                    b"{}",
                    || async {
                        Ok::<_, &'static str>(Bytes::from(format!(
                            "f{}",
                            finance_loads.fetch_add(1, Ordering::SeqCst) + 1
                        )))
                    },
                )
                .await
                .unwrap();
            assert_eq!(c1, Bytes::from_static(b"c1"));
            assert_eq!(f1, Bytes::from_static(b"f1"));

            cache.handle_notify("domain:courses");

            let c2 = cache
                .get_or_load_user(&scope, "/rest/v1/rpc/course_library", b"{}", || async {
                    Ok::<_, &'static str>(Bytes::from(format!(
                        "c{}",
                        course_loads.fetch_add(1, Ordering::SeqCst) + 1
                    )))
                })
                .await
                .unwrap();
            let f2 = cache
                .get_or_load_user(
                    &scope,
                    "/rest/v1/rpc/dashboard_financial_summary",
                    b"{}",
                    || async {
                        Ok::<_, &'static str>(Bytes::from(format!(
                            "f{}",
                            finance_loads.fetch_add(1, Ordering::SeqCst) + 1
                        )))
                    },
                )
                .await
                .unwrap();
            assert_eq!(c2, Bytes::from_static(b"c2"));
            assert_eq!(f2, Bytes::from_static(b"f1"));
            assert_eq!(course_loads.load(Ordering::SeqCst), 2);
            assert_eq!(finance_loads.load(Ordering::SeqCst), 1);
        }
    }
}

use luminovia_db::invoice_repository::routes::*;
use luminovia_db::invoice_repository::{
    CATALOGUE_ROUTES, EDITOR_ROUTES, EXCHANGE_ROUTES, ExchangeRequest, FRAMEWORK_ROUTES,
    FrameworkRequest, IMPORT_ROUTES, PRICING_ROUTES, PortalRequest, PricingRequest, WORK_ROUTES,
    WorkRequest,
};
pub(crate) async fn configured_routes(
    base: Option<OsString>,
    key: Option<OsString>,
) -> Result<
    (
        Router,
        Option<luminovia_db::invoice_repository::InvoiceRepository>,
        Arc<read_cache::ReadCache>,
        Option<DashboardRepository>,
    ),
    &'static str,
> {
    if !luminovia_db::portal_route::valid_contract() {
        return Err("invalid portal route contract");
    }
    let read_cache = Arc::new(read_cache::ReadCache::new());
    read_cache::register_active(&read_cache);
    let enabled = base.is_some() && key.is_some();
    let (router, dashboard) = routes_with_cache_and_repo(base, key, Arc::clone(&read_cache))?;
    let names = [
        "LUMINOVIA_INVOICE_DB_SOCKET",
        "LUMINOVIA_INVOICE_DB_DATABASE",
        "LUMINOVIA_INVOICE_DB_LOGIN",
        "LUMINOVIA_INVOICE_DB_PASSWORD_FILE",
    ];
    let config = names.map(std::env::var_os);
    let command = [
        "LUMINOVIA_COMMAND_DB_LOGIN",
        "LUMINOVIA_COMMAND_DB_PASSWORD_FILE",
    ]
    .map(std::env::var_os);
    if command.iter().any(Option::is_some)
        && (command.iter().any(Option::is_none)
            || config.iter().any(Option::is_none)
            || config[2] == command[0])
    {
        return Err("Commands require a separate login and complete reader configuration");
    }
    let keys = ["LUMINOVIA_CHAT_DB_LOGIN", "LUMINOVIA_CHAT_DB_PASSWORD_FILE"].map(std::env::var_os);
    if keys.iter().any(Option::is_some)
        && (keys.iter().any(Option::is_none)
            || config.iter().any(Option::is_none)
            || config[2] == keys[0]
            || command[0] == keys[0])
    {
        return Err("Chat keys require a separate login and complete reader configuration");
    }
    let review = [
        "LUMINOVIA_DELETION_DB_LOGIN",
        "LUMINOVIA_DELETION_DB_PASSWORD_FILE",
    ]
    .map(std::env::var_os);
    if review.iter().any(Option::is_some)
        && (review.iter().any(Option::is_none)
            || config.iter().any(Option::is_none)
            || [&config[2], &keys[0], &command[0]].contains(&&review[0]))
    {
        return Err("Review requires its own login and complete reader configuration");
    }
    let xapi = ["LUMINOVIA_XAPI_DB_LOGIN", "LUMINOVIA_XAPI_DB_PASSWORD_FILE"].map(std::env::var_os);
    if xapi.iter().any(Option::is_some)
        && (xapi.iter().any(Option::is_none)
            || config.iter().any(Option::is_none)
            || [&config[2], &keys[0], &command[0], &review[0]].contains(&&xapi[0]))
    {
        return Err("xAPI requires a dedicated identity login and complete reader configuration");
    }
    let summary = std::env::var_os("LUMINOVIA_DASHBOARD_SQLX");
    if let Some(value) = summary.as_ref()
        && (value != "1" || config.iter().any(Option::is_none))
    {
        return Err("Direct dashboard requires value 1 and complete invoice database settings");
    }
    if config.iter().all(Option::is_none) {
        if enabled {
            return Err("The native backend requires dedicated invoice database settings");
        }
        return Ok((router, None, read_cache, dashboard));
    }
    if !enabled {
        return Err("Invoice database requires finance authentication");
    }
    let mut repository = direct::connect(config.clone(), 16).await?;
    if let [Some(login), Some(secret)] = xapi {
        let [socket, db, _, _] = config.clone();
        let options = luminovia_db::storage::options(
            [socket, db, Some(login), Some(secret)],
            "Invalid xAPI identity configuration",
        )?
        .statement_cache_capacity(128);
        repository = repository
            .with_xapi_key(options)
            .await
            .map_err(|_| "Could not initialize xAPI identity storage")?;
    }
    if let [Some(login), Some(secret)] = review {
        let [socket, db, _, _] = config.clone();
        let options = luminovia_db::storage::options(
            [socket, db, Some(login), Some(secret)],
            "Invalid dependency review configuration",
        )?
        .statement_cache_capacity(128);
        repository = repository
            .with_deletion(options)
            .await
            .map_err(|_| "Could not initialize dependency review")?;
    }
    if let [Some(login), Some(secret)] = keys {
        let [socket, db, _, _] = config.clone();
        let options = luminovia_db::storage::options(
            [socket, db, Some(login), Some(secret)],
            "Invalid content key configuration",
        )?
        .statement_cache_capacity(128);
        repository = repository
            .with_chat_keys(options)
            .await
            .map_err(|_| "Could not initialize content key storage")?;
    }
    if let [Some(login), Some(secret)] = command {
        let [socket, db, _, _] = config;
        repository = repository.with_commands(
            direct::connect_writer([socket, db, Some(login), Some(secret)], 4).await?,
        );
    }
    Ok((
        router.layer(Extension(repository.clone())),
        Some(repository),
        read_cache,
        dashboard,
    ))
}

#[cfg(test)]
pub(super) fn routes(
    base: Option<OsString>,
    key: Option<OsString>,
) -> Result<Router, &'static str> {
    routes_with_cache_and_repo(base, key, Arc::new(read_cache::ReadCache::new()))
        .map(|(router, _)| router)
}

fn routes_with_cache_and_repo(
    base: Option<OsString>,
    key: Option<OsString>,
    read_cache: Arc<read_cache::ReadCache>,
) -> Result<(Router, Option<DashboardRepository>), &'static str> {
    let invalid = "Invalid finance Supabase URL or publishable key";
    match (base, key) {
        (None, None) => Ok((Router::new(), None)),
        (Some(base), Some(key)) => {
            let repository = DashboardRepository::new(
                base.to_str().ok_or(invalid)?,
                key.to_str().ok_or(invalid)?,
            )
            .ok_or(invalid)?;
            let router = all().iter().fold(Router::new(), |router, &path| {
                router.route(path, any(summary))
            });
            let router =
                mail_admin::configure(router, base.to_str().ok_or(invalid)?, repository.clone())?;
            Ok((
                router
                    .route("/functions/v1/files", axum::routing::get(academy_asset))
                    .route(
                        "/functions/v1/accounts/v1/sessions/current",
                        axum::routing::delete(logout_current_session),
                    )
                    .layer(Extension(read_cache))
                    .with_state((repository.clone(), Arc::new(Semaphore::new(IN_FLIGHT)))),
                Some(repository),
            ))
        }
        _ => Err(invalid),
    }
}

// Verify only transport syntax here. Supabase authorizes this exact caller
// on every request. No client-supplied identity or role is interpreted locally.
fn bearer(headers: &HeaderMap) -> Option<HeaderValue> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let mut value = values.next()?.clone();
    let (scheme, token) = value.to_str().ok()?.split_once(' ')?;
    if values.next().is_some()
        || !scheme.eq_ignore_ascii_case("bearer")
        || token.is_empty()
        || token.len() > 8192
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
    {
        return None;
    }
    value.set_sensitive(true);
    Some(value)
}

pub(crate) fn has_valid_bearer(headers: &HeaderMap) -> bool {
    bearer(headers).is_some()
}

fn rpc_failure(status: StatusCode, code: &str, message: &str, id: RequestId) -> Response {
    ApiError::rpc(status, code, message)
        .with_request_id(id.0)
        .into_response()
}
fn no_content(path: &str) -> bool {
    matches!(
        path.strip_prefix("/rest/v1/rpc/"),
        Some(
            "rename_document"
                | "save_profile_details"
                | "edit_resource_comment"
                | "moderate_resource_comment"
                | "manage_wiki_course_template"
                | "manage_wiki_attachment"
                | "resolve_participant_chat_origin"
                | "set_chat_topic_message_pin"
        )
    )
}
fn operation_failure(
    path: &str,
    error: luminovia_db::invoice_repository::ReadError,
    id: RequestId,
) -> Response {
    use luminovia_db::invoice_repository::ReadError as E;
    let name = path.strip_prefix("/rest/v1/rpc/").unwrap_or("");
    let status = DashboardRepository::status(error);
    let (code, message) = match (error, name) {
        (E::AcademyCourseUnpublished, _) => {
            return ApiError::rpc(
                status,
                "PT409",
                "Publish the course before enrolling participants",
            )
            .with_details("academy_course_unpublished")
            .with_request_id(id.0)
            .into_response();
        }
        (E::AcademyCourseCapacityReached, _) => {
            return ApiError::rpc(status, "PT409", "Course capacity reached")
                .with_details("academy_course_capacity_reached")
                .with_request_id(id.0)
                .into_response();
        }
        (E::AcademySeatLimit, _) => {
            return ApiError::rpc(status, "PT409", "Academy seat limit reached")
                .with_details("academy_seat_limit")
                .with_request_id(id.0)
                .into_response();
        }
        (E::Conflict, "platform_json_plan") => ("PT409", "Plan changed. Reload before saving."),
        (E::BadRequest, "platform_json_plan" | "own_qualification_passport") => {
            ("22023", "Invalid request")
        }
        (E::TooLarge, "course_xapi_statements" | "own_qualification_passport") => {
            ("54000", "Request exceeds the allowed size")
        }
        (E::TooLarge, "accounting_settlement_journal" | "accounting_settlement_with_expenses") => {
            return rpc_failure(
                StatusCode::PAYLOAD_TOO_LARGE,
                "PT413",
                "Request exceeds the allowed size",
                id,
            );
        }
        (
            E::TooLarge,
            "course_assignment_action" | "course_peer_feedback_action" | "unified_search",
        ) => {
            return rpc_failure(
                StatusCode::BAD_REQUEST,
                "54000",
                "Request exceeds the allowed size",
                id,
            );
        }
        (E::InvoiceReviewRequired, _) => ("22023", "invoice_review_required"),
        (E::InvoiceNotReady, _) => ("22023", "invoice_not_ready"),
        (E::InvoiceNumberConflict, _) => ("23505", "invoices_user_id_number_key"),
        (E::ActiveInvoice, _) => ("23505", "one_active_invoice_per_claim"),
        (E::ExistingCourse, _) => ("PT409", "course_json_existing_match"),
        (E::PasswordSetup, _) => ("PT428", "Personal password setup required"),
        (E::AuthenticatorRequired, _) => ("PT412", "Authenticator verification required"),
        (E::Denied, _) => ("42501", "Access denied"),
        (E::Conflict, "reserve_academy_account" | "academy_reserve_invitation_delivery_retry") => {
            ("PT409", "Account reservation changed")
        }
        (
            E::Conflict,
            "reserve_account_creation"
            | "reserve_company_participant_invitation"
            | "reserve_class_participant_invitation"
            | "reserve_participant_account_creation"
            | "reserve_invitation"
            | "reserve_account_invitation"
            | "reserve_invitation_delivery_retry",
        ) => ("40001", "Account reservation changed"),
        (E::RateLimited, "add_resource_comment" | "reserve_account_creation") => {
            ("54000", "Request rate limit reached")
        }
        (E::RateLimited, _) => ("PT429", "Request limit reached"),
        (
            E::Conflict,
            "edit_resource_comment" | "moderate_resource_comment" | "withdraw_resource_comment",
        ) => ("40001", "Comment changed"),
        (E::Conflict, "company_import_course_json" | "company_import_course_json_batch_item") => (
            "PT409",
            "Course exchange request changed or is no longer available",
        ),
        (E::Conflict, "course_creator_draft_action") => ("40001", "Course draft changed"),
        (E::Conflict, "training_offer_creator_draft_action") => {
            ("40001", "Training offer draft changed")
        }
        (
            E::Conflict,
            "course_assignment_action"
            | "course_peer_feedback_action"
            | "review_company_invoice_intake"
            | "lecturer_expense_action"
            | "approve_invoice_exception"
            | "revoke_invoice_exception"
            | "approve_invoice_series_entry"
            | "revoke_invoice_series_entry"
            | "propose_invoice_series_correction"
            | "withdraw_invoice_series_correction"
            | "acknowledge_invoice_series_correction"
            | "dispute_invoice_series_correction"
            | "record_invoice_series_repayment"
            | "void_invoice_series_repayment"
            | "review_invoice"
            | "record_invoice_payment"
            | "void_invoice_payment"
            | "register_customer_invoice"
            | "register_customer_credit_note"
            | "apply_customer_invoice_credit_note"
            | "reverse_customer_invoice_credit_note"
            | "record_customer_invoice_payment"
            | "reverse_customer_invoice_payment"
            | "record_customer_invoice_refund"
            | "reverse_customer_invoice_refund"
            | "apply_job_direct_edit"
            | "save_internal_course_prices"
            | "set_company_lecturer_block",
        ) => ("PT409", "Record changed. Reload before saving."),
        (E::Conflict, _) if CATALOGUE_ROUTES.contains(&path) || name.starts_with("submit_") => {
            ("PT409", "Record changed. Reload before saving.")
        }
        (E::FinancialReview, "report_assignment_sick_day") => {
            return rpc_failure(
                StatusCode::BAD_REQUEST,
                "22023",
                "emergency_financial_review_required",
                id,
            );
        }
        (E::Conflict, _) => return api_error(status, "revision_conflict", id),
        (E::BadRequest, _) => return api_error(status, "invalid_arguments", id),
        (E::TooLarge, _) => return api_error(status, "body_too_large", id),
        _ => return api_error(status, "finance_unavailable", id),
    };
    rpc_failure(status, code, message, id)
}
// These three endpoints share the finance error contract. Their wire
// formats differ, but all requests go through the same authenticated reader.
fn finance_query(path: &str, body: &[u8]) -> Option<direct::Query> {
    match path {
        FORECAST => {
            luminovia_domain::forecast_wire::Forecast::parse(body).map(direct::Query::Forecast)
        }
        OVERVIEW => {
            #[derive(Default, serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                p_all: Option<bool>,
            }
            let args = if body.is_empty() {
                Args::default()
            } else {
                serde_json::from_slice::<Args>(body).ok()?
            };
            Some(direct::Query::Overview(args.p_all.unwrap_or_default()))
        }
        ROUTE => {
            #[derive(serde::Deserialize, Default)]
            #[serde(rename_all = "lowercase")]
            enum Projection {
                #[default]
                #[serde(skip)]
                Totals,
                Inputs,
            }
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                #[serde(default)]
                p_projection: Projection,
            }
            let inputs = if body.is_empty() {
                false
            } else {
                if body.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{') {
                    return None;
                }
                matches!(
                    serde_json::from_slice::<Args>(body).ok()?.p_projection,
                    Projection::Inputs
                )
            };
            Some(direct::Query::Summary { inputs })
        }
        _ => None,
    }
}

/// The ingress admits public PWA reads here. Never forward a bearer token
/// or fall through to a private document operation, even for malformed queries.
async fn academy_asset(
    State((_, capacity)): State<(DashboardRepository, Arc<Semaphore>)>,
    reader: Option<Extension<luminovia_db::invoice_repository::InvoiceRepository>>,
    uri: Uri,
) -> Response {
    let headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    let Some(query) = uri.query() else {
        return (StatusCode::NOT_FOUND, headers).into_response();
    };
    let (Some(Extension(reader)), Ok(_permit)) = (reader, capacity.try_acquire_owned()) else {
        return (StatusCode::SERVICE_UNAVAILABLE, headers).into_response();
    };
    // Axum automatically suppresses the GET response body on HEAD.
    match reader.public_academy_asset(query).await {
        Ok(Some((mime, bytes))) => (headers, [(header::CONTENT_TYPE, mime)], bytes).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, headers).into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, headers).into_response(),
    }
}

fn parse_logout_scope(query: Option<&str>) -> Option<&'static str> {
    let query = query.unwrap_or_default();
    if query.is_empty() {
        return Some("global");
    }
    if query.len() > 64 {
        return None;
    }
    let mut scope = None;
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        if key != "scope" || scope.is_some() {
            return None;
        }
        scope = Some(match value.as_ref() {
            "local" => "local",
            "others" => "others",
            "global" => "global",
            _ => return None,
        });
    }
    scope
}

async fn logout_current_session(
    State((repository, capacity)): State<(DashboardRepository, Arc<Semaphore>)>,
    Extension(id): Extension<RequestId>,
    Extension(read_cache): Extension<Arc<read_cache::ReadCache>>,
    direct_reader: Option<Extension<luminovia_db::invoice_repository::InvoiceRepository>>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let Some(scope) = parse_logout_scope(uri.query()) else {
        return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
    };
    let Some(authorization) = bearer(&headers).filter(|value| {
        value
            .as_bytes()
            .get(7..)
            .is_some_and(|rest| !rest.starts_with(b"lvp_"))
    }) else {
        return api_error(StatusCode::UNAUTHORIZED, "authentication_required", id);
    };
    let Some(_permit) = request_slot(capacity).await else {
        return busy_error("finance_busy", id);
    };
    let session = match repository.direct_session(authorization.clone()).await {
        Ok(session) => session,
        Err(status) => return api_error(status, "authentication_required", id),
    };
    let upstream = repository.logout(authorization, scope).await;
    let uid = session.actor.to_string();
    let sid = session.session_id.as_str();
    let reader = direct_reader.as_ref().map(|Extension(r)| r);
    match scope {
        "local" => {
            luminovia_auth::account_auth::revoke_session(&uid, sid).await;
            read_cache.invalidate_user(&uid);
            if let Some(reader) = reader {
                let _ = reader
                    .emit_auth_revoke(&format!("session:{uid}:{sid}"))
                    .await;
            }
        }
        "others" => {
            luminovia_auth::account_auth::invalidate_user(&uid).await;
            read_cache.invalidate_user(&uid);
            if let Some(reader) = reader {
                let _ = reader.emit_auth_revoke(&format!("invalidate:{uid}")).await;
            }
        }
        _ => {
            luminovia_auth::account_auth::revoke_session(&uid, sid).await;
            luminovia_auth::account_auth::invalidate_user(&uid).await;
            read_cache.invalidate_user(&uid);
            if let Some(reader) = reader {
                let _ = reader
                    .emit_auth_revoke(&format!("session:{uid}:{sid}"))
                    .await;
                let _ = reader.emit_auth_revoke(&format!("invalidate:{uid}")).await;
            }
        }
    }
    match upstream {
        Ok(status) if matches!(status.as_u16(), 200..=299 | 401 | 403) => {
            StatusCode::NO_CONTENT.into_response()
        }
        _ => api_error(StatusCode::SERVICE_UNAVAILABLE, "logout_unavailable", id),
    }
}

enum RpcBody {
    Ready(Bytes),
    Pending(Body),
}

async fn read_rpc_body(body: RpcBody, limit: usize) -> Result<Bytes, (StatusCode, &'static str)> {
    let body = match body {
        RpcBody::Ready(bytes) => return Ok(bytes),
        RpcBody::Pending(body) => body,
    };
    if body.size_hint().lower() > limit as u64 {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "body_too_large"));
    }
    axum::body::to_bytes(body, limit).await.map_err(|error| {
        if std::error::Error::source(&error)
            .is_some_and(|source| source.is::<http_body_util::LengthLimitError>())
        {
            (StatusCode::PAYLOAD_TOO_LARGE, "body_too_large")
        } else {
            (StatusCode::BAD_REQUEST, "invalid_body")
        }
    })
}

fn public_error_response(
    error: luminovia_db::invoice_repository::ReadError,
    id: RequestId,
) -> Response {
    use luminovia_db::invoice_repository::ReadError as E;
    match error {
        E::BadRequest => api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id),
        E::TooLarge => api_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", id),
        E::Denied => api_error(StatusCode::FORBIDDEN, "forbidden", id),
        _ => api_error(StatusCode::SERVICE_UNAVAILABLE, "portal_unavailable", id),
    }
}

fn direct_read_error_slug(status: StatusCode) -> &'static str {
    match status {
        StatusCode::UNAUTHORIZED => "authentication_required",
        StatusCode::FORBIDDEN => "forbidden",
        StatusCode::BAD_REQUEST => "invalid_arguments",
        StatusCode::CONFLICT => "revision_conflict",
        StatusCode::PRECONDITION_FAILED => "authenticator_required",
        StatusCode::PAYLOAD_TOO_LARGE => "body_too_large",
        StatusCode::UNPROCESSABLE_ENTITY => "unprocessable_entity",
        StatusCode::PRECONDITION_REQUIRED => "password_setup_required",
        StatusCode::TOO_MANY_REQUESTS => "rate_limited",
        _ => "finance_unavailable",
    }
}

async fn summary(
    State((repository, capacity)): State<(DashboardRepository, Arc<Semaphore>)>,
    Extension(id): Extension<RequestId>,
    Extension(read_cache): Extension<Arc<read_cache::ReadCache>>,
    direct_reader: Option<Extension<luminovia_db::invoice_repository::InvoiceRepository>>,
    request: axum::extract::Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let method = parts.method;
    let uri = parts.uri;
    let headers = parts.headers;
    let is_portal_forwarded = parts
        .extensions
        .get::<crate::server::PortalApiRequest>()
        .is_some();
    let requires_reader =
        PortalRequest::contains(uri.path()) || fixed_routes().any(|&p| p == uri.path());
    let Some(Extension(reader)) = direct_reader.as_ref() else {
        return api_error(StatusCode::NOT_FOUND, "not_found", id);
    };
    let body_is_empty = body.is_end_stream();
    let mail_read = requires_reader
        && uri.path() == "/rest/v1/rpc/mail_delivery_failures"
        && method == Method::GET
        && body_is_empty
        && uri.query().is_none();
    let brand = matches!(
        uri.path(),
        "/rest/v1/rpc/academy_public_brand_links"
            | "/rest/v1/rpc/academy_public_branding"
            | "/rest/v1/rpc/academy_public_logo"
            | "/rest/v1/rpc/academy_pwa_icon"
    );
    let pwa = matches!(
        uri.path(),
        "/rest/v1/rpc/academy_pwa_manifest" | "/rest/v1/rpc/read_academy_pwa_icon"
    );
    let bootstrap = brand
        || pwa
        || matches!(
            uri.path(),
            "/rest/v1/rpc/installation_capabilities"
                | "/rest/v1/rpc/portal_access"
                | "/rest/v1/rpc/get_my_permissions"
                | "/rest/v1/rpc/portal_bootstrap"
        );
    let probe_read = bootstrap
        && matches!(method, Method::GET | Method::HEAD)
        && body_is_empty
        && (pwa || uri.query().is_none());
    let body = if pwa && probe_read {
        let Some(json) =
            luminovia_db::invoice_repository::PwaRequest::get_body(uri.path(), uri.query())
        else {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        };
        RpcBody::Ready(Bytes::from(json))
    } else if pwa && uri.query().is_some() {
        return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
    } else {
        RpcBody::Pending(body)
    };
    if brand && !probe_read || method != Method::POST && !mail_read && !probe_read {
        let mut response = api_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", id);
        response.headers_mut().insert(
            header::ALLOW,
            HeaderValue::from_static(if brand {
                "GET, HEAD"
            } else if bootstrap {
                "GET, HEAD, POST"
            } else if uri.path() == "/rest/v1/rpc/mail_delivery_failures" {
                "GET, POST"
            } else {
                "POST"
            }),
        );
        return response;
    }
    if (brand || pwa || uri.path() == "/rest/v1/rpc/installation_capabilities")
        && repository.public_probe(&headers)
    {
        if !pwa && uri.query().is_some() {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        }
        let Ok(_permit) = capacity.try_acquire_owned() else {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "portal_busy", id);
        };
        let body = match read_rpc_body(body, crate::server::BODY_LIMIT).await {
            Ok(bytes) => bytes,
            Err((status, slug)) => return api_error(status, slug, id),
        };
        if !pwa
            && !body.is_empty()
            && !serde_json::from_slice::<serde_json::Value>(&body)
                .is_ok_and(|v| v.as_object().is_some_and(|o| o.is_empty()))
        {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        }
        let content = if pwa {
            reader.public_pwa(uri.path(), &body).await.map(Bytes::from)
        } else if let Some(cache_path) = read_cache::public_cache_path(uri.path()) {
            let path = uri.path();
            let req_body = body.clone();
            read_cache
                .get_or_load_public(cache_path, &body, || async move {
                    let data = if brand {
                        reader.public_branding(path, &req_body).await
                    } else {
                        reader.public_installation_capabilities().await
                    };
                    data.map(Bytes::from)
                })
                .await
                .map_err(|e| *e)
        } else if brand {
            reader
                .public_branding(uri.path(), &body)
                .await
                .map(Bytes::from)
        } else {
            reader
                .public_installation_capabilities()
                .await
                .map(Bytes::from)
        };
        return match content {
            Ok(data) => (
                [
                    (header::CONTENT_TYPE, "application/json"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                data,
            )
                .into_response(),
            Err(error) => public_error_response(error, id),
        };
    }
    let Some(authorization) = bearer(&headers) else {
        return api_error(StatusCode::UNAUTHORIZED, "authentication_required", id);
    };
    let body_limit = crate::server::effective_body_limit(uri.path(), &method, is_portal_forwarded);
    if requires_reader && uri.path() != FORECAST {
        if IMPORT_ROUTES.contains(&uri.path()) || EDITOR_ROUTES.contains(&uri.path()) {
            if uri.query().is_some() {
                return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
            }
            let Some(_permit) = request_slot(capacity).await else {
                return busy_error("import_busy", id);
            };
            let session = match repository.direct_session(authorization).await {
                Ok(session) => session,
                Err(status) => return api_error(status, "authentication_required", id),
            };
            let actor_uid = session.actor.to_string();
            let body = match read_rpc_body(body, body_limit).await {
                Ok(bytes) => bytes,
                Err((status, slug)) => return api_error(status, slug, id),
            };
            if EDITOR_ROUTES.contains(&uri.path()) {
                return match reader.edit_course(session, uri.path(), &body).await {
                    Ok(data) => {
                        apply_post_mutation_cache_invalidation(
                            reader,
                            &read_cache,
                            uri.path(),
                            &body,
                            &actor_uid,
                        )
                        .await;
                        ([(header::CONTENT_TYPE, "application/json")], data).into_response()
                    }
                    Err(error) => editor_failure(error, id),
                };
            }
            return match reader.import_company(session, uri.path(), &body).await {
                Ok(data) => {
                    apply_post_mutation_cache_invalidation(
                        reader,
                        &read_cache,
                        uri.path(),
                        &body,
                        &actor_uid,
                    )
                    .await;
                    ([(header::CONTENT_TYPE, "application/json")], data).into_response()
                }
                Err(error) => import_failure(error, id),
            };
        }
        // The browser explicitly orders the job report by claim ID.
        // SQLx already uses this order within a job.
        let supported = uri.query().is_none()
            || (pwa && probe_read)
            || FRAMEWORK_ROUTES.contains(&uri.path())
            || (uri.path() == JOB && uri.query() == Some("order=claim_id.asc"));
        if !supported {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        }
        let Some(_permit) = request_slot(capacity).await else {
            return busy_error("finance_busy", id);
        };
        let session = match repository.direct_session(authorization).await {
            Ok(s) => s,
            Err(status) => return api_error(status, "authentication_required", id),
        };
        let actor_uid = session.actor.to_string();
        let body = match read_rpc_body(body, body_limit).await {
            Ok(bytes) => bytes,
            Err((status, slug)) => return api_error(status, slug, id),
        };
        use luminovia_db::invoice_repository::{
            CommissionRequest, EarningsRequest, PaymentRequest, RecordRequest,
        };
        let args = match uri.path() {
            path if PortalRequest::contains(path) => {
                PortalRequest::parse(path, &body).map(direct::Query::Portal)
            }
            path if FRAMEWORK_ROUTES.contains(&path) => {
                FrameworkRequest::parse(path, &body, uri.query()).map(direct::Query::Framework)
            }
            path if EXCHANGE_ROUTES.contains(&path) => {
                ExchangeRequest::parse(path, &body).map(direct::Query::Exchange)
            }
            path if PRICING_ROUTES.contains(&path) => {
                PricingRequest::parse(path, &body).map(direct::Query::Pricing)
            }
            path if WORK_ROUTES.contains(&path) => {
                WorkRequest::parse(path, &body).map(direct::Query::Work)
            }
            PREP_CARDS => luminovia_db::invoice_repository::PreparationRequest::cards(&body)
                .map(direct::Query::Preparation),
            PREP_OVERVIEW => luminovia_db::invoice_repository::PreparationRequest::overview(&body)
                .map(direct::Query::Preparation),
            PREP_NEXT => luminovia_db::invoice_repository::PreparationRequest::next(&body)
                .map(direct::Query::Preparation),
            SAVE_DELIVERY | SAVE_VENUE => luminovia_db::invoice_repository::DeliveryRequest::edit(
                &body,
                uri.path() == SAVE_VENUE,
            )
            .map(direct::Query::Delivery),
            DELIVERY | OFFER_DELIVERY => luminovia_db::invoice_repository::DeliveryRequest::parse(
                &body,
                uri.path() == OFFER_DELIVERY,
            )
            .map(direct::Query::Delivery),
            TRAINING => luminovia_db::invoice_repository::TrainingRequest::parse(&body)
                .map(direct::Query::Training),
            ASSIGNMENT_EXPORT => luminovia_db::invoice_repository::AssignmentExport::parse(&body)
                .map(direct::Query::AssignmentExport),
            RECONCILE => luminovia_db::invoice_repository::ReconcileRequest::parse(&body)
                .map(direct::Query::Reconcile),
            COMPANY_SETTLEMENT | CUSTOMER_SETTLEMENT => {
                luminovia_db::invoice_repository::SettlementRequest::parse(
                    &body,
                    uri.path() == COMPANY_SETTLEMENT,
                )
                .map(direct::Query::Settlement)
            }
            EXCEPTIONS | CONTROL => luminovia_db::invoice_repository::ControlRequest::parse(
                &body,
                uri.path() == EXCEPTIONS,
            )
            .map(direct::Query::Control),
            LEARNING_ACCESS | LEARNING_REPORT => {
                luminovia_db::invoice_repository::LearningRequest::parse(
                    &body,
                    uri.path() == LEARNING_ACCESS,
                )
                .map(direct::Query::Learning)
            }
            ANALYTICS_ACCESS | ANALYTICS_REPORT => {
                luminovia_db::invoice_repository::AnalyticsRequest::parse(
                    &body,
                    uri.path() == ANALYTICS_ACCESS,
                )
                .map(direct::Query::Analytics)
            }
            STAFF_ACCOUNTS | STAFF_REPORT | STAFF_ASSIGNMENTS => {
                luminovia_db::invoice_repository::StaffRequest::parse(
                    &body,
                    uri.path() == STAFF_ACCOUNTS,
                    uri.path() == STAFF_ASSIGNMENTS,
                )
                .map(direct::Query::Staff)
            }
            COMMISSION | COMMISSION_ROWS | JOB => {
                CommissionRequest::parse(&body, uri.path() == JOB).map(direct::Query::Commission)
            }
            EARNINGS_ROWS => EarningsRequest::rows(&body).map(direct::Query::Earnings),
            EARNINGS | EXPORT => {
                EarningsRequest::parse(&body, uri.path() == EXPORT).map(direct::Query::Earnings)
            }
            TIMELINE => PaymentRequest::parse(&body).map(direct::Query::Timeline),
            path @ (RECORD | RECORDS | HISTORY) => {
                let request = if path == HISTORY {
                    RecordRequest::history(&body)
                } else {
                    RecordRequest::parse(&body, path == RECORD)
                };
                request.map(Box::new).map(direct::Query::Records)
            }
            _ => None,
        };
        let Some(args) = args else {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        };
        let result = if let Some(cache_path) = read_cache::user_cache_path(uri.path()) {
            let scope = read_cache::UserScope::from_session(&session);
            read_cache
                .get_or_load_user(&scope, cache_path, &body, || async move {
                    DashboardRepository::run(reader, session, args)
                        .await
                        .map(Bytes::from)
                })
                .await
                .map_err(|e| *e)
        } else {
            DashboardRepository::run(reader, session, args)
                .await
                .map(Bytes::from)
        };
        return match result {
            Ok(_) if no_content(uri.path()) => {
                apply_post_mutation_auth_invalidation(reader, &read_cache, uri.path(), &body).await;
                apply_post_mutation_cache_invalidation(
                    reader,
                    &read_cache,
                    uri.path(),
                    &body,
                    &actor_uid,
                )
                .await;
                StatusCode::NO_CONTENT.into_response()
            }
            Ok(output) => {
                apply_post_mutation_auth_invalidation(reader, &read_cache, uri.path(), &body).await;
                apply_post_mutation_cache_invalidation(
                    reader,
                    &read_cache,
                    uri.path(),
                    &body,
                    &actor_uid,
                )
                .await;
                (
                    [
                        (header::CONTENT_TYPE, "application/json"),
                        (header::CACHE_CONTROL, "no-store"),
                    ],
                    output,
                )
                    .into_response()
            }
            Err(error) => operation_failure(uri.path(), error, id),
        };
    }
    if uri.query().is_some() {
        return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
    }
    let Some(_permit) = request_slot(capacity).await else {
        return busy_error("finance_busy", id);
    };
    let session = match repository.direct_session(authorization).await {
        Ok(session) => session,
        Err(status) => return api_error(status, direct_read_error_slug(status), id),
    };
    let body = match read_rpc_body(body, body_limit).await {
        Ok(bytes) => bytes,
        Err((status, slug)) => return api_error(status, slug, id),
    };
    let Some(query) = finance_query(uri.path(), &body) else {
        return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
    };
    let result = if let Some(cache_path) = read_cache::user_cache_path(uri.path()) {
        let scope = read_cache::UserScope::from_session(&session);
        read_cache
            .get_or_load_user(&scope, cache_path, &body, || async move {
                DashboardRepository::run(reader, session, query)
                    .await
                    .map(Bytes::from)
                    .map_err(DashboardRepository::status)
            })
            .await
            .map_err(|e| *e)
    } else {
        DashboardRepository::run(reader, session, query)
            .await
            .map(Bytes::from)
            .map_err(DashboardRepository::status)
    };
    match result {
        Ok(output) => ([(header::CONTENT_TYPE, "application/json")], output).into_response(),
        Err(status) => api_error(status, direct_read_error_slug(status), id),
    }
}

fn import_failure(
    error: luminovia_db::invoice_repository::ImportFailure,
    id: RequestId,
) -> Response {
    use luminovia_db::invoice_repository::{ImportFailure as F, ReadError};
    let step = match &error {
        F::Denied(step) => Some(*step),
        F::Invalid(reason) if reason.starts_with("course_json_") => Some(*reason),
        F::Ineligible(_) => Some("course_json_assignee"),
        _ => None,
    };
    let (status, code, message, details) = match error {
        F::Invalid(message) => (StatusCode::BAD_REQUEST, "22023", message, None),
        F::Ineligible(reason) => (
            StatusCode::BAD_REQUEST,
            "22023",
            "course_json_assignee_ineligible",
            Some(reason),
        ),
        F::Conflict(message) => (StatusCode::CONFLICT, "PT409", message, None),
        F::Gone => (
            StatusCode::GONE,
            "PT410",
            "course_json_targets_removed",
            None,
        ),
        F::Denied(step) => (
            StatusCode::FORBIDDEN,
            "42501",
            "Insufficient privileges",
            Some(step),
        ),
        F::Storage(ReadError::Denied) => (
            StatusCode::FORBIDDEN,
            "42501",
            "Insufficient privileges",
            None,
        ),
        F::Storage(ReadError::BadRequest) => (
            StatusCode::BAD_REQUEST,
            "22023",
            "Invalid course exchange package",
            None,
        ),
        F::Storage(ReadError::Conflict) => {
            return api_error(StatusCode::CONFLICT, "revision_conflict", id);
        }
        F::Storage(ReadError::TooLarge) => {
            return api_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", id);
        }
        F::Storage(_) => {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "import_unavailable", id);
        }
    };
    let mut problem = ApiError::rpc(status, code, message)
        // PostgREST clients retain hint but may drop custom fields and headers.
        .with_hint(format!("request_id={}", id.0))
        .with_request_id(id.0);
    if let Some(details) = details {
        problem = problem.with_details(details);
    }
    let mut response = problem.into_response();
    response
        .extensions_mut()
        .insert(crate::api_log::ImportResult { code, step });
    response
}

fn editor_failure(error: luminovia_db::invoice_repository::EditError, id: RequestId) -> Response {
    use luminovia_db::invoice_repository::{EditError as E, ReadError};
    let (status, code, message) = match error {
        E::Locked => (StatusCode::BAD_REQUEST, "22023", "course_locked"),
        E::Framework => (
            StatusCode::FORBIDDEN,
            "PT403",
            "Company framework contract required",
        ),
        E::Storage(ReadError::Conflict) => (
            StatusCode::CONFLICT,
            "PT409",
            "Company course draft changed",
        ),
        E::Storage(ReadError::Denied) => {
            (StatusCode::FORBIDDEN, "42501", "Insufficient privileges")
        }
        E::Storage(ReadError::BadRequest) => {
            (StatusCode::BAD_REQUEST, "22023", "Invalid course input")
        }
        E::Storage(ReadError::TooLarge) => {
            return api_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", id);
        }
        E::Storage(_) => {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "course_unavailable", id);
        }
    };
    ApiError::rpc(status, code, message)
        .with_request_id(id.0)
        .into_response()
}

fn extract_target_user_id(body: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let obj = value.as_object()?;
    for key in [
        "p_user_id",
        "user_id",
        "target_user_id",
        "p_target_user_id",
        "p_member_id",
    ] {
        if let Some(raw) = obj.get(key).and_then(serde_json::Value::as_str)
            && let Ok(lower) = luminovia_domain::identifiers::uuid_lower(raw)
            && luminovia_domain::identifiers::canonical_uuid(&lower)
        {
            return Some(lower);
        }
    }
    None
}

fn extract_active_flag(body: &[u8]) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let obj = value.as_object()?;
    obj.get("p_active")
        .or_else(|| obj.get("active"))
        .and_then(serde_json::Value::as_bool)
}

enum AuthInvalidation {
    Invalidate(String),
    Ban(String),
    Unban(String),
}

fn auth_invalidation_for(path: &str, body: &[u8]) -> Option<AuthInvalidation> {
    let rpc = path.strip_prefix("/rest/v1/rpc/")?;
    let target_uid = extract_target_user_id(body)?;
    match rpc {
        "set_account_roles"
        | "set_account_roles_with_organisation"
        | "set_roles_with_participant_company"
        | "set_account_roles_checked"
        | "manage_client_organisation"
        | "academy_set_management"
        | "academy_set_member_role"
        | "revoke_account_api_token"
        | "set_account_api_access" => Some(AuthInvalidation::Invalidate(target_uid)),
        "set_user_active" | "academy_set_member_active" => match extract_active_flag(body) {
            Some(false) => Some(AuthInvalidation::Ban(target_uid)),
            Some(true) => Some(AuthInvalidation::Unban(target_uid)),
            None => Some(AuthInvalidation::Invalidate(target_uid)),
        },
        _ => None,
    }
}

fn is_public_config_mutation(path: &str) -> bool {
    matches!(
        path.strip_prefix("/rest/v1/rpc/"),
        Some(
            "save_academy_public_brand_links"
                | "save_academy_public_branding"
                | "clear_academy_public_logo"
                | "clear_academy_pwa_icon"
                | "check_academy_pwa_icon_write"
        )
    )
}

fn pricing_action(body: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    value
        .as_object()?
        .get("p_action")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

fn is_pricing_mutation(path: &str, body: &[u8]) -> bool {
    if !PRICING_ROUTES.contains(&path) {
        return false;
    }
    match path.strip_prefix("/rest/v1/rpc/") {
        Some("training_offer_compensation") => pricing_action(body).as_deref() == Some("save"),
        Some("training_commercial_presets") => {
            matches!(pricing_action(body).as_deref(), Some("save" | "archive"))
        }
        Some(
            "configure_compensation_policy"
            | "save_lecturer_compensation"
            | "set_job_commission"
            | "set_job_commission_daily"
            | "set_job_commission_fixed_total"
            | "save_internal_course_prices",
        ) => true,
        _ => false,
    }
}

fn is_self_scoped_mutation(path: &str) -> bool {
    matches!(
        path.strip_prefix("/rest/v1/rpc/"),
        Some(
            "save_profile_details"
                | "save_my_preferences"
                | "update_my_notification_settings"
                | "save_availability_preferences"
                | "save_planner_preferences"
                | "save_push_device"
                | "revoke_push_device"
                | "save_planner_subscription"
                | "revoke_planner_subscription"
                | "mark_notification_read"
                | "mark_all_notifications_read"
                | "edit_resource_comment"
                | "withdraw_resource_comment"
        )
    )
}

fn is_mutating_rpc(path: &str, body: &[u8]) -> bool {
    if let Some(is_write) = PortalRequest::requires_write(path) {
        return is_write;
    }
    IMPORT_ROUTES.contains(&path)
        || is_pricing_mutation(path, body)
        || matches!(
            path,
            "/rest/v1/rpc/save_course_template"
                | "/rest/v1/rpc/save_course_run"
                | SAVE_DELIVERY
                | SAVE_VENUE
                | "/rest/v1/rpc/review_organisation_contract"
                | "/rest/v1/rpc/register_executed_contract"
                | "/rest/v1/rpc/submit_course_review"
                | "/rest/v1/rpc/delete_course_review"
                | "/rest/v1/rpc/moderate_course_review"
                | "/rest/v1/rpc/save_course_evaluation"
                | "/rest/v1/rpc/set_contract_status"
                | "/rest/v1/rpc/acknowledge_contract"
                | "/rest/v1/rpc/request_invoice_review"
                | "/rest/v1/rpc/resolve_invoice_review_request"
                | "/rest/v1/rpc/set_company_lecturer"
                | "/rest/v1/rpc/set_company_lecturer_block"
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InvalidateScope {
    None,
    PublicAndGlobal,
    UserSelf,
    Domains(&'static [read_cache::CacheDomain]),
    Global,
}

fn cache_invalidation_scope(path: &str, body: &[u8]) -> InvalidateScope {
    use read_cache::CacheDomain;
    if !is_mutating_rpc(path, body) {
        return InvalidateScope::None;
    }
    if is_public_config_mutation(path) {
        return InvalidateScope::PublicAndGlobal;
    }
    if is_self_scoped_mutation(path) {
        return InvalidateScope::UserSelf;
    }
    if is_pricing_mutation(path, body) {
        return InvalidateScope::Domains(&[CacheDomain::Finance, CacheDomain::Jobs]);
    }
    let rpc = path.strip_prefix("/rest/v1/rpc/").unwrap_or("");
    if EDITOR_ROUTES.contains(&path)
        || IMPORT_ROUTES.contains(&path)
        || matches!(
            path,
            "/rest/v1/rpc/save_course_template"
                | "/rest/v1/rpc/save_course_run"
                | "/rest/v1/rpc/submit_course_review"
                | "/rest/v1/rpc/delete_course_review"
                | "/rest/v1/rpc/moderate_course_review"
                | "/rest/v1/rpc/save_course_evaluation"
        )
        || rpc.starts_with("course_content_")
        || rpc.starts_with("course_h5p_")
        || rpc.starts_with("course_scorm_")
        || rpc.starts_with("save_course_")
    {
        return InvalidateScope::Domains(&[CacheDomain::Courses, CacheDomain::Calendar]);
    }
    if matches!(path, SAVE_DELIVERY | SAVE_VENUE) || rpc.contains("calendar") {
        return InvalidateScope::Domains(&[CacheDomain::Calendar, CacheDomain::Courses]);
    }
    if rpc.contains("job_") || rpc.contains("claim") || rpc.contains("assignment") {
        return InvalidateScope::Domains(&[CacheDomain::Jobs, CacheDomain::Calendar]);
    }
    if rpc.contains("invoice")
        || rpc.contains("commission")
        || rpc.contains("compensation")
        || rpc.contains("settlement")
        || rpc.contains("expense")
        || rpc.contains("credit_note")
    {
        return InvalidateScope::Domains(&[CacheDomain::Finance, CacheDomain::Jobs]);
    }
    InvalidateScope::Global
}

async fn apply_post_mutation_cache_invalidation(
    reader: &luminovia_db::invoice_repository::InvoiceRepository,
    read_cache: &read_cache::ReadCache,
    path: &str,
    body: &[u8],
    actor_uid: &str,
) {
    match cache_invalidation_scope(path, body) {
        InvalidateScope::None => {}
        InvalidateScope::PublicAndGlobal => {
            read_cache.invalidate_public();
            let _ = reader.emit_cache_invalidate("public").await;
            read_cache.invalidate_all();
            let _ = reader.emit_cache_invalidate("all").await;
        }
        InvalidateScope::UserSelf => {
            read_cache.invalidate_user(actor_uid);
            let _ = reader
                .emit_cache_invalidate(&format!("user:{actor_uid}"))
                .await;
        }
        InvalidateScope::Domains(domains) => {
            for &domain in domains {
                read_cache.invalidate_domain(domain);
                let _ = reader.emit_cache_invalidate(domain.notify_payload()).await;
            }
        }
        InvalidateScope::Global => {
            read_cache.invalidate_all();
            let _ = reader.emit_cache_invalidate("all").await;
        }
    }
}

async fn apply_post_mutation_auth_invalidation(
    reader: &luminovia_db::invoice_repository::InvoiceRepository,
    read_cache: &read_cache::ReadCache,
    path: &str,
    body: &[u8],
) {
    match auth_invalidation_for(path, body) {
        Some(AuthInvalidation::Invalidate(target_uid)) => {
            luminovia_auth::account_auth::invalidate_user(&target_uid).await;
            read_cache.invalidate_user(&target_uid);
            let _ = reader
                .emit_auth_revoke(&format!("invalidate:{target_uid}"))
                .await;
        }
        Some(AuthInvalidation::Ban(target_uid)) => {
            luminovia_auth::account_auth::revoke_user(&target_uid, true, false).await;
            read_cache.invalidate_user(&target_uid);
            let _ = reader.emit_auth_revoke(&format!("ban:{target_uid}")).await;
        }
        Some(AuthInvalidation::Unban(target_uid)) => {
            luminovia_auth::account_auth::clear_ban(&target_uid).await;
            read_cache.invalidate_user(&target_uid);
            let _ = reader
                .emit_auth_revoke(&format!("unban:{target_uid}"))
                .await;
        }
        None => {}
    }
}

#[cfg(test)]
mod auth_invalidation_tests {
    use super::{
        AuthInvalidation, InvalidateScope, RequestId, auth_invalidation_for,
        cache_invalidation_scope, extract_active_flag, extract_target_user_id, parse_logout_scope,
        read_cache::CacheDomain, routes,
    };
    use axum::{
        Extension, Router,
        body::Body,
        extract::State,
        http::{Request, StatusCode, Uri, header},
        response::IntoResponse,
        routing::{get, post},
    };
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use serde_json::json;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicU16, AtomicUsize, Ordering},
    };
    use tokio::net::TcpListener;
    use tower::ServiceExt;

    #[test]
    fn pricing_and_domain_invalidation_scopes_are_targeted() {
        assert_eq!(
            cache_invalidation_scope(
                "/rest/v1/rpc/training_offer_compensation",
                br#"{"p_action":"read"}"#
            ),
            InvalidateScope::None
        );
        assert_eq!(
            cache_invalidation_scope(
                "/rest/v1/rpc/training_offer_compensation",
                br#"{"p_action":"save"}"#
            ),
            InvalidateScope::Domains(&[CacheDomain::Finance, CacheDomain::Jobs])
        );
        assert_eq!(
            cache_invalidation_scope(
                "/rest/v1/rpc/training_commercial_presets",
                br#"{"p_action":"list"}"#
            ),
            InvalidateScope::None
        );
        assert_eq!(
            cache_invalidation_scope(
                "/rest/v1/rpc/training_commercial_presets",
                br#"{"p_action":"archive"}"#
            ),
            InvalidateScope::Domains(&[CacheDomain::Finance, CacheDomain::Jobs])
        );
        assert_eq!(
            cache_invalidation_scope("/rest/v1/rpc/save_profile_details", b"{}"),
            InvalidateScope::UserSelf
        );
        assert_eq!(
            cache_invalidation_scope("/rest/v1/rpc/save_course_template", b"{}"),
            InvalidateScope::Domains(&[CacheDomain::Courses, CacheDomain::Calendar])
        );
    }

    #[test]
    fn extracts_canonical_target_user_id_and_active_flag() {
        let upper = r#"{"p_user_id":"A0B1C2D3-E4F5-4678-9ABC-DEF012345678","p_active":false}"#;
        assert_eq!(
            extract_target_user_id(upper.as_bytes()).as_deref(),
            Some("a0b1c2d3-e4f5-4678-9abc-def012345678")
        );
        assert_eq!(extract_active_flag(upper.as_bytes()), Some(false));
        assert_eq!(
            extract_target_user_id(br#"{"user_id":"00000000-0000-4000-8000-000000000001"}"#)
                .as_deref(),
            Some("00000000-0000-4000-8000-000000000001")
        );
        assert_eq!(
            extract_target_user_id(br#"{"target_user_id":"00000000-0000-4000-8000-000000000002"}"#)
                .as_deref(),
            Some("00000000-0000-4000-8000-000000000002")
        );
        assert_eq!(
            extract_target_user_id(
                br#"{"p_target_user_id":"00000000-0000-4000-8000-000000000003"}"#
            )
            .as_deref(),
            Some("00000000-0000-4000-8000-000000000003")
        );
        assert_eq!(
            extract_target_user_id(br#"{"p_member_id":"00000000-0000-4000-8000-000000000004"}"#)
                .as_deref(),
            Some("00000000-0000-4000-8000-000000000004")
        );
        assert_eq!(
            extract_target_user_id(br#"{"p_user_id":"not-a-uuid"}"#),
            None
        );
        assert_eq!(extract_active_flag(br#"{"active":true}"#), Some(true));
        assert_eq!(extract_active_flag(br#"{}"#), None);
    }

    #[test]
    fn invalidation_matches_set_roles_with_participant_company_and_active_flag() {
        let uid = "11111111-1111-4111-8111-111111111111";
        let body = format!(r#"{{"p_user_id":"{uid}"}}"#);
        assert!(matches!(
            auth_invalidation_for(
                "/rest/v1/rpc/set_roles_with_participant_company",
                body.as_bytes()
            ),
            Some(AuthInvalidation::Invalidate(ref found)) if found == uid
        ));
        let deactivate = format!(r#"{{"p_user_id":"{uid}","p_active":false}}"#);
        assert!(matches!(
            auth_invalidation_for("/rest/v1/rpc/set_user_active", deactivate.as_bytes()),
            Some(AuthInvalidation::Ban(ref found)) if found == uid
        ));
        let reactivate = format!(r#"{{"p_user_id":"{uid}","p_active":true}}"#);
        assert!(matches!(
            auth_invalidation_for("/rest/v1/rpc/set_user_active", reactivate.as_bytes()),
            Some(AuthInvalidation::Unban(ref found)) if found == uid
        ));
        let member_reactivate = format!(r#"{{"p_member_id":"{uid}","active":true}}"#);
        assert!(matches!(
            auth_invalidation_for(
                "/rest/v1/rpc/academy_set_member_active",
                member_reactivate.as_bytes()
            ),
            Some(AuthInvalidation::Unban(ref found)) if found == uid
        ));
        let missing_active = format!(r#"{{"p_user_id":"{uid}"}}"#);
        assert!(matches!(
            auth_invalidation_for("/rest/v1/rpc/set_user_active", missing_active.as_bytes()),
            Some(AuthInvalidation::Invalidate(ref found)) if found == uid
        ));
        assert!(auth_invalidation_for("/rest/v1/rpc/unrelated_rpc", body.as_bytes()).is_none());
    }

    #[test]
    fn parse_logout_scope_validates_strictly() {
        assert_eq!(parse_logout_scope(None), Some("global"));
        assert_eq!(parse_logout_scope(Some("")), Some("global"));
        assert_eq!(parse_logout_scope(Some("scope=local")), Some("local"));
        assert_eq!(parse_logout_scope(Some("scope=others")), Some("others"));
        assert_eq!(parse_logout_scope(Some("scope=global")), Some("global"));
        assert_eq!(parse_logout_scope(Some("scope=all")), None);
        assert_eq!(parse_logout_scope(Some("scope=")), None);
        assert_eq!(parse_logout_scope(Some("other=local")), None);
        assert_eq!(parse_logout_scope(Some("scope=local&scope=global")), None);
    }

    #[derive(Default)]
    struct MockGoTrue {
        user_id: Mutex<String>,
        logout_status: AtomicU16,
        user_hits: AtomicUsize,
        logout_scopes: Mutex<Vec<String>>,
    }

    fn bearer_jwt(issuer: &str, uid: &str, sid: &str) -> String {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&json!({
                "sub": uid,
                "iss": issuer,
                "aud": "authenticated",
                "role": "authenticated",
                "session_id": sid,
                "exp": 4_102_444_800u64,
                "aal": "aal2"
            }))
            .unwrap(),
        );
        format!("Bearer {header}.{payload}.sig")
    }

    async fn spawn_mock_gotrue(state: Arc<MockGoTrue>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new()
            .route(
                "/auth/v1/user",
                get(|State(st): State<Arc<MockGoTrue>>| async move {
                    st.user_hits.fetch_add(1, Ordering::SeqCst);
                    let uid = st.user_id.lock().unwrap().clone();
                    axum::Json(json!({
                        "id": uid,
                        "role": "authenticated",
                        "aud": "authenticated",
                        "is_anonymous": false,
                        "email": "user@example.invalid",
                        "email_confirmed_at": "2026-01-01T00:00:00Z"
                    }))
                }),
            )
            .route(
                "/auth/v1/logout",
                post(|State(st): State<Arc<MockGoTrue>>, uri: Uri| async move {
                    let scope = form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
                        .find(|(k, _)| k == "scope")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default();
                    st.logout_scopes.lock().unwrap().push(scope);
                    let code = StatusCode::from_u16(st.logout_status.load(Ordering::SeqCst))
                        .unwrap_or(StatusCode::NO_CONTENT);
                    code.into_response()
                }),
            )
            .with_state(state);
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn logout_current_session_scopes_validation_and_local_revocation() {
        let state = Arc::new(MockGoTrue::default());
        state.logout_status.store(204, Ordering::SeqCst);
        let base = spawn_mock_gotrue(Arc::clone(&state)).await;
        let issuer = format!("{base}/auth/v1");
        let app = routes(Some(base.into()), Some("sb_publishable_test".into()))
            .unwrap()
            .layer(Extension(RequestId(7)));

        // Missing and lvp_ bearers -> 401
        for auth in [None, Some("Bearer lvp_secret_token")] {
            let mut req = Request::builder()
                .method("DELETE")
                .uri("/functions/v1/accounts/v1/sessions/current?scope=local");
            if let Some(value) = auth {
                req = req.header(header::AUTHORIZATION, value);
            }
            let res = app
                .clone()
                .oneshot(req.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        }

        // Invalid scope / unknown query key -> 400
        let req = Request::builder()
            .method("DELETE")
            .uri("/functions/v1/accounts/v1/sessions/current?scope=bogus")
            .header(
                header::AUTHORIZATION,
                bearer_jwt(&issuer, "22222222-2222-4222-8222-222222222222", "sid-bad"),
            )
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);

        // scope=local revokes only that session locally
        let uid_local = "22222222-2222-4222-8222-222222222201";
        *state.user_id.lock().unwrap() = uid_local.to_owned();
        let tok_local = bearer_jwt(&issuer, uid_local, "sess-local");
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/functions/v1/accounts/v1/sessions/current?scope=local")
                    .header(header::AUTHORIZATION, &tok_local)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let res_after_local = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/functions/v1/accounts/v1/sessions/current?scope=local")
                    .header(header::AUTHORIZATION, &tok_local)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_after_local.status(), StatusCode::UNAUTHORIZED);

        // scope=others does not revoke the current session
        let uid_others = "22222222-2222-4222-8222-222222222202";
        *state.user_id.lock().unwrap() = uid_others.to_owned();
        let tok_others = bearer_jwt(&issuer, uid_others, "sess-others");
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/functions/v1/accounts/v1/sessions/current?scope=others")
                    .header(header::AUTHORIZATION, &tok_others)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let res_still_valid = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/functions/v1/accounts/v1/sessions/current?scope=others")
                    .header(header::AUTHORIZATION, &tok_others)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_still_valid.status(), StatusCode::NO_CONTENT);

        // Default (no query) maps to global and revokes current session even on upstream 500
        let uid_global = "22222222-2222-4222-8222-222222222203";
        *state.user_id.lock().unwrap() = uid_global.to_owned();
        state.logout_status.store(500, Ordering::SeqCst);
        let tok_global = bearer_jwt(&issuer, uid_global, "sess-global");
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/functions/v1/accounts/v1/sessions/current")
                    .header(header::AUTHORIZATION, &tok_global)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        state.logout_status.store(204, Ordering::SeqCst);
        let res_after_global = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/functions/v1/accounts/v1/sessions/current")
                    .header(header::AUTHORIZATION, &tok_global)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_after_global.status(), StatusCode::UNAUTHORIZED);

        assert_eq!(
            *state.logout_scopes.lock().unwrap(),
            vec!["local", "others", "others", "global"]
        );
    }
}
