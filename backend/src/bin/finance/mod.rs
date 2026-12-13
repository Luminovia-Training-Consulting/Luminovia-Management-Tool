//! Optional dashboard read through the caller's Supabase session. Both browser and
//! legacy clients can consume an already grouped snapshot.

#[cfg(feature = "finance-db")]
mod direct;
mod repository;
#[cfg(test)]
mod tests;

use std::{ffi::OsString, sync::Arc};
use tokio::sync::Semaphore;

use super::{RequestId, api_error};
use axum::{
    Extension, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::any,
};
use repository::DashboardRepository;

// Limit simultaneously buffered snapshots per router, including CPU work
// that may outlive a disconnected client.
const IN_FLIGHT: usize = 8;
const FORECAST: &str = "/rest/v1/rpc/finance_forecast";
#[cfg(feature = "finance-db")]
const STAFF_ACCOUNTS: &str = "/rest/v1/rpc/staff_lecturer_finance_accounts";
#[cfg(feature = "finance-db")]
const STAFF_REPORT: &str = "/rest/v1/rpc/staff_lecturer_finance_report";
#[cfg(feature = "finance-db")]
const STAFF_ASSIGNMENTS: &str = "/rest/v1/rpc/staff_lecturer_finance_assignments";
#[cfg(feature = "finance-db")]
const COMMISSION: &str = "/rest/v1/rpc/commission_report_snapshot";
#[cfg(feature = "finance-db")]
const JOB: &str = "/rest/v1/rpc/job_commission_report";
#[cfg(feature = "finance-db")]
const EARNINGS: &str = "/rest/v1/rpc/finance_earnings_snapshot";
#[cfg(feature = "finance-db")]
const EXPORT: &str = "/rest/v1/rpc/finance_earnings_export";
#[cfg(feature = "finance-db")]
const TIMELINE: &str = "/rest/v1/rpc/invoice_payments";
#[cfg(feature = "finance-db")]
const HISTORY: &str = "/rest/v1/rpc/invoice_history";
#[cfg(feature = "finance-db")]
const RECORD: &str = "/rest/v1/rpc/invoice_record";
#[cfg(feature = "finance-db")]
const RECORDS: &str = "/rest/v1/rpc/invoice_records";
const OVERVIEW: &str = "/rest/v1/rpc/invoice_history_overview";
const ROUTE: &str = "/rest/v1/rpc/dashboard_financial_summary";

#[cfg(feature = "finance-db")]
#[derive(Clone, Copy)]
struct DirectDashboard;

pub(super) async fn configured_routes(
    base: Option<OsString>,
    key: Option<OsString>,
) -> Result<Router, &'static str> {
    let enabled = base.is_some() && key.is_some();
    let router = routes(base, key)?;
    let names = [
        "LUMINOVIA_INVOICE_DB_SOCKET",
        "LUMINOVIA_INVOICE_DB_DATABASE",
        "LUMINOVIA_INVOICE_DB_LOGIN",
        "LUMINOVIA_INVOICE_DB_PASSWORD_FILE",
    ];
    let config = names.map(std::env::var_os);
    let summary = std::env::var_os("LUMINOVIA_DASHBOARD_SQLX");
    if let Some(value) = summary.as_ref()
        && (value != "1" || config.iter().any(Option::is_none))
    {
        return Err("Direct dashboard requires value 1 and complete invoice database settings");
    }
    if config.iter().all(Option::is_none) {
        return Ok(router);
    }
    if !enabled {
        return Err("Invoice database requires finance authentication");
    }
    #[cfg(feature = "finance-db")]
    {
        let router = router.layer(Extension(direct::connect(config).await?));
        Ok(if summary.is_some() {
            router.layer(Extension(DirectDashboard))
        } else {
            router
        })
    }
    #[cfg(not(feature = "finance-db"))]
    {
        Err("Invoice database configuration requires finance-db")
    }
}

pub(super) fn routes(
    base: Option<OsString>,
    key: Option<OsString>,
) -> Result<Router, &'static str> {
    let invalid = "Invalid finance Supabase URL or publishable key";
    match (base, key) {
        (None, None) => Ok(Router::new()),
        (Some(base), Some(key)) => {
            let repository = DashboardRepository::new(
                base.to_str().ok_or(invalid)?,
                key.to_str().ok_or(invalid)?,
            )
            .ok_or(invalid)?;
            let router = Router::new();
            #[cfg(feature = "finance-db")]
            let router = router
                .route(STAFF_ACCOUNTS, any(summary))
                .route(STAFF_REPORT, any(summary))
                .route(STAFF_ASSIGNMENTS, any(summary))
                .route(COMMISSION, any(summary))
                .route(JOB, any(summary))
                .route(EARNINGS, any(summary))
                .route(EXPORT, any(summary))
                .route(TIMELINE, any(summary))
                .route(HISTORY, any(summary))
                .route(RECORD, any(summary))
                .route(RECORDS, any(summary));
            Ok(router
                .route(ROUTE, any(summary))
                .route(OVERVIEW, any(summary))
                .route(FORECAST, any(summary))
                .with_state((repository, Arc::new(Semaphore::new(IN_FLIGHT)))))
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

async fn summary(
    State((repository, capacity)): State<(DashboardRepository, Arc<Semaphore>)>,
    Extension(id): Extension<RequestId>,
    #[cfg(feature = "finance-db")] direct_reader: Option<
        Extension<luminovia_backend::invoice_repository::InvoiceRepository>,
    >,
    #[cfg(feature = "finance-db")] direct_dashboard: Option<Extension<DirectDashboard>>,
    (method, uri): (Method, Uri),
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    #[cfg(feature = "finance-db")]
    let requires_reader = matches!(
        uri.path(),
        STAFF_ACCOUNTS
            | STAFF_REPORT
            | STAFF_ASSIGNMENTS
            | COMMISSION
            | JOB
            | EARNINGS
            | EXPORT
            | TIMELINE
            | HISTORY
            | RECORD
            | RECORDS
    );
    #[cfg(feature = "finance-db")]
    if requires_reader && direct_reader.is_none() {
        return api_error(StatusCode::NOT_FOUND, "not_found", id);
    }
    if method != Method::POST {
        let mut response = api_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", id);
        response
            .headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static("POST"));
        return response;
    }
    let Some(authorization) = bearer(&headers) else {
        return api_error(StatusCode::UNAUTHORIZED, "authentication_required", id);
    };
    if uri.path() == FORECAST {
        let Some(args) = luminovia_backend::forecast_wire::Forecast::parse(&body)
            .filter(|_| uri.query().is_none())
        else {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        };
        let Ok(permit) = capacity.try_acquire_owned() else {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_busy", id);
        };
        #[cfg(feature = "finance-db")]
        if let Some(Extension(reader)) = direct_reader.as_ref() {
            return match repository
                .direct_read(reader, authorization, direct::Query::Forecast(args))
                .await
            {
                Ok(output) => {
                    ([(header::CONTENT_TYPE, "application/json")], output).into_response()
                }
                Err(status) => api_error(status, "finance_unavailable", id),
            };
        }
        let input = match repository.forecast(authorization, args.arguments()).await {
            Ok(bytes) => bytes,
            Err(status) => return api_error(status, "finance_unavailable", id),
        };
        return match tokio::task::spawn_blocking(move || {
            let _hold = permit;
            args.report(input)
        })
        .await
        {
            Ok(Some(output)) => {
                ([(header::CONTENT_TYPE, "application/json")], output).into_response()
            }
            Ok(None) => api_error(StatusCode::BAD_GATEWAY, "invalid_finance_inputs", id),
            Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "finance_unavailable", id),
        };
    }
    #[cfg(feature = "finance-db")]
    if requires_reader && let Some(Extension(reader)) = direct_reader.as_ref() {
        use luminovia_backend::invoice_repository::{
            CommissionRequest, EarningsRequest, PaymentRequest, RecordRequest,
        };
        let args = match uri.path() {
            STAFF_ACCOUNTS | STAFF_REPORT | STAFF_ASSIGNMENTS => {
                luminovia_backend::invoice_repository::StaffRequest::parse(
                    &body,
                    uri.path() == STAFF_ACCOUNTS,
                    uri.path() == STAFF_ASSIGNMENTS,
                )
                .map(direct::Query::Staff)
            }
            COMMISSION | JOB => {
                CommissionRequest::parse(&body, uri.path() == JOB).map(direct::Query::Commission)
            }
            EARNINGS | EXPORT => {
                EarningsRequest::parse(&body, uri.path() == EXPORT).map(direct::Query::Earnings)
            }
            TIMELINE => PaymentRequest::parse(&body).map(direct::Query::Timeline),
            path => {
                let request = if path == HISTORY {
                    RecordRequest::history(&body)
                } else {
                    RecordRequest::parse(&body, path == RECORD)
                };
                request.map(Box::new).map(direct::Query::Records)
            }
        };
        // The browser explicitly orders the job report by claim ID.
        // SQLx already uses this order within a job.
        let supported = uri.query().is_none()
            || (uri.path() == JOB && uri.query() == Some("order=claim_id.asc"));
        let Some(args) = args.filter(|_| supported) else {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        };
        let Ok(_permit) = capacity.try_acquire_owned() else {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_busy", id);
        };
        return match repository.direct_read(reader, authorization, args).await {
            Ok(output) => ([(header::CONTENT_TYPE, "application/json")], output).into_response(),
            Err(status) => api_error(status, "finance_unavailable", id),
        };
    }
    if uri.path() == OVERVIEW {
        #[derive(Default, serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            p_all: Option<bool>,
        }
        let args = if body.is_empty() {
            Some(Args::default())
        } else {
            serde_json::from_slice::<Args>(&body).ok()
        };
        let Some(args) = args.filter(|_| uri.query().is_none()) else {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        };
        let Ok(permit) = capacity.try_acquire_owned() else {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_busy", id);
        };
        #[cfg(feature = "finance-db")]
        if let Some(Extension(reader)) = direct_reader {
            let result = repository
                .direct_read(
                    &reader,
                    authorization,
                    direct::Query::Overview(args.p_all.unwrap_or_default()),
                )
                .await;
            return match result {
                Ok(output) => {
                    ([(header::CONTENT_TYPE, "application/json")], output).into_response()
                }
                Err(status) => api_error(status, "finance_unavailable", id),
            };
        }
        return match repository
            .overview(authorization, args.p_all.unwrap_or_default(), permit)
            .await
        {
            Ok(output) => ([(header::CONTENT_TYPE, "application/json")], output).into_response(),
            Err(status) => api_error(status, "finance_unavailable", id),
        };
    }
    if uri.query().is_some()
        || !(body.is_empty()
            || matches!(serde_json::from_slice::<serde_json::Value>(&body), Ok(serde_json::Value::Object(args)) if args.is_empty() || (args.len() == 1 && args.get("p_projection").and_then(|v|v.as_str())==Some("inputs"))))
    {
        return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
    }
    let Ok(permit) = capacity.try_acquire_owned() else {
        return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_busy", id);
    };
    #[cfg(feature = "finance-db")]
    if direct_dashboard.is_some() {
        let Some(Extension(reader)) = direct_reader else {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_unavailable", id);
        };
        return match repository
            .direct_read(&reader, authorization, direct::Query::Summary)
            .await
        {
            Ok(output) => ([(header::CONTENT_TYPE, "application/json")], output).into_response(),
            Err(status) => api_error(status, "finance_unavailable", id),
        };
    }
    let input = match repository.inputs(authorization).await {
        Ok(input) => input,
        Err(status) => return api_error(status, "finance_unavailable", id),
    };
    // Do not block the HTTP runtime while parsing and grouping large reports.
    match tokio::task::spawn_blocking(move || {
        let _hold = permit;
        luminovia_backend::dashboard::summarize(&input)
    })
    .await
    {
        Ok(Ok(output)) => ([(header::CONTENT_TYPE, "application/json")], output).into_response(),
        Ok(Err(_)) => api_error(StatusCode::BAD_GATEWAY, "invalid_finance_inputs", id),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "finance_unavailable", id),
    }
}
