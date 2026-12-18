use super::*;
use axum::http::HeaderValue;
use luminovia_backend::hex::encode_lower;
use luminovia_backend::identifiers::random_uuid_v4;
use tempfile::TempDir;

const SECRET: &str = "abababababababababababababababababababababababababababababababab";

fn sign_webhook(payload: &Value, secret: &str, now_ms: i64) -> (Vec<u8>, HeaderMap) {
    let ts = (now_ms / 1000).to_string();
    let body = payload.to_string().into_bytes();
    let key = decode_hex_bytes(secret).unwrap();
    let mut mac = HmacSha256::new_from_slice(&key).unwrap();
    mac.update(ts.as_bytes());
    mac.update(b".");
    mac.update(&body);
    let sig = encode_lower(&mac.finalize().into_bytes());
    let mut headers = HeaderMap::new();
    headers.insert("content-type", HeaderValue::from_static("application/json"));
    headers.insert(
        "x-luminovia-event-id",
        HeaderValue::from_str(payload["id"].as_str().unwrap()).unwrap(),
    );
    headers.insert("x-luminovia-timestamp", HeaderValue::from_str(&ts).unwrap());
    headers.insert(
        "x-luminovia-signature",
        HeaderValue::from_str(&format!("v1={sig}")).unwrap(),
    );
    (body, headers)
}

#[test]
fn verifier_uses_raw_bytes_timestamp_and_matching_event_id() {
    let now = 1_795_256_000_000i64;
    let payload = json!({
        "id": "11111111-2222-3333-4444-555555555555",
        "type": "course.schedule_changed",
        "version": 1,
        "occurred_at": "2026-11-21T10:00:00+00:00",
        "course_id": "55555555-4444-3333-2222-111111111111"
    });
    let (body, headers) = sign_webhook(&payload, SECRET, now);
    assert!(verify_company_course_webhook(&body, &headers, SECRET, now).is_some());

    let mut padded = body.clone();
    padded.push(b' ');
    assert!(verify_company_course_webhook(&padded, &headers, SECRET, now).is_none());
    assert!(verify_company_course_webhook(&body, &headers, SECRET, now + 300_001).is_none());
    assert!(verify_company_course_webhook(&body, &headers, &"a".repeat(64), now).is_none());

    let mut mismatched = headers.clone();
    mismatched.insert(
        "x-luminovia-event-id",
        HeaderValue::from_static("55555555-4444-3333-2222-111111111111"),
    );
    assert!(verify_company_course_webhook(&body, &mismatched, SECRET, now).is_none());
}

#[tokio::test(flavor = "current_thread")]
async fn receiver_persists_dedupes_and_rejects_conflicts_over_http() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("inbox.ndjson");
    let app = webhook_router(&db, SECRET).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let url = format!("http://{addr}/course-events");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let now_ms = Timestamp::now().as_millisecond();

    let ev = json!({
        "id": random_uuid_v4().unwrap(),
        "type": "payment.recorded",
        "version": 1,
        "occurred_at": "2026-03-01T10:00:00.123456+01:00",
        "invoice_id": random_uuid_v4().unwrap()
    });
    let (body, hdrs) = sign_webhook(&ev, SECRET, now_ms);
    let send = |b: Vec<u8>, h: HeaderMap| client.post(&url).headers(h).body(b).send();

    assert_eq!(
        send(body.clone(), hdrs.clone()).await.unwrap().status(),
        204
    );
    assert_eq!(send(body, hdrs).await.unwrap().status(), 204);

    // Equivalent instant in UTC is accepted as replay.
    let mut eq_ev = ev.clone();
    eq_ev["occurred_at"] = json!("2026-03-01T09:00:00.123456+00:00");
    let (eq_b, eq_h) = sign_webhook(&eq_ev, SECRET, now_ms);
    assert_eq!(send(eq_b, eq_h).await.unwrap().status(), 204);

    // Sub-millisecond change conflicts.
    let mut bad_time = ev.clone();
    bad_time["occurred_at"] = json!("2026-03-01T09:00:00.123457+00:00");
    let (bt_b, bt_h) = sign_webhook(&bad_time, SECRET, now_ms);
    assert_eq!(send(bt_b, bt_h).await.unwrap().status(), 409);

    // Different resource ID conflicts.
    let mut conflict = ev.clone();
    conflict["invoice_id"] = json!(random_uuid_v4().unwrap());
    let (cf_b, cf_h) = sign_webhook(&conflict, SECRET, now_ms);
    assert_eq!(send(cf_b, cf_h).await.unwrap().status(), 409);

    // Wrong path / method / content-type.
    assert_eq!(client.get(&url).send().await.unwrap().status(), 405);
    assert_eq!(
        client
            .post(format!("http://{addr}/other"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );

    let receipts = read_latest_receipts(&db, 50).unwrap();
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0]["event"]["id"], ev["id"]);
}
