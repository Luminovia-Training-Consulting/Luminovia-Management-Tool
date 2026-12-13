//! Exercise the real Linux binary without a live user, production URL or proxy.
#![cfg(all(target_os = "linux", feature = "finance-api"))]
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    process::{Child, Command},
    time::Duration,
};
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

const OWNER: &str = "00000000-0000-0000-0000-000000000001";
const KEY: &str = "sb_publishable_loopback";
fn check(headers: HeaderMap) {
    assert_eq!(headers["apikey"], KEY);
    assert_eq!(headers["authorization"], "Bearer local-session");
}

#[tokio::test]
async fn kvm_gateway_process() {
    let upstream = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/backend", upstream.local_addr().unwrap());
    let fixture=Router::new()
    .route("/backend/auth/v1/user",get(|headers:HeaderMap|async move{
        check(headers);Json(json!({"id":OWNER}))
    }))
    .route("/backend/rest/v1/invoices",get(|headers:HeaderMap, uri:axum::http::Uri|async move{
        check(headers);
        assert!(uri.query().unwrap().contains(&format!("user_id=eq.{OWNER}")));
        ([("content-range","0-0/1")],Json(json!([{"id":OWNER,"user_id":OWNER,"status":"approved",
        "issued_on":"2027-01-02","currency":"EUR","total_amount":"5500.00","entries":[],"last_entry":[],"labels":[]}])) )
    }))
    .route("/backend/rest/v1/rpc/dashboard_financial_summary",post(|headers:HeaderMap,Json(args):Json<Value>|async move{
        check(headers);assert_eq!(args,json!({"p_projection":"inputs"}));
        let row=json!({"kind":"lecturer","currency":"EUR","amount":12.34,"accepted_gross":null,"organisation_id":null,"organisation_name":null});
        Json(json!([row,row]))
    }))
    .route("/backend/rest/v1/rpc/finance_forecast",post(|headers:HeaderMap,Json(args):Json<Value>|async move{
        check(headers);assert_eq!(args["p_projection"],"browser_confirmed");
        Json(json!({"from":args["p_from"],"until":args["p_until"],"pipeline_probability":0,
        "gross_authorized":true,"payment_basis":"lecturer_invoice_payment_records","months":[{
            "accepted_gross_known":5500,"accepted_margin_known":null,"priced_lecturer_cost":0
        }]}))
    }));
    tokio::spawn(async move { axum::serve(upstream, fixture).await.unwrap() });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    drop(listener);
    let mut process = Running(
        Command::new(env!("CARGO_BIN_EXE_luminovia-api"))
            .env_clear()
            .env("LUMINOVIA_API_BIND", addr.to_string())
            .env("LUMINOVIA_FINANCE_SUPABASE_URL", base)
            .env("LUMINOVIA_FINANCE_PUBLISHABLE_KEY", KEY)
            .spawn()
            .unwrap(),
    );
    timeout(Duration::from_secs(5), async {
        loop {
            assert!(process.0.try_wait().unwrap().is_none());
            if let Ok(resp) = client
                .get(format!("http://{addr}/health/live"))
                .send()
                .await
            {
                assert_eq!(resp.status(), StatusCode::OK);
                assert_eq!(resp.text().await.unwrap(), "ok\n");
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    // No direct database settings: do not forward private receipt calls.
    for name in [
        "invoice_history",
        "invoice_record",
        "invoice_records",
        "invoice_payments",
        "commission_report_snapshot",
        "job_commission_report",
        "finance_earnings_snapshot",
        "finance_earnings_export",
    ] {
        let response = client
            .post(format!("http://{addr}/rest/v1/rpc/{name}"))
            .bearer_auth("local-session")
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{name}");
    }
    for (name, args, pointer, expected) in [
        (
            "dashboard_financial_summary",
            json!({}),
            "/0/amount",
            json!(24.68),
        ),
        (
            "invoice_history_overview",
            json!({"p_all":false}),
            "/totals/0/invoiced",
            json!("5500.00"),
        ),
        (
            "finance_forecast",
            json!({"p_from":"2027-01-01","p_until":"2027-02-01","p_projection":"confirmed"}),
            "/months/0/accepted_margin_known",
            json!(5500.0),
        ),
    ] {
        let url = format!("http://{addr}/rest/v1/rpc/{name}");
        let denied = client.post(&url).json(&args).send().await.unwrap();
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
        let response = client
            .post(url)
            .bearer_auth("local-session")
            .json(&args)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(response.headers()["cache-control"], "no-store");
        let body = response.json::<Value>().await.unwrap();
        assert_eq!(body.pointer(pointer), Some(&expected), "{name}");
    }
    assert!(
        Command::new("kill")
            .arg("-TERM")
            .arg(process.0.id().to_string())
            .status()
            .unwrap()
            .success()
    );
    timeout(Duration::from_secs(10), async {
        loop {
            if let Some(status) = process.0.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
}
