use super::*;
use axum::{Json, routing::get};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use tokio::net::TcpListener;

const KEY: &str = "sb_publishable_fictional";

#[tokio::test]
async fn short_panel_bursts_wait_without_exceeding_active_capacity() {
    let slots = Arc::new(Semaphore::new(1));
    let wait = std::time::Duration::from_millis(200);
    let first = request_slot_for(slots.clone(), wait).await.unwrap();
    let next = tokio::spawn(request_slot_for(slots.clone(), wait));
    tokio::task::yield_now().await;
    assert!(!next.is_finished());
    assert_eq!(slots.available_permits(), 0);
    drop(first);
    let second = next.await.unwrap().unwrap();
    assert!(request_slot_for(slots.clone(), wait).await.is_none());
    drop(second);
    assert_eq!(slots.available_permits(), 1);
}

#[tokio::test]
async fn busy_error_sets_retry_after_header() {
    let response = busy_error("finance_busy", RequestId(42));
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        luminovia_domain::problem::PROBLEM_JSON
    );
    assert_eq!(response.headers()[header::RETRY_AFTER], "1");
    assert_eq!(response.headers()["x-request-id"], "42");
    let bytes = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        body,
        json!({
            "type": "urn:luminovia:problem:finance-busy",
            "title": "Service Unavailable",
            "status": 503,
            "detail": "finance_busy",
            "instance": "urn:luminovia:request:42",
            "error": "finance_busy",
            "code": "finance_busy",
            "message": "finance_busy",
            "request_id": 42
        })
    );
}

#[tokio::test]
async fn import_denial_links_the_visible_step_to_the_server_log() {
    let response = import_failure(
        luminovia_db::invoice_repository::ImportFailure::Denied("course_json_material"),
        RequestId(731),
    );
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        luminovia_domain::problem::PROBLEM_JSON
    );
    assert_eq!(response.headers()["x-request-id"], "731");
    let event = response
        .extensions()
        .get::<crate::api_log::ImportResult>()
        .unwrap();
    assert_eq!(event.step, Some("course_json_material"));
    let bytes = axum::body::to_bytes(response.into_body(), 2048)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["type"], "urn:luminovia:problem:42501");
    assert_eq!(body["title"], "Forbidden");
    assert_eq!(body["status"], 403);
    assert_eq!(body["detail"], "Insufficient privileges");
    assert_eq!(body["instance"], "urn:luminovia:request:731");
    assert_eq!(body["error"], "Insufficient privileges");
    assert_eq!(body["message"], "Insufficient privileges");
    assert_eq!(body["hint"], "request_id=731");
    assert_eq!(body["details"], "course_json_material");
    assert_eq!(body["code"], "42501");
    assert_eq!(body["request_id"], 731);
}

// Bind both sides to ephemeral loopback ports. Dropping each test runtime
// tears down its listeners, without configuring or calling a real account.
async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

#[test]
fn enabled_only_with_an_explicit_trusted_origin_and_publishable_key() {
    assert!(routes(None, None).is_ok());
    assert!(routes(None, Some(KEY.into())).is_err());
    assert!(routes(Some("https://db.example.test".into()), None).is_err());
    for key in [
        "",
        "sb_secret_fictional",
        "sb_publishable_",
        "sb_publishable_x\n",
        "service_role",
    ] {
        assert!(DashboardRepository::new("https://db.example.test", key).is_none());
    }
    for origin in [
        "http://example.test",
        "http://127.1",
        "http://localhost",
        "https://user:pass@example.test",
        "https://db.example.test/.",
        "https://db.example.test/path",
        "https://db.example.test/foo/../backend",
        "https://db.example.test//backend",
        "https://db.example.test/backend//",
        "https://db.example.test/backend/.",
        "https://db.example.test/backend?key=x",
        "https://db.example.test/%62ackend",
        "http://example.test/backend",
        "https://db.example.test?query",
        "https://db.example.test#token",
    ] {
        assert!(DashboardRepository::new(origin, KEY).is_none());
    }
    for origin in [
        "https://db.example.test/",
        "https://cms.luminovia.org/backend",
        "https://cms.luminovia.org/backend/",
        "http://[::1]:54321",
        "http://127.0.0.1:54321",
    ] {
        assert!(DashboardRepository::new(origin, KEY).is_some());
    }
}

const A: &str = "00000000-0000-4000-8000-000000000001";
const B: &str = "00000000-0000-4000-8000-000000000002";

fn credential(origin: &str, actor: &str, signature: &str) -> HeaderValue {
    let claims = json!({"sub":actor,"iss":format!("{origin}/auth/v1"),"aud":"authenticated",
        "role":"authenticated","session_id":actor,"exp":4102444800u64,"aal":"aal2"});
    let payload = URL_SAFE_NO_PAD.encode(claims.to_string());
    HeaderValue::from_str(&format!("Bearer fixture.{payload}.{signature}")).unwrap()
}

#[tokio::test]
async fn verifies_each_session_at_auth_and_never_relays_private_errors() {
    let auth = Router::new().route(
        "/auth/v1/user",
        get(|headers: HeaderMap| async move {
            assert_eq!(headers["apikey"], KEY);
            assert!(headers.get("cookie").is_none() && headers.get("x-role").is_none());
            let sig = headers["authorization"]
                .to_str()
                .unwrap()
                .rsplit('.')
                .next()
                .unwrap();
            let id = match sig {
                "a" => A,
                "b" => B,
                "expired" => return (StatusCode::UNAUTHORIZED, "private details").into_response(),
                "blocked" => return (StatusCode::FORBIDDEN, "private details").into_response(),
                "oversize" => return "x".repeat(8 * 1024 * 1024 + 1).into_response(),
                "redirect" => {
                    return (
                        StatusCode::TEMPORARY_REDIRECT,
                        [(header::LOCATION, "/other")],
                    )
                        .into_response();
                }
                "malformed" => return "private details".into_response(),
                _ => return (StatusCode::INTERNAL_SERVER_ERROR, "private details").into_response(),
            };
            Json(json!({"id":id,"aud":"authenticated","role":"authenticated","is_anonymous":false}))
                .into_response()
        }),
    );
    let origin = serve(auth).await;
    let repository = DashboardRepository::new(&origin, KEY).unwrap();
    for (actor, sig, amount) in [(A, "a", 12), (B, "b", 55)] {
        let session = repository
            .direct_session(credential(&origin, actor, sig))
            .await
            .unwrap();
        assert_eq!(session.actor.to_string(), actor);
        assert_eq!(session.session_id, actor);
        let row = json!({"kind":"lecturer","currency":"EUR","amount":amount,"accepted_gross":null,"organisation_id":null,"organisation_name":null});
        let projected =
            luminovia_domain::dashboard::summarize(json!([row, row]).to_string().as_bytes())
                .unwrap();
        let result: Value = serde_json::from_slice(&projected).unwrap();
        assert_eq!(result.as_array().unwrap().len(), 1);
        assert_eq!(result[0]["amount"].as_f64(), Some(2.0 * amount as f64));
    }
    for (sig, status) in [
        ("b", 401),
        ("expired", 401),
        ("blocked", 403),
        ("redirect", 502),
        ("malformed", 401),
        ("other", 502),
        ("oversize", 502),
    ] {
        assert_eq!(
            repository
                .direct_session(credential(&origin, A, sig))
                .await
                .err()
                .unwrap()
                .as_u16(),
            status,
            "{sig}"
        );
    }
}

#[test]
fn rejects_ambiguous_authority_and_untrusted_report_parameters() {
    let mut headers = HeaderMap::new();
    assert!(bearer(&headers).is_none());
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer first"),
    );
    assert!(bearer(&headers).unwrap().is_sensitive());
    headers.append(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer second"),
    );
    assert!(bearer(&headers).is_none());
    assert!(matches!(
        finance_query(ROUTE, b"{}"),
        Some(direct::Query::Summary { inputs: false })
    ));
    assert!(matches!(
        finance_query(ROUTE, br#"{"p_projection":"inputs"}"#),
        Some(direct::Query::Summary { inputs: true })
    ));
    assert!(finance_query(ROUTE, br#"{"p_projection":"other"}"#).is_none());
    assert!(matches!(
        finance_query(OVERVIEW, b"{}"),
        Some(direct::Query::Overview(false))
    ));
    assert!(matches!(
        finance_query(OVERVIEW, br#"{"p_all":true}"#),
        Some(direct::Query::Overview(true))
    ));
    assert!(finance_query(OVERVIEW, br#"{"user_id":"foreign"}"#).is_none());
    for end in [
        "2029-01-02",
        "2029-01-03",
        "2028-01-01",
        "2028-02-30",
        "2028-01-01T10:00:00Z",
    ] {
        let args = json!({"p_from":"2028-01-01","p_until":end,"p_projection":"confirmed"});
        assert_eq!(
            finance_query(FORECAST, args.to_string().as_bytes()).is_some(),
            end == "2029-01-02",
            "{end}"
        );
    }
}

#[tokio::test]
async fn maps_coursework_and_finance_size_and_conflict_contracts() {
    use luminovia_db::invoice_repository::ReadError as E;

    async fn decode(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        assert_eq!(
            resp.headers()[header::CONTENT_TYPE],
            luminovia_domain::problem::PROBLEM_JSON
        );
        let bytes = axum::body::to_bytes(resp.into_body(), 2048).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    for name in [
        "accounting_settlement_journal",
        "accounting_settlement_with_expenses",
    ] {
        let (status, body) = decode(operation_failure(
            &format!("/rest/v1/rpc/{name}"),
            E::TooLarge,
            RequestId(1),
        ))
        .await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{name}");
        assert_eq!(body["status"], 413, "{name}");
        assert_eq!(body["type"], "urn:luminovia:problem:pt413", "{name}");
        assert_eq!(body["code"], "PT413", "{name}");
        assert_eq!(body["detail"], "Request exceeds the allowed size", "{name}");
        assert_eq!(body["request_id"], 1, "{name}");
        assert_eq!(body["instance"], "urn:luminovia:request:1", "{name}");
    }

    for name in [
        "course_assignment_action",
        "course_peer_feedback_action",
        "unified_search",
    ] {
        let (status, body) = decode(operation_failure(
            &format!("/rest/v1/rpc/{name}"),
            E::TooLarge,
            RequestId(2),
        ))
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name}");
        assert_eq!(body["status"], 400, "{name}");
        assert_eq!(body["type"], "urn:luminovia:problem:54000", "{name}");
        assert_eq!(body["code"], "54000", "{name}");
        assert_eq!(body["detail"], "Request exceeds the allowed size", "{name}");
        assert_eq!(body["request_id"], 2, "{name}");
        assert_eq!(body["instance"], "urn:luminovia:request:2", "{name}");
    }

    for name in [
        "course_assignment_action",
        "course_peer_feedback_action",
        "review_company_invoice_intake",
        "lecturer_expense_action",
        "approve_invoice_exception",
        "revoke_invoice_exception",
        "approve_invoice_series_entry",
        "revoke_invoice_series_entry",
        "propose_invoice_series_correction",
        "withdraw_invoice_series_correction",
        "acknowledge_invoice_series_correction",
        "dispute_invoice_series_correction",
        "record_invoice_series_repayment",
        "void_invoice_series_repayment",
        "review_invoice",
        "record_invoice_payment",
        "void_invoice_payment",
        "register_customer_invoice",
        "register_customer_credit_note",
        "apply_customer_invoice_credit_note",
        "reverse_customer_invoice_credit_note",
        "record_customer_invoice_payment",
        "reverse_customer_invoice_payment",
        "record_customer_invoice_refund",
        "reverse_customer_invoice_refund",
        "apply_job_direct_edit",
        "save_internal_course_prices",
        "set_company_lecturer_block",
    ] {
        let (status, body) = decode(operation_failure(
            &format!("/rest/v1/rpc/{name}"),
            E::Conflict,
            RequestId(3),
        ))
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{name}");
        assert_eq!(body["status"], 409, "{name}");
        assert_eq!(body["type"], "urn:luminovia:problem:pt409", "{name}");
        assert_eq!(body["code"], "PT409", "{name}");
        assert_eq!(
            body["detail"], "Record changed. Reload before saving.",
            "{name}"
        );
        assert_eq!(body["request_id"], 3, "{name}");
        assert_eq!(body["instance"], "urn:luminovia:request:3", "{name}");
    }
}

#[tokio::test]
async fn too_large_maps_to_413_public_pwa_bad_request_to_400_and_direct_read_preserves_slugs() {
    use luminovia_db::invoice_repository::{EditError, ImportFailure, ReadError as E};

    async fn decode(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        assert_eq!(
            resp.headers()[header::CONTENT_TYPE],
            luminovia_domain::problem::PROBLEM_JSON
        );
        let bytes = axum::body::to_bytes(resp.into_body(), 2048).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    assert_eq!(
        DashboardRepository::status(E::TooLarge),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        DashboardRepository::status(E::Unavailable),
        StatusCode::SERVICE_UNAVAILABLE
    );

    for name in ["course_xapi_statements", "own_qualification_passport"] {
        let (status, body) = decode(operation_failure(
            &format!("/rest/v1/rpc/{name}"),
            E::TooLarge,
            RequestId(10),
        ))
        .await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{name}");
        assert_eq!(body["code"], "54000", "{name}");
        assert_eq!(body["request_id"], 10, "{name}");
    }

    let (status, body) = decode(operation_failure(
        "/rest/v1/rpc/other_op",
        E::TooLarge,
        RequestId(11),
    ))
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "body_too_large");

    let (status, body) = decode(import_failure(
        ImportFailure::Storage(E::TooLarge),
        RequestId(12),
    ))
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "body_too_large");

    let (status, body) = decode(editor_failure(
        EditError::Storage(E::TooLarge),
        RequestId(13),
    ))
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "body_too_large");

    let (status, body) = decode(public_error_response(E::BadRequest, RequestId(14))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_arguments");
    assert_eq!(body["request_id"], 14);

    let (status, body) = decode(public_error_response(E::TooLarge, RequestId(15))).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "body_too_large");

    let (status, body) = decode(public_error_response(E::Unavailable, RequestId(16))).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "portal_unavailable");

    assert_eq!(
        direct_read_error_slug(StatusCode::UNAUTHORIZED),
        "authentication_required"
    );
    assert_eq!(direct_read_error_slug(StatusCode::FORBIDDEN), "forbidden");
    assert_eq!(
        direct_read_error_slug(StatusCode::BAD_REQUEST),
        "invalid_arguments"
    );
    assert_eq!(
        direct_read_error_slug(StatusCode::CONFLICT),
        "revision_conflict"
    );
    assert_eq!(
        direct_read_error_slug(StatusCode::PAYLOAD_TOO_LARGE),
        "body_too_large"
    );
    assert_eq!(
        direct_read_error_slug(StatusCode::TOO_MANY_REQUESTS),
        "rate_limited"
    );
    assert_eq!(
        direct_read_error_slug(StatusCode::SERVICE_UNAVAILABLE),
        "finance_unavailable"
    );
}
