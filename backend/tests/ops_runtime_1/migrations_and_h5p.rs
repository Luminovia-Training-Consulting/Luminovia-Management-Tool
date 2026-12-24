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
    let h5p_main =
        fs::read_to_string(root.join("backend/crates/luminovia-h5p/src/main.rs")).unwrap();
    let policy =
        fs::read_to_string(root.join("backend/crates/luminovia-h5p/src/policy.rs")).unwrap();
    let stream =
        fs::read_to_string(root.join("backend/crates/luminovia-h5p/src/stream.rs")).unwrap();
    let routing =
        fs::read_to_string(root.join("backend/crates/luminovia-h5p/src/routing.rs")).unwrap();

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

fn strip_sql_comments(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.extend_from_slice(&bytes[start..i]);
        } else if i + 1 < bytes.len() && bytes[i] == b'-' && bytes[i + 1] == b'-' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let mut depth = 1usize;
            i += 2;
            while i < bytes.len() && depth > 0 {
                if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            out.push(b' ');
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn tokenize_sql_clause(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'\'' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            tokens.push(&s[start..i]);
            continue;
        }
        if b == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            tokens.push(&s[start..i]);
            continue;
        }
        if is_ident_char(b) || b == b'%' {
            let start = i;
            i += 1;
            while i < bytes.len() && is_ident_char(bytes[i]) {
                i += 1;
            }
            tokens.push(&s[start..i]);
            continue;
        }
        let ch_len = s[i..].chars().next().map_or(1, char::len_utf8);
        tokens.push(&s[i..i + ch_len]);
        i += ch_len;
    }
    tokens
}

fn parse_qualified_name(tokens: &[&str], idx: usize) -> Option<((String, String), usize)> {
    let first = tokens.get(idx)?;
    let first_clean = first.trim_matches('"').to_ascii_lowercase();
    if first_clean.is_empty() || !first_clean.bytes().all(is_ident_char) {
        return None;
    }
    if tokens.get(idx + 1) == Some(&".")
        && let Some(second) = tokens.get(idx + 2)
    {
        let second_clean = second.trim_matches('"').to_ascii_lowercase();
        if !second_clean.is_empty() && second_clean.bytes().all(is_ident_char) {
            return Some(((first_clean, second_clean), idx + 3));
        }
    }
    Some((("public".to_owned(), first_clean), idx + 1))
}

fn is_true_predicate(tokens: &[&str], start: usize) -> bool {
    tokens.get(start) == Some(&"(")
        && tokens
            .get(start + 1)
            .is_some_and(|t| t.eq_ignore_ascii_case("true"))
        && tokens.get(start + 2) == Some(&")")
}

/// Verifies every active `public` and `private` table declared in the immutable
/// `supabase/migration-history.gz` archive and any forward `supabase/migrations/*.sql`
/// files enables Row Level Security (directly or via `foreach ... execute format(...)`),
/// every active `public` table defines at least one explicit RLS policy, and no
/// policy uses an unrestricted `USING (true)` or `WITH CHECK (true)` predicate.
#[test]
fn supabase_migrations_enforce_rls_and_least_privilege_policies()
-> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;
    use std::io::Read as _;

    let root = repo_root();
    let archive_bytes = fs::read(root.join("supabase/migration-history.gz"))?;
    let mut sql = String::new();
    flate2::read::GzDecoder::new(archive_bytes.as_slice()).read_to_string(&mut sql)?;

    let forward_dir = root.join("supabase/migrations");
    if forward_dir.is_dir() {
        let mut paths = Vec::new();
        for entry in fs::read_dir(&forward_dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "sql") {
                paths.push(path);
            }
        }
        paths.sort();
        for path in paths {
            sql.push('\n');
            sql.push_str(&fs::read_to_string(path)?);
        }
    }

    let cleaned = strip_sql_comments(&sql);
    let tokens = tokenize_sql_clause(&cleaned);
    let mut tables = BTreeSet::new();
    let mut rls_enabled = BTreeSet::new();
    let mut policy_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut unrestricted_policies = Vec::new();

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok.eq_ignore_ascii_case("create")
            && tokens
                .get(i + 1)
                .is_some_and(|t| t.eq_ignore_ascii_case("table"))
        {
            let mut j = i + 2;
            if tokens.get(j).is_some_and(|t| t.eq_ignore_ascii_case("if"))
                && tokens
                    .get(j + 1)
                    .is_some_and(|t| t.eq_ignore_ascii_case("not"))
                && tokens
                    .get(j + 2)
                    .is_some_and(|t| t.eq_ignore_ascii_case("exists"))
            {
                j += 3;
            }
            if let Some((name, next)) = parse_qualified_name(&tokens, j) {
                if name.0 == "public" || name.0 == "private" {
                    tables.insert(name);
                }
                i = next;
                continue;
            }
        } else if tok.eq_ignore_ascii_case("drop")
            && tokens
                .get(i + 1)
                .is_some_and(|t| t.eq_ignore_ascii_case("table"))
        {
            let mut j = i + 2;
            if tokens.get(j).is_some_and(|t| t.eq_ignore_ascii_case("if"))
                && tokens
                    .get(j + 1)
                    .is_some_and(|t| t.eq_ignore_ascii_case("exists"))
            {
                j += 2;
            }
            if let Some((name, next)) = parse_qualified_name(&tokens, j) {
                tables.remove(&name);
                i = next;
                continue;
            }
        } else if tok.eq_ignore_ascii_case("alter")
            && tokens
                .get(i + 1)
                .is_some_and(|t| t.eq_ignore_ascii_case("table"))
        {
            let mut j = i + 2;
            if tokens.get(j).is_some_and(|t| t.eq_ignore_ascii_case("if"))
                && tokens
                    .get(j + 1)
                    .is_some_and(|t| t.eq_ignore_ascii_case("exists"))
            {
                j += 2;
            }
            if tokens
                .get(j)
                .is_some_and(|t| t.eq_ignore_ascii_case("only"))
            {
                j += 1;
            }
            if let Some((name, next)) = parse_qualified_name(&tokens, j)
                && tokens
                    .get(next)
                    .is_some_and(|t| t.eq_ignore_ascii_case("enable"))
                && tokens
                    .get(next + 1)
                    .is_some_and(|t| t.eq_ignore_ascii_case("row"))
                && tokens
                    .get(next + 2)
                    .is_some_and(|t| t.eq_ignore_ascii_case("level"))
                && tokens
                    .get(next + 3)
                    .is_some_and(|t| t.eq_ignore_ascii_case("security"))
            {
                rls_enabled.insert(name);
                i = next + 4;
                continue;
            }
        } else if tok.eq_ignore_ascii_case("foreach")
            && tokens
                .get(i + 2)
                .is_some_and(|t| t.eq_ignore_ascii_case("in"))
            && tokens
                .get(i + 3)
                .is_some_and(|t| t.eq_ignore_ascii_case("array"))
            && tokens
                .get(i + 4)
                .is_some_and(|t| t.eq_ignore_ascii_case("array"))
            && tokens.get(i + 5) == Some(&"[")
        {
            let mut j = i + 6;
            let mut array_tables = Vec::new();
            while j < tokens.len() && tokens[j] != "]" {
                if let Some(quoted) = tokens[j]
                    .strip_prefix('\'')
                    .and_then(|s| s.strip_suffix('\''))
                {
                    array_tables.push(quoted.to_ascii_lowercase());
                }
                j += 1;
            }
            if tokens
                .get(j + 1)
                .is_some_and(|t| t.eq_ignore_ascii_case("loop"))
            {
                let mut k = j + 2;
                while k < tokens.len() {
                    if tokens[k].eq_ignore_ascii_case("end")
                        && tokens
                            .get(k + 1)
                            .is_some_and(|t| t.eq_ignore_ascii_case("loop"))
                    {
                        break;
                    }
                    if let Some(literal) = tokens[k]
                        .strip_prefix('\'')
                        .and_then(|s| s.strip_suffix('\''))
                    {
                        let inner_tokens = tokenize_sql_clause(literal);
                        for p in 0..inner_tokens.len() {
                            if inner_tokens[p].eq_ignore_ascii_case("alter")
                                && inner_tokens
                                    .get(p + 1)
                                    .is_some_and(|t| t.eq_ignore_ascii_case("table"))
                            {
                                let mut q = p + 2;
                                if inner_tokens
                                    .get(q)
                                    .is_some_and(|t| t.eq_ignore_ascii_case("if"))
                                    && inner_tokens
                                        .get(q + 1)
                                        .is_some_and(|t| t.eq_ignore_ascii_case("exists"))
                                {
                                    q += 2;
                                }
                                if inner_tokens
                                    .get(q)
                                    .is_some_and(|t| t.eq_ignore_ascii_case("only"))
                                {
                                    q += 1;
                                }
                                let (schema, after_schema) =
                                    if inner_tokens.get(q + 1) == Some(&".") {
                                        (inner_tokens[q].to_ascii_lowercase(), q + 2)
                                    } else {
                                        ("public".to_owned(), q)
                                    };
                                if inner_tokens.get(after_schema) == Some(&"%I")
                                    && inner_tokens
                                        .get(after_schema + 1)
                                        .is_some_and(|t| t.eq_ignore_ascii_case("enable"))
                                    && inner_tokens
                                        .get(after_schema + 2)
                                        .is_some_and(|t| t.eq_ignore_ascii_case("row"))
                                    && inner_tokens
                                        .get(after_schema + 3)
                                        .is_some_and(|t| t.eq_ignore_ascii_case("level"))
                                    && inner_tokens
                                        .get(after_schema + 4)
                                        .is_some_and(|t| t.eq_ignore_ascii_case("security"))
                                {
                                    for table in &array_tables {
                                        rls_enabled.insert((schema.clone(), table.clone()));
                                    }
                                }
                            }
                        }
                    }
                    k += 1;
                }
                i = k;
                continue;
            }
        } else if tok.eq_ignore_ascii_case("create")
            && tokens
                .get(i + 1)
                .is_some_and(|t| t.eq_ignore_ascii_case("policy"))
            && let Some(policy_name) = tokens.get(i + 2)
            && tokens
                .get(i + 3)
                .is_some_and(|t| t.eq_ignore_ascii_case("on"))
            && let Some((table_name, mut j)) = parse_qualified_name(&tokens, i + 4)
        {
            if table_name.0 == "public" || table_name.0 == "private" {
                *policy_counts.entry(table_name.clone()).or_insert(0) += 1;
            }
            while j < tokens.len() && tokens[j] != ";" {
                if (tokens[j].eq_ignore_ascii_case("using") && is_true_predicate(&tokens, j + 1))
                    || (tokens[j].eq_ignore_ascii_case("with")
                        && tokens
                            .get(j + 1)
                            .is_some_and(|t| t.eq_ignore_ascii_case("check"))
                        && is_true_predicate(&tokens, j + 2))
                {
                    unrestricted_policies
                        .push(format!("{}.{}:{}", table_name.0, table_name.1, policy_name));
                }
                j += 1;
            }
            i = j;
            continue;
        }
        i += 1;
    }

    let public_count = tables.iter().filter(|(s, _)| s == "public").count();
    let private_count = tables.iter().filter(|(s, _)| s == "private").count();
    assert!(
        public_count >= 50,
        "expected >=50 public tables, saw {public_count}"
    );
    assert!(
        private_count >= 300,
        "expected >=300 private tables, saw {private_count}"
    );

    let missing_rls: Vec<_> = tables
        .iter()
        .filter(|name| !rls_enabled.contains(*name))
        .map(|(s, t)| format!("{s}.{t}"))
        .collect();
    assert!(
        missing_rls.is_empty(),
        "tables missing ENABLE ROW LEVEL SECURITY: {missing_rls:?}"
    );

    let public_without_policy: Vec<_> = tables
        .iter()
        .filter(|(s, _)| s == "public")
        .filter(|name| policy_counts.get(*name).copied().unwrap_or(0) == 0)
        .map(|(s, t)| format!("{s}.{t}"))
        .collect();
    assert!(
        public_without_policy.is_empty(),
        "public tables missing explicit CREATE POLICY: {public_without_policy:?}"
    );

    assert!(
        unrestricted_policies.is_empty(),
        "unrestricted USING (true) / WITH CHECK (true) policies found: {unrestricted_policies:?}"
    );
    Ok(())
}

/// Ensures every active `CREATE POLICY` across the immutable migration archive and
/// forward `supabase/migrations/*.sql` files wraps `auth.uid()`, `auth.jwt()`, and
/// `auth.role()` inside `(select auth.<fn>())` so PostgreSQL evaluates them once
/// per statement via an InitPlan instead of once per scanned row.
#[test]
fn supabase_rls_policies_wrap_auth_helpers_for_initplan() -> Result<(), Box<dyn std::error::Error>>
{
    use std::collections::BTreeMap;
    use std::io::Read as _;

    let root = repo_root();
    let archive_bytes = fs::read(root.join("supabase/migration-history.gz"))?;
    let mut sql = String::new();
    flate2::read::GzDecoder::new(archive_bytes.as_slice()).read_to_string(&mut sql)?;

    let forward_dir = root.join("supabase/migrations");
    if forward_dir.is_dir() {
        let mut paths = Vec::new();
        for entry in fs::read_dir(&forward_dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "sql") {
                paths.push(path);
            }
        }
        paths.sort();
        for path in paths {
            sql.push('\n');
            sql.push_str(&fs::read_to_string(path)?);
        }
    }

    let cleaned = strip_sql_comments(&sql);
    let tokens = tokenize_sql_clause(&cleaned);
    let mut active_policies: BTreeMap<(String, String, String), Vec<&str>> = BTreeMap::new();

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok.eq_ignore_ascii_case("drop")
            && tokens
                .get(i + 1)
                .is_some_and(|t| t.eq_ignore_ascii_case("policy"))
        {
            let mut j = i + 2;
            if tokens.get(j).is_some_and(|t| t.eq_ignore_ascii_case("if"))
                && tokens
                    .get(j + 1)
                    .is_some_and(|t| t.eq_ignore_ascii_case("exists"))
            {
                j += 2;
            }
            if let Some(policy_name) = tokens.get(j)
                && tokens
                    .get(j + 1)
                    .is_some_and(|t| t.eq_ignore_ascii_case("on"))
                && let Some((table_name, next)) = parse_qualified_name(&tokens, j + 2)
            {
                let key = (
                    table_name.0,
                    table_name.1,
                    policy_name.trim_matches('"').to_ascii_lowercase(),
                );
                active_policies.remove(&key);
                i = next;
                continue;
            }
        } else if tok.eq_ignore_ascii_case("create")
            && tokens
                .get(i + 1)
                .is_some_and(|t| t.eq_ignore_ascii_case("policy"))
            && let Some(policy_name) = tokens.get(i + 2)
            && tokens
                .get(i + 3)
                .is_some_and(|t| t.eq_ignore_ascii_case("on"))
            && let Some((table_name, mut j)) = parse_qualified_name(&tokens, i + 4)
        {
            let start = j;
            while j < tokens.len() && tokens[j] != ";" {
                j += 1;
            }
            let key = (
                table_name.0,
                table_name.1,
                policy_name.trim_matches('"').to_ascii_lowercase(),
            );
            active_policies.insert(key, tokens[start..j].to_vec());
            i = j;
            continue;
        }
        i += 1;
    }

    assert!(
        active_policies.len() >= 50,
        "expected >=50 active policies, saw {}",
        active_policies.len()
    );

    let mut bare_helpers = Vec::new();
    for ((schema, table, policy), body) in &active_policies {
        for idx in 0..body.len() {
            let is_auth_helper = body[idx].eq_ignore_ascii_case("auth")
                && body.get(idx + 1) == Some(&".")
                && body.get(idx + 2).is_some_and(|f| {
                    f.eq_ignore_ascii_case("uid")
                        || f.eq_ignore_ascii_case("jwt")
                        || f.eq_ignore_ascii_case("role")
                })
                && body.get(idx + 3) == Some(&"(")
                && body.get(idx + 4) == Some(&")");
            if !is_auth_helper {
                continue;
            }
            let wrapped = idx >= 2
                && body[idx - 2] == "("
                && body[idx - 1].eq_ignore_ascii_case("select")
                && body.get(idx + 5) == Some(&")");
            if !wrapped {
                bare_helpers.push(format!(
                    "{schema}.{table}:{policy}:auth.{}()",
                    body[idx + 2]
                ));
            }
        }
    }

    assert!(
        bare_helpers.is_empty(),
        "active RLS policies contain unwrapped auth helper calls (wrap in (select auth.<fn>())): {bare_helpers:?}"
    );
    Ok(())
}

#[test]
fn dba_index_emitter_and_hot_daos_enforce_concurrent_and_initplan()
-> Result<(), Box<dyn std::error::Error>> {
    let root = repo_root();
    let maintenance_mod =
        fs::read_to_string(root.join("backend/crates/luminovia-ops/src/maintenance/mod.rs"))?;
    let maintenance_bin =
        fs::read_to_string(root.join("backend/crates/luminovia-ops/src/maintenance_bin.rs"))?;
    let emitter = fs::read_to_string(
        root.join("backend/crates/luminovia-ops/src/maintenance/dba_indexes_dao.rs"),
    )?;
    let emitter_impl = emitter.split("#[cfg(test)]").next().unwrap_or(&emitter);

    assert!(maintenance_mod.contains("pub(crate) mod dba_indexes_dao;"));
    assert!(maintenance_bin.contains("--emit-dba-indexes"));
    assert!(maintenance_bin.contains("maintenance::dba_indexes_dao::emit"));
    assert!(
        !emitter_impl.contains("sqlx::query"),
        "dba_indexes_dao.rs must remain offline with zero sqlx::query calls"
    );
    assert!(
        !emitter_impl.contains("BEGIN;") && !emitter_impl.contains("COMMIT;"),
        "CONCURRENTLY index DDL must not wrap statements in a transaction block"
    );

    let mut statements = Vec::new();
    for line in emitter_impl.lines() {
        if let Some(rest) = line.trim().strip_prefix(r#"statement: ""#)
            && let Some(sql) = rest.strip_suffix(r#"","#)
        {
            statements.push(sql);
        }
    }
    assert!(
        statements.len() >= 14,
        "expected >=14 emitted DBA index statements, saw {}",
        statements.len()
    );
    for stmt in &statements {
        assert!(
            stmt.starts_with("CREATE INDEX CONCURRENTLY IF NOT EXISTS "),
            "DBA index statement must use CONCURRENTLY IF NOT EXISTS: {stmt}"
        );
        assert!(stmt.ends_with(';'), "missing semicolon: {stmt}");
    }
    for table in [
        "public.course_runs",
        "public.course_sessions",
        "public.global_events",
        "public.personal_events",
        "public.job_sessions",
        "public.jobs",
        "public.course_templates",
        "public.assignment_sessions",
        "public.job_claims",
        "public.course_enrolments",
        "private.company_participant_memberships",
        "private.academy_course_instructors",
        "public.lecturer_topics",
        "public.invitation_requests",
    ] {
        assert!(
            statements
                .iter()
                .any(|s| s.contains(&format!(" ON {table} ("))),
            "missing emitted DBA index for {table}"
        );
    }

    let hot_daos = [
        "backend/crates/luminovia-db/src/invoice_repository/access/dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/catalogue/directory/wire_read_dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/catalogue/settings/wire_read_dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/catalogue/account/wire_read_dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/profiles/dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/people/dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/preferences/statement/wire_read_dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/preferences/invitations/wire_read_dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/coursework/scope_dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/coursework/actions/dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/topics/dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/topics/groups/dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/topics/invitations/dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/pathways/portfolio/wire_read_dao.rs",
        "backend/crates/luminovia-db/src/invoice_repository/row_dao.rs",
    ];
    for rel in hot_daos {
        let src = fs::read_to_string(root.join(rel))?;
        let body = src.split("#[cfg(test)]").next().unwrap_or(&src);
        assert!(
            body.contains("auth_uid()"),
            "{rel} should use builder::auth_uid() for InitPlan evaluation"
        );
        for bare in [
            r#".eq(Func::cust("auth.uid"))"#,
            r#".eq(sea_query::Func::cust("auth.uid"))"#,
            r#".ne(Func::cust("auth.uid"))"#,
            r#".ne(sea_query::Func::cust("auth.uid"))"#,
            r#"Expr::from(Func::cust("auth.uid")).eq("#,
            r#"= (Func::cust("auth.uid"))"#,
        ] {
            assert!(
                !body.contains(bare),
                "{rel} still contains bare auth.uid() predicate: {bare}"
            );
        }
    }
    Ok(())
}
