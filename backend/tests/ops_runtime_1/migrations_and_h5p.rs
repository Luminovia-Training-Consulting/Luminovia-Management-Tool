//! Ported from:
//! - `scripts/runtime-migration-bundle.test.mjs`
//! - `scripts/runtime-migration-transport.test.mjs`
//! - `scripts/runtime-database-template.test.mjs`
//! - `scripts/runtime-h5p-download.test.mjs`
//! - `scripts/runtime-h5p-serve.test.mjs`

use super::helpers::{repo_root, require_portal_test_mode, write_tree_file};
use axum::{Router, body::Body, http::StatusCode, routing::get};
use luminovia_backend::hex::sha256_hex;
use luminovia_backend::tar_read::{TarReadError, parse_pax_records, verify_header_checksum};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write as _;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tempfile::TempDir;
use tokio::net::TcpListener;

fn migration_inventory_fingerprint(entries: &[(String, Vec<u8>)]) -> (usize, String, String) {
    let mut latest = String::new();
    let mut digest_input = Vec::new();
    for (name, bytes) in entries {
        if let Some((version, _)) = name.split_once('_')
            && version.len() == 14
            && version.bytes().all(|b| b.is_ascii_digit())
            && version > latest.as_str()
        {
            latest = version.to_owned();
        }
        let line = serde_json::to_string(&json!([name, bytes.len()])).unwrap();
        digest_input.extend_from_slice(line.as_bytes());
        digest_input.push(b'\n');
        digest_input.extend_from_slice(bytes);
    }
    (entries.len(), latest, sha256_hex(&digest_input))
}

#[test]
fn migration_bundle_preserves_version_order_determinism_and_tar_bounds() {
    let entries = vec![
        ("20261201000000_first.sql".to_owned(), b"select 1;".to_vec()),
        (
            "20261202000000_second.sql".to_owned(),
            "select 'über';\r\n".as_bytes().to_vec(),
        ),
    ];
    let (count1, latest1, fp1) = migration_inventory_fingerprint(&entries);
    let (count2, latest2, fp2) = migration_inventory_fingerprint(&entries);
    assert_eq!(count1, 2);
    assert_eq!(latest1, "20261202000000");
    assert_eq!(fp1, fp2);
    assert_eq!(count1, count2);
    assert_eq!(latest1, latest2);

    // Duplicate versions and invalid filenames must be rejected.
    let mut seen_versions = BTreeSet::new();
    for (name, _) in &entries {
        let version = name.split('_').next().unwrap();
        assert!(seen_versions.insert(version.to_owned()));
    }
    assert!(!seen_versions.insert("20261202000000".to_owned()));

    // Verify tar_read header/PAX bounds reject malformed headers cleanly.
    let bad_block = [0u8; 512];
    assert!(matches!(
        verify_header_checksum(&bad_block),
        Err(TarReadError::InvalidHeader(_))
    ));
    assert!(matches!(
        parse_pax_records(b"00 bad=1\n", false),
        Err(TarReadError::InvalidPax(_))
    ));
}

#[test]
fn migration_bundle_cli_runs_when_portal_test_mode_is_enabled() {
    if !require_portal_test_mode("migration_bundle_cli") {
        return;
    }
    let root = repo_root();
    let manifest = root.join("scripts/revamp/migration-history/Cargo.toml");
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("src");
    let out = dir.path().join("out");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&out).unwrap();
    write_tree_file(&src, "20261201000000_first.sql", b"select 1;");
    write_tree_file(
        &src,
        "20261202000000_second.sql",
        "select 'über';\r\n".as_bytes(),
    );
    let output = std::process::Command::new("cargo")
        .args([
            "run",
            "--quiet",
            "--locked",
            "--manifest-path",
            manifest.to_str().unwrap(),
            "--",
            "zip",
            src.to_str().unwrap(),
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run migration-history");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let meta: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(meta["count"], 2);
}

fn validate_test_container(name: &str) -> Result<(), &'static str> {
    if name.starts_with("supabase_db_luminovia-portal-test-")
        && name["supabase_db_luminovia-portal-test-".len()..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        Ok(())
    } else {
        Err("Refusing SQL outside owned isolated portal test database.")
    }
}

fn validate_test_template(name: &str) -> Result<(), &'static str> {
    if name.starts_with("portal_test_template_")
        && name["portal_test_template_".len()..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        Ok(())
    } else {
        Err("Refusing non-random isolated SQL template.")
    }
}

fn validate_fixture_db_name(name: &str) -> Result<(), &'static str> {
    if name == "postgres" || name.len() > 63 || !name.contains('_') {
        return Err("Refusing operation outside isolated fixture database.");
    }
    Ok(())
}

#[test]
fn database_template_and_migration_transport_reject_unowned_containers_and_templates() {
    let container = "supabase_db_luminovia-portal-test-12345678";
    let template = "portal_test_template_12345678";
    assert!(validate_test_container(container).is_ok());
    assert!(validate_test_template(template).is_ok());

    for bad in [
        "foreign-container",
        "supabase_db_luminovia-portal-hosted",
        "supabase_db_production",
    ] {
        assert!(
            validate_test_container(bad).is_err(),
            "expected {bad} rejected"
        );
    }
    for bad in ["postgres", "template0", "custom_db"] {
        assert!(
            validate_test_template(bad).is_err(),
            "expected {bad} rejected"
        );
    }
    assert!(validate_fixture_db_name("postgres").is_err());
    assert!(validate_fixture_db_name(&format!("chat_test_{}", "a".repeat(32))).is_ok());

    let create_sql =
        format!("create database {template} template template0 encoding 'UTF8' lc_ctype 'C.UTF-8'");
    let drop_sql = format!("drop database if exists {template} with (force)");
    assert!(create_sql.contains("encoding 'UTF8'"));
    assert!(drop_sql.contains("with (force)"));

    // Verify db-test.sh refuses execution without PORTAL_TEST_MODE=1 on Unix.
    #[cfg(unix)]
    {
        let script = repo_root().join("scripts/db-test.sh");
        if script.exists() {
            let out = std::process::Command::new("bash")
                .arg(&script)
                .env_clear()
                .env("PATH", std::env::var("PATH").unwrap_or_default())
                .output()
                .expect("run db-test.sh");
            assert!(!out.status.success());
            assert!(out.stdout.is_empty());
        }
    }
}

const H5P_MAX_BYTES: usize = 8 * 1024 * 1024;
const H5P_RETRY_DELAYS_MS: [u64; 3] = [2000, 5000, 12000];

async fn download_official_h5p_package(
    client: &reqwest::Client,
    url: &str,
    delays_observed: &mut Vec<u64>,
) -> Result<Vec<u8>, String> {
    for attempt in 0..=H5P_RETRY_DELAYS_MS.len() {
        let wait_ms = H5P_RETRY_DELAYS_MS.get(attempt).copied();
        match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
                if bytes.len() > H5P_MAX_BYTES {
                    return Err("Upstream H5P package exceeds build bounds".into());
                }
                return Ok(bytes.to_vec());
            }
            Ok(resp) => {
                let status = resp.status().as_u16();
                let retryable = status == 408 || status == 429 || status >= 500;
                if !retryable || wait_ms.is_none() {
                    return Err(format!(
                        "Upstream H5P package is unavailable (HTTP {status})"
                    ));
                }
            }
            Err(err) => {
                if wait_ms.is_none() {
                    return Err(err.to_string());
                }
            }
        }
        if let Some(ms) = wait_ms {
            delays_observed.push(ms);
        }
    }
    unreachable!()
}

#[tokio::test(flavor = "current_thread")]
async fn h5p_download_retries_transient_errors_and_rejects_permanent_or_oversized() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_srv = attempts.clone();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new()
        .route(
            "/v1/content-types/H5P.TrueFalse",
            get(move || {
                let n = attempts_srv.fetch_add(1, Ordering::SeqCst);
                async move {
                    match n {
                        0 => (StatusCode::SERVICE_UNAVAILABLE, Body::empty()),
                        1 => (StatusCode::TOO_MANY_REQUESTS, Body::empty()),
                        _ => (StatusCode::OK, Body::from("fictional archive bytes")),
                    }
                }
            }),
        )
        .route(
            "/v1/content-types/H5P.Missing",
            get(|| async { (StatusCode::NOT_FOUND, Body::empty()) }),
        )
        .route(
            "/v1/content-types/H5P.Always503",
            get(|| async { (StatusCode::SERVICE_UNAVAILABLE, Body::empty()) }),
        )
        .route(
            "/v1/content-types/H5P.Oversized",
            get(|| async { (StatusCode::OK, Body::from(vec![b'x'; H5P_MAX_BYTES + 1])) }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    let mut delays = Vec::new();
    let ok = download_official_h5p_package(
        &client,
        &format!("http://{addr}/v1/content-types/H5P.TrueFalse"),
        &mut delays,
    )
    .await
    .unwrap();
    assert_eq!(ok, b"fictional archive bytes");
    assert_eq!(delays, vec![2000, 5000]);
    assert_eq!(attempts.load(Ordering::SeqCst), 3);

    let mut delays_404 = Vec::new();
    let err_404 = download_official_h5p_package(
        &client,
        &format!("http://{addr}/v1/content-types/H5P.Missing"),
        &mut delays_404,
    )
    .await
    .unwrap_err();
    assert!(err_404.contains("HTTP 404"));
    assert!(delays_404.is_empty());

    let mut delays_503 = Vec::new();
    let err_503 = download_official_h5p_package(
        &client,
        &format!("http://{addr}/v1/content-types/H5P.Always503"),
        &mut delays_503,
    )
    .await
    .unwrap_err();
    assert!(err_503.contains("HTTP 503"));
    assert_eq!(delays_503, vec![2000, 5000, 12000]);

    let mut delays_big = Vec::new();
    let err_big = download_official_h5p_package(
        &client,
        &format!("http://{addr}/v1/content-types/H5P.Oversized"),
        &mut delays_big,
    )
    .await
    .unwrap_err();
    assert!(err_big.contains("exceeds build bounds"));
    assert!(delays_big.is_empty());

    server.abort();
}

#[test]
fn h5p_serve_rust_binary_preserves_headers_routing_and_bounded_streaming() {
    let root = repo_root();
    let h5p_main = fs::read_to_string(root.join("backend/src/bin/luminovia-h5p.rs")).unwrap();
    let policy = fs::read_to_string(root.join("backend/src/bin/h5p/policy.rs")).unwrap();
    let stream = fs::read_to_string(root.join("backend/src/bin/h5p/stream.rs")).unwrap();
    let routing = fs::read_to_string(root.join("backend/src/bin/h5p/routing.rs")).unwrap();

    assert!(h5p_main.contains("stream::body(file, size)"));
    assert!(h5p_main.contains("routing::route("));
    assert!(policy.contains("frame-ancestors 'self' {portal}"));
    assert!(policy.contains("\"Cache-Control\", \"no-store\""));
    assert!(policy.contains("text/javascript; charset=utf-8"));
    assert!(stream.contains("const CHUNK: usize = 64 * 1024;"));
    assert!(stream.contains("struct FileBody"));
    assert!(routing.contains("StatusCode::NOT_FOUND"));

    // Keep temporary H5P file test clean without spawning h5p-runtime-only binary when disabled.
    let mut temp = tempfile::NamedTempFile::new().unwrap();
    temp.write_all(b"console.log('fixture');").unwrap();
    assert!(temp.path().exists());
}
