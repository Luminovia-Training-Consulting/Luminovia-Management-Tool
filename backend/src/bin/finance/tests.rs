use super::*;
use axum::{Json, routing::post};
use serde_json::{Value, json};
use tokio::net::TcpListener;

const KEY: &str = "sb_publishable_fictional";

// Bind both sides to ephemeral loopback ports. Dropping each test runtime
// tears down its listeners, without configuring or calling a real account.
async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

async fn start(upstream: Router) -> (reqwest::Client, String) {
    let origin = serve(upstream).await;
    let app = routes(Some(origin.into()), Some(KEY.into())).unwrap();
    let url = serve(crate::router(app)).await;
    (
        reqwest::Client::builder().no_proxy().build().unwrap(),
        format!("{url}{ROUTE}"),
    )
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

#[tokio::test]
async fn forwards_only_caller_authority_and_aggregates_inputs_without_crossing_sessions() {
    let upstream = Router::new().route(ROUTE, post(|headers: HeaderMap, Json(args): Json<Value>| async move {
        assert_eq!(args, json!({"p_projection":"inputs"}));
        assert_eq!(headers["apikey"], KEY);
        assert!(headers.get("cookie").is_none());
        assert!(headers.get("x-role").is_none());
        let amount = match headers[header::AUTHORIZATION].to_str().unwrap() {
            "Bearer person-a" => 12,
            "Bearer person-b" => 55,
            _ => panic!("unexpected caller"),
        };
        let row = json!({"kind":"lecturer","currency":"EUR","amount":amount,"accepted_gross":null,"organisation_id":null,"organisation_name":null});
        Json(json!([row,row]))
    }));
    let (client, url) = start(upstream).await;
    for (actor, total) in [("person-a", 24.0), ("person-b", 110.0)] {
        let response = client
            .post(&url)
            .bearer_auth(actor)
            .header("apikey", "wrong")
            .header("cookie", "ignored")
            .header("x-role", "ignored")
            .json(&if actor == "person-a" {
                json!({})
            } else {
                json!({"p_projection":"inputs"})
            })
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body = response.json::<Value>().await.unwrap();
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["amount"].as_f64(), Some(total));
        assert_eq!(body[0]["kind"], "lecturer");
    }
}

#[tokio::test]
async fn rejects_caller_parameters_and_never_relays_upstream_error_bodies() {
    let upstream = Router::new()
        .route(
            ROUTE,
            post(|headers: HeaderMap| async move {
                let status = match headers[header::AUTHORIZATION].to_str().unwrap() {
                    "Bearer expired" => StatusCode::UNAUTHORIZED,
                    "Bearer blocked" => StatusCode::FORBIDDEN,
                    "Bearer redirect" => StatusCode::TEMPORARY_REDIRECT,
                    "Bearer malformed" => StatusCode::OK,
                    _ => StatusCode::INTERNAL_SERVER_ERROR,
                };
                (
                    status,
                    [(header::LOCATION, "/other")],
                    "private server details",
                )
            }),
        )
        .route("/other", post(|| async { "[]" }));
    let (client, url) = start(upstream).await;
    for (request, status) in [
        (client.get(&url), StatusCode::METHOD_NOT_ALLOWED),
        (client.post(&url), StatusCode::UNAUTHORIZED),
        (
            client.post(&url).bearer_auth("abc").bearer_auth("xyz"),
            StatusCode::UNAUTHORIZED,
        ),
        (
            client
                .post(&url)
                .bearer_auth("abc")
                .json(&json!({"p_projection":"other"})),
            StatusCode::BAD_REQUEST,
        ),
        (
            client.post(format!("{url}?select=*")).bearer_auth("abc"),
            StatusCode::BAD_REQUEST,
        ),
        (
            client.post(&url).bearer_auth("expired"),
            StatusCode::UNAUTHORIZED,
        ),
        (
            client.post(&url).bearer_auth("blocked"),
            StatusCode::FORBIDDEN,
        ),
        (
            client.post(&url).bearer_auth("redirect"),
            StatusCode::BAD_GATEWAY,
        ),
        (
            client.post(&url).bearer_auth("malformed"),
            StatusCode::BAD_GATEWAY,
        ),
        (
            client.post(&url).bearer_auth("other"),
            StatusCode::BAD_GATEWAY,
        ),
    ] {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), status);
        assert!(
            !response
                .text()
                .await
                .unwrap()
                .contains("private server details")
        );
    }
}

#[tokio::test]
async fn rejects_an_oversized_snapshot_even_if_valid_json() {
    let upstream = Router::new().route(
        ROUTE,
        post(|| async { format!("[]{}", " ".repeat(8 * 1024 * 1024)) }),
    );
    let (client, url) = start(upstream).await;
    let response = client.post(url).bearer_auth("person").send().await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn invoice_snapshot_uses_exact_scope_and_refuses_partial_totals() {
    const OWNER: &str = "00000000-0000-0000-0000-000000000001";
    const SECOND: &str = "00000000-0000-0000-0000-000000000002";
    const THIRD: &str = "00000000-0000-0000-0000-000000000003";
    async fn records(headers: HeaderMap, uri: Uri) -> Response {
        assert_eq!(headers["prefer"], "count=exact");
        assert_eq!(headers["apikey"], KEY);
        let query = uri.query().unwrap();
        for filter in [
            "entries.voided_at=is.null",
            "last_entry.voided_at=is.null",
            "last_entry.limit=1",
            "entries.order=id.asc",
            "last_entry.order=id.desc",
            "amount%3A%3Atext",
        ] {
            assert!(query.contains(filter));
        }
        let caller = headers[header::AUTHORIZATION].to_str().unwrap();
        assert_eq!(
            query.contains(&format!("user_id=eq.{OWNER}")),
            caller == "Bearer own"
        );
        let range = match caller {
            "Bearer staff" | "Bearer own" => "0-1/2",
            "Bearer capped" => "0-1/3000",
            _ => return StatusCode::FORBIDDEN.into_response(),
        };
        let row = json!({"id":OWNER,"user_id":OWNER,"status":"approved","issued_on":"2027-01-03","currency":"EUR","total_amount":"3000.10","entries":[{"id":OWNER,"amount":"2000.00"},{"id":SECOND,"amount":"0.09"}],"last_entry":[{"id":SECOND}],"labels":["A"]});
        let mut other = row.clone();
        other["id"] = json!(SECOND);
        if caller != "Bearer own" {
            other["user_id"] = json!(SECOND);
        }
        other["status"] = json!("cancelled");
        other["entries"] = json!([{"id":THIRD,"amount":"0.01"}]);
        other["last_entry"] = json!([{"id":THIRD}]);
        ([("content-range", range)], Json(json!([row, other]))).into_response()
    }
    let upstream = Router::new()
        .route(
            "/auth/v1/user",
            axum::routing::get(|headers: HeaderMap| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer own");
                Json(json!({"id":OWNER}))
            }),
        )
        .route("/rest/v1/invoices", axum::routing::get(records))
        .route(
            OVERVIEW,
            post(|headers: HeaderMap, Json(args): Json<Value>| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer capped");
                assert_eq!(args, json!({"p_all":true}));
                Json(json!({"labels":["complete"],"months":[],"totals":[]}))
            }),
        );
    let (client, url) = start(upstream).await;
    let url = url.replace(ROUTE, OVERVIEW);
    let read = |token: &str| {
        client
            .post(&url)
            .bearer_auth(token)
            .json(&json!({"p_all":true}))
            .send()
    };
    let result = read("staff").await.unwrap().json::<Value>().await.unwrap();
    assert_eq!(
        result["totals"],
        json!([{"currency":"EUR","invoiced":"3000.10","paid":"2000.10","outstanding":"1000.01"}])
    );
    let own = client
        .post(&url)
        .bearer_auth("own")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(own, result);
    assert_eq!(result["months"][0]["month"], "2027-01");
    assert_eq!(result["labels"], json!(["A"]));
    assert_eq!(
        read("capped").await.unwrap().json::<Value>().await.unwrap()["labels"],
        json!(["complete"])
    );
    assert_eq!(
        read("denied").await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        client
            .post(&url)
            .bearer_auth("staff")
            .json(&json!({"user_id":"forged"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn forecast_calculates_only_priced_margin_and_keeps_scope() {
    let (client,url)=start(Router::new().route(FORECAST,post(|headers:HeaderMap,Json(args):Json<Value>|async move{
        assert_eq!(headers["apikey"],KEY);
        assert_eq!(args["p_projection"],"browser_confirmed");
        let gross=match headers[header::AUTHORIZATION].to_str().unwrap(){
            "Bearer admin"=>true,
            "Bearer limited"=>false,
            _=>return (StatusCode::FORBIDDEN,"private details").into_response(),
        };
        Json(json!({"from":args["p_from"],"until":args["p_until"],"pipeline_probability":0,
            "gross_authorized":gross,"payment_basis":"lecturer_invoice_payment_records",
            "months":[{"currency":"EUR","accepted_gross_known":gross.then_some(100.01),"accepted_lecturer_cost":200,
            "accepted_margin_known":null,"priced_lecturer_cost":gross.then_some(110.02)}]})).into_response()
    }))).await;
    let url = url.replace(ROUTE, FORECAST);
    let request = |actor: &str, end: &str| {
        client
            .post(&url)
            .bearer_auth(actor)
            .json(&json!({
                "p_from":"2028-01-01","p_until":end,"p_projection":"confirmed"
            }))
            .send()
    };
    for (actor, margin) in [("admin", json!(-10.01)), ("limited", Value::Null)] {
        let result = request(actor, "2029-01-02").await.unwrap();
        assert_eq!(result.status(), StatusCode::OK);
        let report = result.json::<Value>().await.unwrap();
        let row = &report["months"][0];
        assert_eq!(row["accepted_margin_known"], margin);
        assert!(row.get("priced_lecturer_cost").is_none());
        assert_eq!(row["accepted_lecturer_cost"], 200);
    }
    let denied = request("other", "2028-03-01").await.unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert!(!denied.text().await.unwrap().contains("private details"));
    for end in [
        "2029-01-03",
        "2028-01-01",
        "2028-02-30",
        "2028-01-01T10:00:00Z",
    ] {
        assert_eq!(
            request("admin", end).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
    }
}
