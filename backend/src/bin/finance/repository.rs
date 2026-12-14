//! Read only fixed finance projections. Never forward cookies, client-supplied
//! API keys, URL parameters, role headers or an arbitrary request body.
use std::{net::IpAddr, time::Duration};

#[cfg(not(feature = "finance-db"))]
use luminovia_backend::identifiers::UserId;
use reqwest::{
    Client, StatusCode, Url,
    header::{AUTHORIZATION, HeaderValue},
    redirect::Policy,
};

const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct DashboardRepository {
    client: Client,
    endpoint: Url,
    key: HeaderValue,
}

fn endpoint(base: &str) -> Option<Url> {
    let (scheme, suffix) = base.split_once("://")?;
    // Caddy on KVM 1 exposes Supabase under exactly /backend/. Validate
    // the raw input before URL normalization can hide dot segments.
    let raw = suffix.strip_suffix('/').unwrap_or(suffix);
    let authority = raw.strip_suffix("/backend").unwrap_or(raw);
    if authority.is_empty()
        || authority.contains(['@', '/', '?', '#', '\\'])
        || authority
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return None;
    }
    let mut url = Url::parse(base).ok()?;
    match scheme {
        "https" => {}
        "http" => {
            let host = authority.parse::<axum::http::uri::Authority>().ok()?;
            let ip = host
                .host()
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .ok()?;
            if !ip.is_loopback()
                || url
                    .host_str()?
                    .trim_matches(['[', ']'])
                    .parse::<IpAddr>()
                    .ok()?
                    != ip
            {
                return None;
            }
        }
        _ => return None,
    }
    url.set_path(if raw == authority { "/" } else { "/backend/" });
    Some(url)
}

impl DashboardRepository {
    // A bad or duplicate bearer must never be treated as an anonymous probe.
    #[cfg(feature = "finance-db")]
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
        let endpoint = endpoint(base)?;
        let suffix = key.strip_prefix("sb_publishable_")?;
        if suffix.is_empty()
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return None;
        }
        let mut key = HeaderValue::from_str(key).ok()?;
        key.set_sensitive(true);
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(4))
            .build()
            .ok()?;
        Some(Self {
            client,
            endpoint,
            key,
        })
    }

    // Paths are constants owned by this adapter. An absolute URL join
    // would silently drop the self-hosted gateway prefix.
    fn resource(&self, path: &'static str) -> Url {
        let mut url = self.endpoint.clone();
        let prefix = self.endpoint.path().trim_end_matches('/');
        url.set_path(&format!("{prefix}{path}"));
        url
    }

    #[cfg(not(feature = "finance-db"))]
    pub(super) async fn inputs(&self, authorization: HeaderValue) -> Result<Vec<u8>, StatusCode> {
        self.read(authorization, super::ROUTE, serde_json::json!({}))
            .await
            .map(|(_, bytes)| bytes)
    }

    #[cfg(not(feature = "finance-db"))]
    pub(super) async fn forecast(
        &self,
        authorization: HeaderValue,
        args: serde_json::Value,
    ) -> Result<Vec<u8>, StatusCode> {
        self.read(authorization, super::FORECAST, args)
            .await
            .map(|(_, bytes)| bytes)
    }

    #[cfg(feature = "finance-db")]
    pub(super) async fn direct_session(
        &self,
        authorization: HeaderValue,
    ) -> Result<luminovia_backend::invoice_repository::InvoiceSession, StatusCode> {
        let issuer = self.resource("/auth/v1");
        // Auth validates the exact bearer. Neither the request body nor
        // a caller-supplied identity header can populate the SQL context.
        let (_, body) = self
            .send(
                self.client.get(self.resource("/auth/v1/user")),
                authorization.clone(),
                false,
            )
            .await?;
        super::direct::verified_session(&authorization, &body, issuer.as_str())
            .ok_or(StatusCode::UNAUTHORIZED)
    }
    #[cfg(feature = "finance-db")]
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
    #[cfg(feature = "finance-db")]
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
            super::direct::Query::Summary => reader.summary(session).await,
            super::direct::Query::Records(request) => reader.records(session, *request).await,
        }
    }
    #[cfg(feature = "finance-db")]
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
            ReadError::Conflict | ReadError::AcademySeatLimit => StatusCode::CONFLICT,
            ReadError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ReadError::FinancialReview => StatusCode::UNPROCESSABLE_ENTITY,
            ReadError::BadRequest => StatusCode::BAD_REQUEST,
            ReadError::Denied => StatusCode::FORBIDDEN,
            ReadError::Invalid => StatusCode::BAD_GATEWAY,
            ReadError::Unavailable | ReadError::TooLarge => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    #[cfg(not(feature = "finance-db"))]
    pub(super) async fn overview(
        &self,
        authorization: HeaderValue,
        all: bool,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> Result<Vec<u8>, StatusCode> {
        let args = serde_json::json!({"p_all":all});
        let owner = if all {
            None
        } else {
            // Derive the filter exclusively from the authenticated upstream,
            // even for finance managers opening their own invoices.
            let url = self.resource("/auth/v1/user");
            let (_, body) = self
                .send(self.client.get(url), authorization.clone(), false)
                .await?;
            #[derive(serde::Deserialize)]
            struct Identity {
                id: String,
            }
            let identity =
                serde_json::from_slice::<Identity>(&body).map_err(|_| StatusCode::BAD_GATEWAY)?;
            Some(
                identity
                    .id
                    .parse::<UserId>()
                    .map_err(|_| StatusCode::BAD_GATEWAY)?,
            )
        };
        let mut url = self.resource("/rest/v1/invoices");
        let projection = concat!(
            "id,user_id,issued_on,currency,status,labels,total_amount::text,",
            "entries:payment_records(id,amount::text),last_entry:payment_records(id)"
        );
        url.query_pairs_mut()
            .append_pair("select", projection)
            .append_pair("order", "id.asc")
            .append_pair("limit", "10000")
            .append_pair("entries.voided_at", "is.null")
            .append_pair("last_entry.voided_at", "is.null")
            .append_pair("entries.order", "id.asc")
            .append_pair("last_entry.order", "id.desc")
            .append_pair("last_entry.limit", "1");
        if let Some(user) = owner {
            url.query_pairs_mut()
                .append_pair("user_id", &format!("eq.{user}"));
        }
        let request = self.client.get(url).header("Prefer", "count=exact");
        let (range, bytes) = self.send(request, authorization.clone(), true).await?;
        let (_hold, report) = tokio::task::spawn_blocking(move || {
            let report = range.and_then(|range| {
                luminovia_backend::invoice_snapshot::overview(&bytes, &range, owner)
            });
            (permit, report)
        })
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if let Some(output) = report {
            return Ok(output);
        }
        // Never expose invoice rows or combine pages when PostgREST caps a report.
        let (_, output) = self.read(authorization, super::OVERVIEW, args).await?;
        let valid = serde_json::from_slice::<serde_json::Value>(&output)
            .ok()
            .is_some_and(|value| {
                value.as_object().is_some_and(|map| {
                    map.len() == 3
                        && ["months", "totals", "labels"]
                            .iter()
                            .all(|key| map.get(*key).is_some_and(serde_json::Value::is_array))
                })
            });
        if !valid {
            return Err(StatusCode::BAD_GATEWAY);
        }
        Ok(output)
    }

    #[cfg(not(feature = "finance-db"))]
    async fn read(
        &self,
        authorization: HeaderValue,
        path: &'static str,
        args: serde_json::Value,
    ) -> Result<(Option<String>, Vec<u8>), StatusCode> {
        let url = self.resource(path);
        self.send(self.client.post(url).json(&args), authorization, false)
            .await
    }

    async fn send(
        &self,
        request: reqwest::RequestBuilder,
        authorization: HeaderValue,
        records: bool,
    ) -> Result<(Option<String>, Vec<u8>), StatusCode> {
        let request = request
            .header("apikey", self.key.clone())
            .header(AUTHORIZATION, authorization);
        let mut response = request.send().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::PARTIAL_CONTENT if records => return Ok((None, Vec::new())),
            status @ (StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::TOO_MANY_REQUESTS) => return Err(status),
            _ => return Err(StatusCode::BAD_GATEWAY),
        }
        let range = response
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let mut input = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?
        {
            if chunk.len() > MAX_INPUT_BYTES - input.len() {
                if records {
                    return Ok((None, Vec::new()));
                }
                return Err(StatusCode::BAD_GATEWAY);
            }
            input.extend_from_slice(&chunk);
        }
        Ok((range, input))
    }
}
