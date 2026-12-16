//! Exercise the operator's native transport, including its process exit status.
//! All traffic is confined to a disposable loopback learner record store.
#![cfg(all(unix, feature = "finance-db"))]

use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, Method, StatusCode, Uri, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, process::Command, time::timeout};

const ID: &str = "dfed4e67-baca-40e9-b46f-24ce26494578";
const USER: &str = "fictional-user";
const PASSWORD: &str = "fictional-password";

fn archive() -> Value {
    json!({"profile":"luminovia-lms-1","xapi_version":"1.0.3","statements":[{
        "id":ID,"timestamp":"2026-11-26T01:00:00Z",
        "actor":{"objectType":"Agent","account":{"homePage":"https://luminovia.org","name":"a".repeat(64)}},
        "verb":{"id":"http://adlnet.gov/expapi/verbs/completed"},
        "object":{"objectType":"Activity","id":format!("https://luminovia.org/xapi/activities/course/{}","b".repeat(64))},
        "result":{"completion":true}
    }]})
}

async fn deliver(endpoint: &str, data: &Value, expected: Option<Value>) {
    let file = tempfile::NamedTempFile::new().unwrap();
    serde_json::to_writer(file.as_file(), data).unwrap();
    let output = timeout(
        Duration::from_secs(8),
        Command::new(env!("CARGO_BIN_EXE_luminovia-maintenance"))
            .kill_on_drop(true)
            .env_clear()
            .env("LMS_XAPI_LRS_ENDPOINT", endpoint)
            .env("LMS_XAPI_LRS_USERNAME", USER)
            .env("LMS_XAPI_LRS_PASSWORD", PASSWORD)
            .arg("--xapi-deliver")
            .arg(file.path())
            .output(),
    )
    .await
    .expect("bounded delivery")
    .unwrap();
    assert_eq!(
        output.status.success(),
        expected
            .as_ref()
            .is_some_and(|receipt| receipt["failure"].is_null())
    );
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(!text.contains(PASSWORD) && !text.contains(USER) && !text.contains(ID));
    }
    match expected {
        Some(value) => assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            value
        ),
        None => assert!(
            output.stdout.is_empty(),
            "invalid input should not issue a receipt"
        ),
    }
}

#[tokio::test]
async fn retries_reuse_id_credentials_and_payload_and_reject_duplicate_ids_before_delivery() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/lrs", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    let app = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let log = log.clone();
            async move {
                let mut rows = log.lock().unwrap();
                rows.push((method, uri, headers, body));
                if rows.len() == 1 {
                    StatusCode::SERVICE_UNAVAILABLE
                } else {
                    StatusCode::NO_CONTENT
                }
            }
        },
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let data = archive();
    for retries in [1, 0] {
        deliver(
            &endpoint,
            &data,
            Some(json!({"submitted":1,"retries":retries,"pending":0,"failure":null})),
        )
        .await;
    }
    let mut invalid = data.clone();
    invalid["statements"]
        .as_array_mut()
        .unwrap()
        .push(data["statements"][0].clone());
    deliver(&endpoint, &invalid, None).await;
    server.abort();
    let rows = requests.lock().unwrap();
    assert_eq!(rows.len(), 3);
    let auth = format!("Basic {}", STANDARD.encode(format!("{USER}:{PASSWORD}")));
    for (method, uri, headers, body) in rows.iter() {
        assert_eq!(method, &Method::PUT);
        assert_eq!(uri.to_string(), format!("/lrs/statements?statementId={ID}"));
        assert_eq!(headers[header::AUTHORIZATION], auth.as_str());
        assert_eq!(headers["x-experience-api-version"], "1.0.3");
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(
            serde_json::from_slice::<Value>(body).unwrap(),
            data["statements"][0]
        );
        assert_eq!(body, &rows[0].3);
    }
}

#[tokio::test]
async fn redirects_and_conflicts_are_final_and_plain_http_is_local_only() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/lrs", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    let app = Router::new().fallback(move |uri: Uri| {
        let log = log.clone();
        async move {
            let mut rows = log.lock().unwrap();
            rows.push(uri);
            let code = if rows.len() == 1 {
                StatusCode::FOUND
            } else {
                StatusCode::CONFLICT
            };
            (code, [(header::LOCATION, "/unapproved")])
        }
    });
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let data = archive();
    for failure in [302, 409] {
        deliver(
            &endpoint,
            &data,
            Some(json!({"submitted":0,"retries":0,"pending":1,"failure":failure})),
        )
        .await;
    }
    // Outside the explicit HTTP allowlist but still loopback even on a regression.
    deliver("http://127.0.0.2:1/lrs", &data, None).await;
    server.abort();
    let rows = requests.lock().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|uri| uri.path() == "/lrs/statements"));
}
