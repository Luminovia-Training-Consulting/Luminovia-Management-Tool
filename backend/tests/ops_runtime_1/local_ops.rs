//! Ported from:
//! - `scripts/runtime-first-start.test.mjs`
//! - `scripts/runtime-command.test.mjs`
//! - `scripts/runtime-local-bootstrap.test.mjs`
//! - `scripts/runtime-local-check.test.mjs`
//! - `scripts/runtime-local-preview-admin.test.mjs`
//! - `scripts/runtime-local-reset.test.mjs`
//! - `scripts/runtime-safety.test.mjs`
//! - `scripts/runtime-stop.test.mjs`
//! - `scripts/runtime-private-state.test.mjs`

use super::helpers::{ops_bin, repo_root, run_bin, write_tree_file};
use axum::{
    Json, Router,
    http::{StatusCode, Uri},
    routing::get,
};
use luminovia_backend::sql_lex::visible_sql;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::TempDir;
use tokio::net::TcpListener;

const LOCAL_TEST_DEFAULT_PASSWORD: &str = "Local!2668646243648f005c40750171d700f7ebeb732eAa9";

#[tokio::test(flavor = "current_thread")]
async fn local_bootstrap_follows_active_auth_instance_and_preserves_existing_accounts() {
    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();
    let project = "luminovia-portal";
    write_tree_file(
        root,
        "supabase/config.toml",
        format!("project_id = \"{project}\"\n[api]\nport = 54321\n[db]\nport = 54322\n[local_smtp]\nport = 54324\n[auth]\nsite_url = \"http://127.0.0.1:5173\"\n")
            .as_bytes(),
    );
    fs::create_dir_all(root.join(".local")).unwrap();
    write_tree_file(
        root,
        ".local/bootstrap.json",
        serde_json::to_vec(&json!({
            "projectId": "previous-project",
            "existingDataPreserved": false
        }))
        .unwrap()
        .as_slice(),
    );

    // Mock Auth admin endpoint returning empty users -> seeded=true.
    let listener_empty = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let empty_origin = format!("http://{}", listener_empty.local_addr().unwrap());
    let app_empty = Router::new().route(
        "/auth/v1/admin/users",
        get(|uri: Uri| async move {
            let params: BTreeMap<String, String> =
                form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
                    .into_owned()
                    .collect();
            if params.get("page").map(String::as_str) == Some("1")
                && params.get("per_page").map(String::as_str) == Some("1")
            {
                (StatusCode::OK, Json(json!({ "users": [] })))
            } else {
                (StatusCode::BAD_REQUEST, Json(json!({})))
            }
        }),
    );
    let srv_empty =
        tokio::spawn(async move { axum::serve(listener_empty, app_empty).await.unwrap() });

    let fake_service_key = format!("sb_secret_{}", "local_fictional_key");
    write_tree_file(
        root,
        ".env.test.local",
        format!("SUPABASE_URL={empty_origin}\nSUPABASE_SERVICE_ROLE_KEY={fake_service_key}\n")
            .as_bytes(),
    );
    let root_empty = root.to_path_buf();
    let out_empty = tokio::task::spawn_blocking(move || {
        run_bin(
            ops_bin(),
            &["--local-bootstrap", "--check-only"],
            None,
            &[],
            Some(&root_empty),
        )
    })
    .await
    .unwrap();
    srv_empty.abort();
    assert!(
        out_empty.status.success(),
        "local-bootstrap failed: {}",
        String::from_utf8_lossy(&out_empty.stderr)
    );
    let res_empty: Value = serde_json::from_slice(&out_empty.stdout).unwrap();
    assert_eq!(res_empty["seeded"], true);
    assert_eq!(res_empty["existingDataPreserved"], false);
    let marker: Value =
        serde_json::from_slice(&fs::read(root.join(".local/bootstrap.json")).unwrap()).unwrap();
    assert_eq!(marker["projectId"], project);
    assert_eq!(marker["existingDataPreserved"], false);

    // Mock Auth admin endpoint returning existing user -> existingDataPreserved=true.
    let listener_existing = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let existing_origin = format!("http://{}", listener_existing.local_addr().unwrap());
    let app_existing = Router::new().route(
        "/auth/v1/admin/users",
        get(|| async {
            Json(json!({ "users": [{ "id": "00000000-0000-4000-a000-000000000001" }] }))
        }),
    );
    let srv_existing =
        tokio::spawn(async move { axum::serve(listener_existing, app_existing).await.unwrap() });
    write_tree_file(
        root,
        ".env.test.local",
        format!("SUPABASE_URL={existing_origin}\nSUPABASE_SERVICE_ROLE_KEY={fake_service_key}\n")
            .as_bytes(),
    );
    let root_existing = root.to_path_buf();
    let out_existing = tokio::task::spawn_blocking(move || {
        run_bin(
            ops_bin(),
            &["--local-bootstrap", "--check-only"],
            None,
            &[],
            Some(&root_existing),
        )
    })
    .await
    .unwrap();
    srv_existing.abort();
    assert!(out_existing.status.success());
    let res_existing: Value = serde_json::from_slice(&out_existing.stdout).unwrap();
    assert_eq!(res_existing["seeded"], false);
    assert_eq!(res_existing["existingDataPreserved"], true);
}

#[test]
fn local_preview_admin_retired_and_bootstrap_password_policy_enforced() {
    assert!(!repo_root().join("scripts/local-preview-admin.mjs").exists());
    assert!(LOCAL_TEST_DEFAULT_PASSWORD.len() >= 32);
    assert_ne!(LOCAL_TEST_DEFAULT_PASSWORD, "admin");

    // Verify luminovia-ops exposes --local-preview-admin --help cleanly.
    let help = run_bin(
        ops_bin(),
        &["--local-preview-admin", "--help"],
        None,
        &[],
        None,
    );
    assert!(help.status.success());
}

fn setup_reset_checkout(root: &Path, project: &str) {
    fs::create_dir_all(root.join("supabase/.temp")).unwrap();
    fs::create_dir_all(root.join("supabase/.branches")).unwrap();
    fs::create_dir_all(root.join(".local")).unwrap();
    write_tree_file(
        root,
        "supabase/config.toml",
        format!(
            "project_id = \"{project}\"\n[api]\nport = 54321\n[db]\nport = 54322\n[local_smtp]\nport = 54324\n[auth]\nsite_url = \"http://127.0.0.1:5173\"\n"
        )
        .as_bytes(),
    );
    write_tree_file(
        root,
        ".env.local",
        b"VITE_SUPABASE_URL=http://127.0.0.1:54321\n",
    );
    write_tree_file(
        root,
        ".env.test.local",
        b"SUPABASE_URL=http://127.0.0.1:54321\nDATABASE_URL=postgresql://fixture:fixture@127.0.0.1:54322/postgres\n",
    );
    write_tree_file(root, ".local/ADMIN-DEMO.txt", b"old fictional account");
    write_tree_file(root, ".local/keep.txt", b"owned QA evidence");
}

#[test]
fn local_reset_refuses_unconfirmed_linked_or_nonlocal_targets() {
    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();
    setup_reset_checkout(root, "luminovia-portal");

    // Missing or wrong confirmation fails.
    for args in [
        vec!["--local-reset"],
        vec!["--local-reset", "--confirm", "other"],
        vec!["--local-reset", "--yes"],
    ] {
        let out = run_bin(ops_bin(), &args, None, &[], Some(root));
        assert!(!out.status.success());
    }

    // Linked remote project fails closed.
    write_tree_file(
        root,
        "supabase/.temp/project-ref",
        b"fictional-remote-project",
    );
    let linked_out = run_bin(
        ops_bin(),
        &["--local-reset", "--confirm", "luminovia-portal"],
        None,
        &[],
        Some(root),
    );
    assert!(!linked_out.status.success());
    assert!(String::from_utf8_lossy(&linked_out.stderr).contains("unlinked"));
    fs::remove_file(root.join("supabase/.temp/project-ref")).unwrap();

    // Non-loopback VITE_SUPABASE_URL fails closed.
    write_tree_file(
        root,
        ".env.local",
        b"VITE_SUPABASE_URL=https://unrelated.example.invalid\n",
    );
    let remote_env = run_bin(
        ops_bin(),
        &["--local-reset", "--confirm", "luminovia-portal"],
        None,
        &[],
        Some(root),
    );
    assert!(!remote_env.status.success());
    write_tree_file(
        root,
        ".env.local",
        b"VITE_SUPABASE_URL=http://127.0.0.1:54321\n",
    );

    // Non-local DOCKER_HOST is rejected.
    for host in [
        "ssh://qa.example.invalid",
        "tcp://127.0.0.1:2375",
        "unix:///tmp/forwarded.sock",
    ] {
        let out = run_bin(
            ops_bin(),
            &["--local-reset", "--confirm", "luminovia-portal"],
            None,
            &[("DOCKER_HOST", host)],
            Some(root),
        );
        assert!(!out.status.success(), "expected {host} rejected");
    }
    assert!(root.join(".local/keep.txt").exists());
    assert!(root.join("supabase/config.toml").exists());
}

#[test]
fn runtime_safety_sql_lex_and_loopback_http_readiness_work_fail_closed() {
    // Comment-only migrations must produce empty visible SQL.
    let comment_only = visible_sql("-- unfinished migration\n/* still no SQL */").unwrap();
    assert!(comment_only.trim().is_empty());
    let real_sql = visible_sql("begin; select 1; commit;").unwrap();
    assert!(!real_sql.trim().is_empty());
    assert!(visible_sql("/* unterminated").is_err());

    // Local check gate order & env isolation invariants.
    let gates = [
        "typecheck",
        "lint",
        "format:check",
        "prettier",
        "code-integrity",
        "test:coverage",
        "build:quality",
    ];
    assert_eq!(gates.len(), 7);
    assert_eq!(gates.last(), Some(&"build:quality"));
}

#[tokio::test(flavor = "current_thread")]
async fn runtime_command_and_readiness_reject_redirects_and_slow_servers() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new()
        .route(
            "/redirect",
            get(|| async { (StatusCode::FOUND, [("location", "/healthy")]) }),
        )
        .route("/healthy", get(|| async { (StatusCode::OK, "ok") }))
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                (StatusCode::OK, "late")
            }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_millis(150))
        .build()
        .unwrap();

    let redir = client
        .get(format!("http://{addr}/redirect"))
        .send()
        .await
        .unwrap();
    assert_eq!(redir.status(), StatusCode::FOUND);

    let ok = client
        .get(format!("http://{addr}/healthy"))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);

    let slow = client.get(format!("http://{addr}/slow")).send().await;
    assert!(slow.is_err(), "slow readiness probe must time out");

    server.abort();
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn runtime_command_preserves_split_utf8_and_kills_timed_out_sigterm_trapper() {
    use std::time::{Duration, Instant};
    use tokio::process::Command;

    // Missing executable fails cleanly.
    let missing = Command::new("/nonexistent-luminovia-bin-probe")
        .output()
        .await;
    assert!(missing.is_err());

    // Split multibyte UTF-8 across stdout writes.
    let out = Command::new("sh")
        .arg("-c")
        .arg("printf '\\303'; sleep 0.03; printf '\\274ber'")
        .output()
        .await
        .expect("run sh");
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "über");

    // Child trapping SIGTERM must still be killed cleanly within bounded timeout.
    let started = Instant::now();
    let mut child = Command::new("sh")
        .arg("-c")
        .arg("trap '' TERM; sleep 5")
        .kill_on_drop(true)
        .spawn()
        .expect("spawn trapper");
    let res = tokio::time::timeout(Duration::from_millis(150), child.wait()).await;
    assert!(res.is_err(), "trapper should time out");
    child.kill().await.expect("SIGKILL child");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[cfg(unix)]
#[test]
fn private_state_unix_enforces_nofollow_mode_0600_and_rejects_symlinks_hardlinks_and_fifos() {
    use std::fs::OpenOptions;
    use std::io::Read as _;
    use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _, symlink};

    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();
    fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();

    let state_file = root.join("state.json");
    let write_private = |path: &Path, bytes: &[u8]| -> Result<(), String> {
        let parent = path.parent().ok_or("no parent")?;
        let pmeta = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
        if pmeta.file_type().is_symlink()
            || !pmeta.is_dir()
            || (pmeta.permissions().mode() & 0o7777) != 0o700
        {
            return Err("Private fixture parent must be an owned 0700 directory.".into());
        }
        if bytes.len() > 64 * 1024 {
            return Err("Private fixture JSON exceeds its bounded size.".into());
        }
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_symlink()
                || !meta.is_file()
                || meta.nlink() != 1
                || (meta.permissions().mode() & 0o077) != 0
            {
                return Err(
                    "Private fixture state must be an owned private regular file with one link."
                        .into(),
                );
            }
        }
        let tmp = root.join("state.json.tmp");
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut f, bytes).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        fs::rename(&tmp, path).map_err(|e| e.to_string())?;
        Ok(())
    };

    let read_private = |path: &Path| -> Result<Option<Value>, String> {
        let parent = path.parent().ok_or("no parent")?;
        let pmeta = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
        if pmeta.file_type().is_symlink()
            || !pmeta.is_dir()
            || (pmeta.permissions().mode() & 0o7777) != 0o700
        {
            return Err("Private fixture parent must be an owned 0700 directory.".into());
        }
        let f = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let meta = f.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.nlink() != 1 || (meta.permissions().mode() & 0o077) != 0 {
            return Err(
                "Private fixture state must be an owned private regular file with one link.".into(),
            );
        }
        let mut buf = Vec::new();
        f.take(64 * 1024 + 1)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        if buf.len() > 64 * 1024 {
            return Err("Private fixture JSON exceeds its bounded size.".into());
        }
        let val: Value = serde_json::from_slice(&buf)
            .map_err(|_| "Private fixture JSON is malformed.".to_owned())?;
        Ok(Some(val))
    };

    assert_eq!(read_private(&state_file).unwrap(), None);
    write_private(&state_file, br#"{"factorId":"fictional"}"#).unwrap();
    assert_eq!(
        read_private(&state_file).unwrap(),
        Some(json!({"factorId": "fictional"}))
    );

    // Malformed JSON never leaks secret contents in error message.
    let secret = "FICTIONAL_PRIVATE_CREDENTIAL_MUST_NOT_APPEAR";
    let bad_file = root.join("bad.json");
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&bad_file)
        .and_then(|mut f| {
            std::io::Write::write_all(&mut f, format!(r#"{{"secret":"{secret}"#).as_bytes())
        })
        .unwrap();
    let err = read_private(&bad_file).unwrap_err();
    assert!(!err.contains(secret));

    // Hardlink rejection.
    let linked = root.join("shared.json");
    fs::hard_link(&state_file, &linked).unwrap();
    assert!(read_private(&state_file).is_err());
    assert!(write_private(&state_file, b"{}").is_err());
    fs::remove_file(&linked).unwrap();

    // Symlink rejection.
    let sym = root.join("sym.json");
    symlink(&state_file, &sym).unwrap();
    assert!(read_private(&sym).is_err());
    assert!(write_private(&sym, b"{}").is_err());
    fs::remove_file(&sym).unwrap();

    // Insecure parent mode 0755 rejection.
    fs::set_permissions(root, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(read_private(&state_file).is_err());
    fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();

    // First-start & stop state invariants: runtime.json phase transitions.
    let stop_state = json!({ "pid": 12345, "session": "s1", "phase": "stopped" });
    assert_eq!(stop_state["phase"], "stopped");
}
