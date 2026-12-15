//! Supabase authenticates the caller. Finance reads and commands execute
//! through the session-scoped Rust repository.
use crate::account_auth;
use reqwest::{
    Client, StatusCode, Url,
    header::{AUTHORIZATION, HeaderValue},
};

#[derive(Clone)]
pub(super) struct DashboardRepository {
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
    ) -> Result<luminovia_backend::invoice_repository::InvoiceSession, StatusCode> {
        account_auth::authenticate(&self.client, &self.endpoint, &self.key, authorization).await
    }

    pub(super) async fn session_with_email(
        &self,
        authorization: HeaderValue,
    ) -> Result<
        (
            luminovia_backend::invoice_repository::InvoiceSession,
            Option<String>,
        ),
        StatusCode,
    > {
        account_auth::session::authenticate_with_email(
            &self.client,
            &self.endpoint,
            &self.key,
            authorization,
        )
        .await
    }

    pub(super) async fn direct_read(
        &self,
        reader: &luminovia_backend::invoice_repository::InvoiceRepository,
        authorization: HeaderValue,
        query: super::direct::Query,
    ) -> Result<Vec<u8>, StatusCode> {
        let session = self.direct_session(authorization).await?;
        Self::run(reader, session, query)
            .await
            .map_err(Self::status)
    }
    pub(super) async fn run(
        reader: &luminovia_backend::invoice_repository::InvoiceRepository,
        session: luminovia_backend::invoice_repository::InvoiceSession,
        query: super::direct::Query,
    ) -> Result<Vec<u8>, luminovia_backend::invoice_repository::ReadError> {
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
    pub(super) fn status(error: luminovia_backend::invoice_repository::ReadError) -> StatusCode {
        use luminovia_backend::invoice_repository::ReadError;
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
            ReadError::Unavailable | ReadError::TooLarge => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}
