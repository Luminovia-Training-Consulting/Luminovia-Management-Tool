//! In the database-backed binary Supabase verifies the session. All business
//! requests use the scoped Rust repository, even when a connection fails.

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
const PREP_CARDS: &str = "/rest/v1/rpc/course_card_readiness";
#[cfg(feature = "finance-db")]
const PREP_OVERVIEW: &str = "/rest/v1/rpc/course_readiness_overview";
#[cfg(feature = "finance-db")]
const PREP_NEXT: &str = "/rest/v1/rpc/dashboard_next_course_preparation";
#[cfg(feature = "finance-db")]
const SAVE_DELIVERY: &str = "/rest/v1/rpc/save_training_delivery";
#[cfg(feature = "finance-db")]
const SAVE_VENUE: &str = "/rest/v1/rpc/save_training_venue";
#[cfg(feature = "finance-db")]
const DELIVERY: &str = "/rest/v1/rpc/training_delivery_view";
#[cfg(feature = "finance-db")]
const OFFER_DELIVERY: &str = "/rest/v1/rpc/training_offer_delivery";
#[cfg(feature = "finance-db")]
const TRAINING: &str = "/rest/v1/rpc/training_control_center";
#[cfg(feature = "finance-db")]
const ASSIGNMENT_EXPORT: &str = "/rest/v1/rpc/assignment_finance_export";
#[cfg(feature = "finance-db")]
const RECONCILE: &str = "/rest/v1/rpc/assignment_finance_reconciliation";
#[cfg(feature = "finance-db")]
const COMPANY_SETTLEMENT: &str = "/rest/v1/rpc/accounting_company_settlement";
#[cfg(feature = "finance-db")]
const EXCEPTIONS: &str = "/rest/v1/rpc/finance_pending_invoice_exceptions";
#[cfg(feature = "finance-db")]
const LEARNING_ACCESS: &str = "/rest/v1/rpc/learning_analytics_access";
#[cfg(feature = "finance-db")]
const ANALYTICS_ACCESS: &str = "/rest/v1/rpc/analytics_access";
#[cfg(feature = "finance-db")]
const CUSTOMER_SETTLEMENT: &str = "/rest/v1/rpc/accounting_customer_settlement";
#[cfg(feature = "finance-db")]
const CONTROL: &str = "/rest/v1/rpc/control_center";
#[cfg(feature = "finance-db")]
const LEARNING_REPORT: &str = "/rest/v1/rpc/learning_analytics_report";
#[cfg(feature = "finance-db")]
const ANALYTICS_REPORT: &str = "/rest/v1/rpc/analytics_report";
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
#[cfg(feature = "finance-db")]
use luminovia_backend::invoice_repository::{
    CATALOGUE_ROUTES, EDITOR_ROUTES, EXCHANGE_ROUTES, ExchangeRequest, FRAMEWORK_ROUTES,
    FrameworkRequest, IMPORT_ROUTES, PRICING_ROUTES, PortalRequest, PricingRequest, WORK_ROUTES,
    WorkRequest,
};
#[cfg(feature = "finance-db")]
fn fixed_routes() -> impl Iterator<Item = &'static &'static str> {
    READER_ROUTES
        .iter()
        .chain(WORK_ROUTES)
        .chain(PRICING_ROUTES)
        .chain(EXCHANGE_ROUTES)
        .chain(IMPORT_ROUTES)
        .chain(FRAMEWORK_ROUTES)
        .chain(EDITOR_ROUTES)
}
#[cfg(feature = "finance-db")]
fn direct_routes() -> impl Iterator<Item = &'static &'static str> {
    fixed_routes().chain(PortalRequest::paths())
}
#[cfg(feature = "finance-db")]
const READER_ROUTES: &[&str] = &[
    PREP_CARDS,
    PREP_OVERVIEW,
    PREP_NEXT,
    DELIVERY,
    OFFER_DELIVERY,
    SAVE_DELIVERY,
    SAVE_VENUE,
    TRAINING,
    ASSIGNMENT_EXPORT,
    RECONCILE,
    COMPANY_SETTLEMENT,
    EXCEPTIONS,
    LEARNING_ACCESS,
    ANALYTICS_ACCESS,
    CUSTOMER_SETTLEMENT,
    CONTROL,
    LEARNING_REPORT,
    ANALYTICS_REPORT,
    STAFF_ACCOUNTS,
    STAFF_REPORT,
    STAFF_ASSIGNMENTS,
    COMMISSION,
    JOB,
    EARNINGS,
    EXPORT,
    TIMELINE,
    HISTORY,
    RECORD,
    RECORDS,
];
const OVERVIEW: &str = "/rest/v1/rpc/invoice_history_overview";
const ROUTE: &str = "/rest/v1/rpc/dashboard_financial_summary";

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
        #[cfg(feature = "finance-db")]
        if enabled {
            return Err("The native backend requires dedicated invoice database settings");
        }
        return Ok(router);
    }
    if !enabled {
        return Err("Invoice database requires finance authentication");
    }
    #[cfg(feature = "finance-db")]
    {
        let mut repository = direct::connect(config.clone()).await?;
        if let [Some(login), Some(secret)] = xapi {
            let [socket, db, _, _] = config.clone();
            let options = crate::storage::options(
                [socket, db, Some(login), Some(secret)],
                "Invalid xAPI identity configuration",
            )?;
            repository = repository
                .with_xapi_key(options)
                .await
                .map_err(|_| "Could not initialize xAPI identity storage")?;
        }
        if let [Some(login), Some(secret)] = review {
            let [socket, db, _, _] = config.clone();
            let options = crate::storage::options(
                [socket, db, Some(login), Some(secret)],
                "Invalid dependency review configuration",
            )?;
            repository = repository
                .with_deletion(options)
                .await
                .map_err(|_| "Could not initialize dependency review")?;
        }
        if let [Some(login), Some(secret)] = keys {
            let [socket, db, _, _] = config.clone();
            let options = crate::storage::options(
                [socket, db, Some(login), Some(secret)],
                "Invalid content key configuration",
            )?;
            repository = repository
                .with_chat_keys(options)
                .await
                .map_err(|_| "Could not initialize content key storage")?;
        }
        if let [Some(login), Some(secret)] = command {
            let [socket, db, _, _] = config;
            repository = repository
                .with_commands(direct::connect([socket, db, Some(login), Some(secret)]).await?);
        }
        Ok(router.layer(Extension(repository)))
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
            let router =
                direct_routes().fold(router, |router, &path| router.route(path, any(summary)));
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

#[cfg(feature = "finance-db")]
fn rpc_failure(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        axum::Json(serde_json::json!({"code":code,"message":message,"details":null,"hint":null})),
    )
        .into_response()
}
#[cfg(feature = "finance-db")]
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
#[cfg(feature = "finance-db")]
fn operation_failure(
    path: &str,
    error: luminovia_backend::invoice_repository::ReadError,
    id: RequestId,
) -> Response {
    use luminovia_backend::invoice_repository::ReadError as E;
    let name = path.strip_prefix("/rest/v1/rpc/").unwrap_or("");
    let status = DashboardRepository::status(error);
    let (code, message) = match (error, name) {
        (E::AcademyCourseUnpublished, _) => return (status, axum::Json(serde_json::json!({"code":"PT409","message":"Publish the course before enrolling participants","details":"academy_course_unpublished","hint":null}))).into_response(),
        (E::AcademyCourseCapacityReached, _) => return (status, axum::Json(serde_json::json!({"code":"PT409","message":"Course capacity reached","details":"academy_course_capacity_reached","hint":null}))).into_response(),
        (E::AcademySeatLimit, _) => return (status, axum::Json(serde_json::json!({"code":"PT409","message":"Academy seat limit reached","details":"academy_seat_limit","hint":null}))).into_response(),
        (E::Conflict, "platform_json_plan") => ("PT409","Plan changed. Reload before saving."),
        (E::BadRequest, "platform_json_plan" | "own_qualification_passport") => ("22023","Invalid request"),
        (E::TooLarge, "own_qualification_passport") => ("54000","Request exceeds the allowed size"),
        (E::InvoiceReviewRequired, _) => ("22023", "invoice_review_required"),
        (E::InvoiceNotReady, _) => ("22023", "invoice_not_ready"),
        (E::InvoiceNumberConflict, _) => ("23505", "invoices_user_id_number_key"),
        (E::ActiveInvoice, _) => ("23505", "one_active_invoice_per_claim"),
        (E::ExistingCourse, _) => ("PT409", "course_json_existing_match"),
        (E::PasswordSetup, _) => ("PT428", "Personal password setup required"),
        (E::AuthenticatorRequired, _) => ("PT412", "Authenticator verification required"),
        (E::Denied, _) => ("42501", "Access denied"),
        (E::Conflict, "reserve_academy_account" | "academy_reserve_invitation_delivery_retry") =>
            ("PT409","Account reservation changed"),
        (E::Conflict, "reserve_account_creation" | "reserve_company_participant_invitation" |
         "reserve_class_participant_invitation" | "reserve_participant_account_creation" |
         "reserve_invitation" | "reserve_account_invitation" | "reserve_invitation_delivery_retry") =>
            ("40001","Account reservation changed"),
        (E::RateLimited, "add_resource_comment" | "reserve_account_creation") => ("54000", "Request rate limit reached"),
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
        (E::Conflict, _) if CATALOGUE_ROUTES.contains(&path) || name.starts_with("submit_") => {
            ("PT409", "Record changed. Reload before saving.")
        }
        (E::FinancialReview, "report_assignment_sick_day") => {
            return rpc_failure(
                StatusCode::BAD_REQUEST,
                "22023",
                "emergency_financial_review_required",
            );
        }
        (E::Conflict, _) => return api_error(status, "revision_conflict", id),
        (E::BadRequest, _) => return api_error(status, "invalid_arguments", id),
        _ => return api_error(status, "finance_unavailable", id),
    };
    rpc_failure(status, code, message)
}
async fn summary(
    State((repository, capacity)): State<(DashboardRepository, Arc<Semaphore>)>,
    Extension(id): Extension<RequestId>,
    #[cfg(feature = "finance-db")] direct_reader: Option<
        Extension<luminovia_backend::invoice_repository::InvoiceRepository>,
    >,
    (method, uri): (Method, Uri),
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    #[cfg(feature = "finance-db")]
    let requires_reader =
        PortalRequest::contains(uri.path()) || fixed_routes().any(|&p| p == uri.path());
    #[cfg(feature = "finance-db")]
    if direct_reader.is_none() {
        return api_error(StatusCode::NOT_FOUND, "not_found", id);
    }
    #[cfg(not(feature = "finance-db"))]
    let mail_read = false;
    #[cfg(feature = "finance-db")]
    let mail_read = requires_reader
        && uri.path() == "/rest/v1/rpc/mail_delivery_failures"
        && method == Method::GET
        && body.is_empty()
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
        );
    let probe_read = cfg!(feature = "finance-db")
        && bootstrap
        && matches!(method, Method::GET | Method::HEAD)
        && body.is_empty()
        && (pwa || uri.query().is_none());
    #[cfg(feature = "finance-db")]
    let body = if pwa && probe_read {
        let Some(json) =
            luminovia_backend::invoice_repository::PwaRequest::get_body(uri.path(), uri.query())
        else {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        };
        Bytes::from(json)
    } else if pwa && uri.query().is_some() {
        return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
    } else {
        body
    };
    if brand && !probe_read || method != Method::POST && !mail_read && !probe_read {
        let mut response = api_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", id);
        response.headers_mut().insert(
            header::ALLOW,
            HeaderValue::from_static(if brand {
                "GET, HEAD"
            } else if bootstrap {
                "GET, HEAD, POST"
            } else {
                "POST"
            }),
        );
        return response;
    }
    #[cfg(feature = "finance-db")]
    if (brand || pwa || uri.path() == "/rest/v1/rpc/installation_capabilities")
        && repository.public_probe(&headers)
        && let Some(Extension(reader)) = direct_reader.as_ref()
    {
        if !pwa
            && (uri.query().is_some()
                || (!body.is_empty()
                    && !serde_json::from_slice::<serde_json::Value>(&body)
                        .is_ok_and(|v| v.as_object().is_some_and(|o| o.is_empty()))))
        {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        }
        let Ok(_permit) = capacity.try_acquire_owned() else {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "portal_busy", id);
        };
        let content = if pwa {
            reader.public_pwa(uri.path(), &body).await
        } else if brand {
            reader.public_branding(uri.path(), &body).await
        } else {
            reader.public_installation_capabilities().await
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
            Err(_) => api_error(StatusCode::SERVICE_UNAVAILABLE, "portal_unavailable", id),
        };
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
        let Ok(_permit) = capacity.try_acquire_owned() else {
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
        #[cfg(feature = "finance-db")]
        return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_unavailable", id);
        #[cfg(not(feature = "finance-db"))]
        {
            let input = match repository.forecast(authorization, args.arguments()).await {
                Ok(bytes) => bytes,
                Err(status) => return api_error(status, "finance_unavailable", id),
            };
            return match tokio::task::spawn_blocking(move || {
                let _hold = _permit;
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
    }
    #[cfg(feature = "finance-db")]
    if requires_reader && let Some(Extension(reader)) = direct_reader.as_ref() {
        if IMPORT_ROUTES.contains(&uri.path()) || EDITOR_ROUTES.contains(&uri.path()) {
            if uri.query().is_some() {
                return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
            }
            let Ok(_permit) = capacity.try_acquire_owned() else {
                return api_error(StatusCode::SERVICE_UNAVAILABLE, "import_busy", id);
            };
            let session = match repository.direct_session(authorization).await {
                Ok(session) => session,
                Err(status) => return api_error(status, "authentication_required", id),
            };
            if EDITOR_ROUTES.contains(&uri.path()) {
                return match reader.edit_course(session, uri.path(), &body).await {
                    Ok(data) => {
                        ([(header::CONTENT_TYPE, "application/json")], data).into_response()
                    }
                    Err(error) => editor_failure(error, id),
                };
            }
            return match reader.import_company(session, uri.path(), &body).await {
                Ok(data) => ([(header::CONTENT_TYPE, "application/json")], data).into_response(),
                Err(error) => import_failure(error, id),
            };
        }
        use luminovia_backend::invoice_repository::{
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
            PREP_CARDS => luminovia_backend::invoice_repository::PreparationRequest::cards(&body)
                .map(direct::Query::Preparation),
            PREP_OVERVIEW => {
                luminovia_backend::invoice_repository::PreparationRequest::overview(&body)
                    .map(direct::Query::Preparation)
            }
            PREP_NEXT => luminovia_backend::invoice_repository::PreparationRequest::next(&body)
                .map(direct::Query::Preparation),
            SAVE_DELIVERY | SAVE_VENUE => {
                luminovia_backend::invoice_repository::DeliveryRequest::edit(
                    &body,
                    uri.path() == SAVE_VENUE,
                )
                .map(direct::Query::Delivery)
            }
            DELIVERY | OFFER_DELIVERY => {
                luminovia_backend::invoice_repository::DeliveryRequest::parse(
                    &body,
                    uri.path() == OFFER_DELIVERY,
                )
                .map(direct::Query::Delivery)
            }
            TRAINING => luminovia_backend::invoice_repository::TrainingRequest::parse(&body)
                .map(direct::Query::Training),
            ASSIGNMENT_EXPORT => {
                luminovia_backend::invoice_repository::AssignmentExport::parse(&body)
                    .map(direct::Query::AssignmentExport)
            }
            RECONCILE => luminovia_backend::invoice_repository::ReconcileRequest::parse(&body)
                .map(direct::Query::Reconcile),
            COMPANY_SETTLEMENT | CUSTOMER_SETTLEMENT => {
                luminovia_backend::invoice_repository::SettlementRequest::parse(
                    &body,
                    uri.path() == COMPANY_SETTLEMENT,
                )
                .map(direct::Query::Settlement)
            }
            EXCEPTIONS | CONTROL => luminovia_backend::invoice_repository::ControlRequest::parse(
                &body,
                uri.path() == EXCEPTIONS,
            )
            .map(direct::Query::Control),
            LEARNING_ACCESS | LEARNING_REPORT => {
                luminovia_backend::invoice_repository::LearningRequest::parse(
                    &body,
                    uri.path() == LEARNING_ACCESS,
                )
                .map(direct::Query::Learning)
            }
            ANALYTICS_ACCESS | ANALYTICS_REPORT => {
                luminovia_backend::invoice_repository::AnalyticsRequest::parse(
                    &body,
                    uri.path() == ANALYTICS_ACCESS,
                )
                .map(direct::Query::Analytics)
            }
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
        // The browser explicitly orders the job report by claim ID.
        // SQLx already uses this order within a job.
        let supported = uri.query().is_none()
            || (pwa && probe_read)
            || FRAMEWORK_ROUTES.contains(&uri.path())
            || (uri.path() == JOB && uri.query() == Some("order=claim_id.asc"));
        let Some(args) = args.filter(|_| supported) else {
            return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
        };
        let Ok(_permit) = capacity.try_acquire_owned() else {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_busy", id);
        };
        let session = match repository.direct_session(authorization).await {
            Ok(s) => s,
            Err(status) => return api_error(status, "authentication_required", id),
        };
        let result = DashboardRepository::run(reader, session, args).await;
        return match result {
            Ok(_) if no_content(uri.path()) => StatusCode::NO_CONTENT.into_response(),
            Ok(output) => (
                [
                    (header::CONTENT_TYPE, "application/json"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                output,
            )
                .into_response(),
            Err(error) => operation_failure(uri.path(), error, id),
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
        let Ok(_permit) = capacity.try_acquire_owned() else {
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
        #[cfg(feature = "finance-db")]
        return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_unavailable", id);
        #[cfg(not(feature = "finance-db"))]
        {
            return match repository
                .overview(authorization, args.p_all.unwrap_or_default(), _permit)
                .await
            {
                Ok(output) => {
                    ([(header::CONTENT_TYPE, "application/json")], output).into_response()
                }
                Err(status) => api_error(status, "finance_unavailable", id),
            };
        }
    }
    if uri.query().is_some()
        || !(body.is_empty()
            || matches!(serde_json::from_slice::<serde_json::Value>(&body), Ok(serde_json::Value::Object(args)) if args.is_empty() || (args.len() == 1 && args.get("p_projection").and_then(|v|v.as_str())==Some("inputs"))))
    {
        return api_error(StatusCode::BAD_REQUEST, "invalid_arguments", id);
    }
    let Ok(_permit) = capacity.try_acquire_owned() else {
        return api_error(StatusCode::SERVICE_UNAVAILABLE, "finance_busy", id);
    };
    #[cfg(feature = "finance-db")]
    {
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
    #[cfg(not(feature = "finance-db"))]
    {
        let input = match repository.inputs(authorization).await {
            Ok(input) => input,
            Err(status) => return api_error(status, "finance_unavailable", id),
        };
        // Do not block the HTTP runtime while parsing and grouping large reports.
        match tokio::task::spawn_blocking(move || {
            let _hold = _permit;
            luminovia_backend::dashboard::summarize(&input)
        })
        .await
        {
            Ok(Ok(output)) => {
                ([(header::CONTENT_TYPE, "application/json")], output).into_response()
            }
            Ok(Err(_)) => api_error(StatusCode::BAD_GATEWAY, "invalid_finance_inputs", id),
            Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "finance_unavailable", id),
        }
    }
}

#[cfg(feature = "finance-db")]
fn import_failure(
    error: luminovia_backend::invoice_repository::ImportFailure,
    id: RequestId,
) -> Response {
    use luminovia_backend::invoice_repository::{ImportFailure as F, ReadError};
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
        F::Storage(_) => {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "import_unavailable", id);
        }
    };
    (
        status,
        axum::Json(
            serde_json::json!({"code":code,"message":message,"details":details,"hint":null}),
        ),
    )
        .into_response()
}

#[cfg(feature = "finance-db")]
fn editor_failure(
    error: luminovia_backend::invoice_repository::EditError,
    id: RequestId,
) -> Response {
    use luminovia_backend::invoice_repository::{EditError as E, ReadError};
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
        E::Storage(_) => {
            return api_error(StatusCode::SERVICE_UNAVAILABLE, "course_unavailable", id);
        }
    };
    (
        status,
        axum::Json(serde_json::json!({"code":code,"message":message,"details":null,"hint":null})),
    )
        .into_response()
}
