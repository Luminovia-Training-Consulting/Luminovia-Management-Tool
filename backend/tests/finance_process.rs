//! Exercise the real Linux binary without a live user, production URL or proxy.
#![cfg(all(target_os = "linux", feature = "finance-db"))]
use axum::http::StatusCode;
use serde_json::json;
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

fn native_command() -> tokio::process::Command {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_luminovia-api"));
    command
        .env_clear()
        .env("LUMINOVIA_API_BIND", "127.0.0.1:8000")
        .kill_on_drop(true);
    command
}

async fn rejected_start(mut command: tokio::process::Command) -> std::process::Output {
    let result = timeout(Duration::from_secs(5), command.output())
        .await
        .expect("invalid configuration must fail before serving")
        .unwrap();
    assert!(!result.status.success());
    result
}

#[cfg(feature = "calendar-api")]
#[tokio::test]
async fn calendar_rejects_legacy_rpc_credentials_and_partial_reader_settings() {
    for (name, value, reason) in [
        (
            "LUMINOVIA_CALENDAR_SERVICE_ROLE_KEY",
            "fixture-key",
            "dedicated calendar database reader",
        ),
        (
            "LUMINOVIA_CALENDAR_SUPABASE_URL",
            "https://example.invalid",
            "dedicated calendar database reader",
        ),
        (
            "LUMINOVIA_CALENDAR_DB_LOGIN",
            "fixture",
            "Invalid calendar database reader",
        ),
    ] {
        let mut command = native_command();
        command.env(name, value);
        let result = rejected_start(command).await;
        assert!(String::from_utf8_lossy(&result.stderr).contains(reason));
    }
}

#[tokio::test]
async fn refuses_auth_only_configuration_instead_of_falling_back_to_rpc() {
    let upstream = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut command = native_command();
    command
        .env(
            "LUMINOVIA_FINANCE_SUPABASE_URL",
            format!("http://{}/backend", upstream.local_addr().unwrap()),
        )
        .env(
            "LUMINOVIA_FINANCE_PUBLISHABLE_KEY",
            "sb_publishable_loopback",
        );
    let result = rejected_start(command).await;
    assert!(
        String::from_utf8_lossy(&result.stderr)
            .contains("requires dedicated invoice database settings")
    );
    assert!(
        timeout(Duration::from_millis(50), upstream.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn unconfigured_process_exposes_health_only_and_drains_on_shutdown() {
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
        "dashboard_financial_summary",
        "invoice_history_overview",
        "finance_forecast",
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
