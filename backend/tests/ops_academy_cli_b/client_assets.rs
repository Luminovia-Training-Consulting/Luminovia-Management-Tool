//! Port of `scripts/runtime-academy-client-assets.test.mjs`.

use super::helpers::{academy_doc, build_rust_bin, run_bin};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test(flavor = "current_thread")]
async fn academy_client_assets_generation_and_python_client_contract() {
    let academy_bin = build_rust_bin("--bin", "luminovia-academy");
    let dir = tempfile::tempdir().expect("tempdir");

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let port = listener.local_addr().expect("addr").port();
    let base = format!("http://127.0.0.1:{port}/backend");

    let received = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<(
        String,
        String,
        BTreeMap<String, String>,
    )>::new()));
    let rec_clone = received.clone();
    let server_task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let rec = rec_clone.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let raw = String::from_utf8_lossy(&buf[..n]);
                let mut lines = raw.split("\r\n");
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_owned();
                let url = parts.next().unwrap_or("").to_owned();
                let mut headers = BTreeMap::new();
                for l in lines {
                    if l.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = l.split_once(':') {
                        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                    }
                }
                rec.lock().await.push((method, url.clone(), headers));
                let resp = if url.starts_with("/backend/functions/v1/company-integration") {
                    "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nRetry-After: 60\r\nContent-Length: 24\r\nConnection: close\r\n\r\n{\"error\":\"rate_limited\"}"
                } else if url.ends_with("/human-login") {
                    "HTTP/1.1 302 Found\r\nLocation: /never-follow\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}"
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let identities = [
        (
            "customer-self-hosted",
            "4f252e76-30c0-4890-9b44-351c754ca240",
        ),
        ("customer-managed", "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca"),
    ];
    let integration_key = format!("lvi_{}_{}", identities[0].1, "a".repeat(64));

    for (edition, installation_id) in identities {
        let doc = academy_doc(&base, edition, installation_id);
        let payload = serde_json::to_vec(&doc).expect("serialize openapi");
        let (st, stdout, stderr) = run_bin(&academy_bin, &["--browser-clients"], &payload, &[]);
        assert_eq!(st, 0, "--browser-clients failed: {stderr}");
        let (st2, stdout2, _) = run_bin(&academy_bin, &["--browser-clients"], &payload, &[]);
        assert_eq!(st2, 0);
        assert_eq!(stdout, stdout2, "generated clients must be deterministic");

        let sources: Vec<String> = serde_json::from_str(&stdout).expect("client array");
        assert_eq!(sources.len(), 2);
        let (ts_src, py_src) = (&sources[0], &sources[1]);
        assert!(ts_src.contains("humanLogin"));
        assert!(ts_src.contains("native_admin_audit_events"));
        assert!(!ts_src.contains("native_claim_job"));
        assert!(ts_src.contains(installation_id));
        assert!(ts_src.contains(edition));

        let py_path = dir.path().join(format!("{edition}.py"));
        fs::write(&py_path, py_src).expect("write python client");

        if tokio::process::Command::new("python3")
            .arg("--version")
            .output()
            .await
            .is_ok_and(|o| o.status.success())
        {
            let py_test = r#"
import runpy, sys
module = runpy.run_path(sys.argv[1])
assert module["INSTALLATION"]["edition"] == sys.argv[2]
assert module["INSTALLATION"]["installationId"] == sys.argv[3]
assert module["INSTALLATION"]["openApiVersion"] == sys.argv[4]
request = module["request"]
for bad_path in (None, {"id": "not-a-uuid"}, {"id": sys.argv[3], "extra": sys.argv[3]}):
    try:
        request("retryAcademyInvitationDelivery", path_params=bad_path)
    except ValueError as problem:
        assert "path parameter" in str(problem)
    else:
        raise AssertionError("Invalid path parameters were accepted")
assert request("readAcademyInstallationCapabilities", api_key="sb_publishable_fictional").json() == {"ok": True}
resp = request("integrationCourseIndex", integration_key=sys.argv[5], query={"limit": 4})
assert resp.status == 429 and resp.headers["Retry-After"] == "60"
assert request("humanLogin", body={"identifier": "fictional", "password": "not-a-real-password"}).status == 302
try:
    request("readAcademyInstallationCapabilities", api_key="sb_secret_fictional")
except ValueError:
    pass
else:
    raise AssertionError("Server secret was allowed")
"#;
            let py_out = tokio::process::Command::new("python3")
                .args([
                    "-I",
                    "-c",
                    py_test,
                    &py_path.to_string_lossy(),
                    edition,
                    installation_id,
                    doc["info"]["version"].as_str().unwrap(),
                    &integration_key,
                ])
                .output()
                .await
                .expect("run python3");
            assert!(
                py_out.status.success(),
                "generated python client check failed: {}",
                String::from_utf8_lossy(&py_out.stderr)
            );
        }
    }

    let mut next = academy_doc(
        "https://example.invalid/backend",
        identities[0].0,
        identities[0].1,
    );
    next["info"]["version"] = json!("9.99.0");
    next["paths"]["/rest/v1/rpc/installation_capabilities"]["get"]["deprecated"] = json!(true);
    let mut v2 = next["paths"]["/rest/v1/rpc/installation_capabilities"]["get"].clone();
    v2["operationId"] = json!("readAcademyInstallationCapabilitiesV2");
    next["paths"]["/rest/v1/rpc/installation_capabilities_v2"] = json!({ "get": v2 });
    let (st, next_out, err) = run_bin(
        &academy_bin,
        &["--browser-clients"],
        &serde_json::to_vec(&next).unwrap(),
        &[],
    );
    assert_eq!(st, 0, "additive contract failed: {err}");
    assert!(next_out.contains("9.99.0"));
    assert!(next_out.contains("readAcademyInstallationCapabilitiesV2"));

    let mut internal = academy_doc(
        "https://example.invalid/backend",
        "internal",
        identities[0].1,
    );
    internal["x-portal-installation"]["edition"] = json!("internal");
    let (st, _, err) = run_bin(
        &academy_bin,
        &["--browser-clients"],
        &serde_json::to_vec(&internal).unwrap(),
        &[],
    );
    assert_ne!(st, 0);
    assert!(err.contains("dedicated Academy"));

    let invite_path = "/functions/v1/accounts/v1/academy/invitations/{id}/retry";
    let base_param = next["paths"][invite_path]["post"]["parameters"][0].clone();
    let mut p1 = base_param.clone();
    p1["required"] = json!(false);
    let mut p2 = base_param.clone();
    p2["name"] = json!("other");
    let mut p3 = base_param;
    p3["schema"] = json!({ "type": "string" });
    for bad_param in [p1, p2, p3] {
        let mut bad_doc = academy_doc(
            "https://example.invalid/backend",
            identities[0].0,
            identities[0].1,
        );
        bad_doc["paths"][invite_path]["post"]["parameters"] = json!([bad_param]);
        let (st, _, err) = run_bin(
            &academy_bin,
            &["--browser-clients"],
            &serde_json::to_vec(&bad_doc).unwrap(),
            &[],
        );
        assert_ne!(st, 0);
        assert!(err.contains("Unsupported"));
    }

    assert!(
        received
            .lock()
            .await
            .iter()
            .all(|(_, u, _)| u != "/never-follow")
    );
    server_task.abort();
}
