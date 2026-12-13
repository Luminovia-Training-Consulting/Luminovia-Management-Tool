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
        "https://db.example.test?query",
        "https://db.example.test#token",
    ] {
        assert!(DashboardRepository::new(origin, KEY).is_none());
    }
    for origin in [
        "https://db.example.test/",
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
