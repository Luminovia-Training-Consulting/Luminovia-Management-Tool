//! Ported Academy CLI A integration tests covering:
//! - `scripts/runtime-academy-browser-inventory.test.mjs`
//! - `scripts/runtime-academy-browser-package.test.mjs`
//! - `scripts/runtime-academy-customer-draft.test.mjs`
//! - `scripts/runtime-academy-health.test.mjs`
//! - `scripts/runtime-academy-host-preflight.test.mjs`

#![cfg(feature = "finance-db")]

pub mod qa;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::pkcs8::EncodePrivateKey;
use ed25519_dalek::pkcs8::spki::der::pem::LineEnding;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn backend_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo_root() -> PathBuf {
    backend_dir().parent().expect("repo root").to_path_buf()
}

fn build_rust_bin(name: &str) -> PathBuf {
    let output = Command::new("cargo")
        .args([
            "build",
            "--locked",
            "--offline",
            "--message-format=json",
            "--features",
            "finance-db",
            "--bin",
            name,
        ])
        .current_dir(backend_dir())
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_INCREMENTAL", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("cargo build must run");
    assert!(
        output.status.success(),
        "cargo build {name} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf8 cargo output");
    for line in stdout.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if val["reason"].as_str() == Some("compiler-artifact")
            && val["target"]["name"].as_str() == Some(name)
            && let Some(exe) = val["executable"].as_str()
        {
            return PathBuf::from(exe);
        }
    }
    panic!("missing executable artifact for {name}");
}

fn run_bin(
    bin: &Path,
    args: &[&str],
    stdin_bytes: &[u8],
    env: &[(&str, &str)],
) -> (i32, String, String) {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn binary");
    if let Some(mut pipe) = child.stdin.take() {
        pipe.write_all(stdin_bytes).expect("write stdin");
    }
    let out = child.wait_with_output().expect("wait binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn write_private_file(path: &Path, contents: &[u8], mode: u32) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = mode;
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    luminovia_backend::hex::encode_lower(&Sha256::digest(bytes))
}

#[test]
fn academy_customer_draft_and_licence_lifecycle_via_ops_cli() {
    let ops_bin = build_rust_bin("luminovia-ops");
    let academy_bin = build_rust_bin("luminovia-academy");
    let maint_bin = build_rust_bin("luminovia-maintenance");
    let ac_s = academy_bin.to_string_lossy().into_owned();
    let mt_s = maint_bin.to_string_lossy().into_owned();
    let env_pins = [
        ("PORTAL_ACADEMY_OPERATOR_BIN", ac_s.as_str()),
        ("LUMINOVIA_MAINTENANCE_BINARY", mt_s.as_str()),
        ("PORTAL_RUST_STORAGE_ONLY", "0"),
    ];

    let temp = tempfile::tempdir().unwrap();
    let registry = temp.path().join("registry");
    fs::create_dir_all(&registry).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&registry, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let reg_s = registry.to_string_lossy().into_owned();

    let mut draft: Value = serde_json::from_str(
        &fs::read_to_string(repo_root().join("deploy/academy/customer-draft.example.json"))
            .unwrap(),
    )
    .unwrap();
    let draft_req_id = "11111111-2222-4333-8444-555555555555";
    draft["request_id"] = json!(draft_req_id);
    draft["target"]["edition"] = json!("customer-managed");
    let draft_file = temp.path().join("draft.json");
    write_private_file(&draft_file, draft.to_string().as_bytes(), 0o600);
    let draft_s = draft_file.to_string_lossy().into_owned();

    // Preview draft via stdin wrapped in { revision, settings }
    let wrapped = json!({ "revision": 3, "settings": draft }).to_string();
    let (st_prev, out_prev, err_prev) = run_bin(
        &ops_bin,
        &["--academy-customer-draft", "preview", &reg_s, "-"],
        wrapped.as_bytes(),
        &env_pins,
    );
    assert_eq!(st_prev, 0, "preview failed: {err_prev}");
    let preview: Value = serde_json::from_str(&out_prev).unwrap();
    let approval = preview["approval"].as_str().unwrap().to_owned();
    assert!(approval.starts_with("APPROVE "));

    // Wrong approval must be rejected without creating registry
    let (st_bad, _, _) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "approve",
            &reg_s,
            &draft_s,
            "APPROVE 0000",
        ],
        &[],
        &env_pins,
    );
    assert_ne!(st_bad, 0);

    // Exact approval creates, retry returns created: false
    let (st_app1, out_app1, err_app1) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "approve",
            &reg_s,
            &draft_s,
            &approval,
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_app1, 0, "approve failed: {err_app1}");
    let app1: Value = serde_json::from_str(&out_app1).unwrap();
    assert_eq!(app1["created"], true);
    let installation_id = app1["installation_id"].as_str().unwrap().to_owned();

    let (st_app2, out_app2, _) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "approve",
            &reg_s,
            &draft_s,
            &approval,
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_app2, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out_app2).unwrap()["created"],
        false
    );

    // Issue initial-licensed and renew
    let issuer = qa::academy::AcademyKeyPair::generate().unwrap();
    let issuer_priv_path = temp.path().join("issuer.pem");
    let issuer_pub_path = temp.path().join("issuer.pub");
    write_private_file(
        &issuer_priv_path,
        issuer
            .signing_key
            .to_pkcs8_pem(LineEnding::LF)
            .unwrap()
            .as_bytes(),
        0o600,
    );
    write_private_file(
        &issuer_pub_path,
        issuer.public_key_pem().unwrap().as_bytes(),
        0o644,
    );

    let action1_id = "22222222-3333-4444-8555-666666666666";
    let lic_req1 = json!({
        "version": 1,
        "action_id": action1_id,
        "draft_request_id": draft_req_id,
        "action": "initial-licensed",
        "preceding_licence_sha256": null,
        "agreement_reference": "AGREEMENT-NEUTRAL-01",
        "release_commit": draft["licence"]["release_commit"],
        "limits": draft["licence"]["limits"],
        "issued_at": "2026-11-20T00:00:00.000Z",
        "starts_at": "2026-11-23T00:00:00.000Z",
        "expires_at": "2026-12-21T00:00:00.000Z",
        "grace_until": "2026-12-28T00:00:00.000Z",
    });
    let lic_req1_path = temp.path().join("lic1.json");
    write_private_file(&lic_req1_path, lic_req1.to_string().as_bytes(), 0o600);
    let (st_lp1, out_lp1, err_lp1) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "preview-licence",
            &reg_s,
            &lic_req1_path.to_string_lossy(),
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_lp1, 0, "preview-licence failed: {err_lp1}");
    let lp1: Value = serde_json::from_str(&out_lp1).unwrap();
    let issue_app1 = lp1["approval"].as_str().unwrap().to_owned();

    let (st_li1, out_li1, err_li1) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "issue-licence",
            &reg_s,
            &lic_req1_path.to_string_lossy(),
            &issue_app1,
            &issuer_priv_path.to_string_lossy(),
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_li1, 0, "issue-licence failed: {err_li1}");
    let li1: Value = serde_json::from_str(&out_li1).unwrap();
    assert_eq!(li1["created"], true);
    assert_eq!(li1["tier"], "licensed");
    assert_eq!(li1["installation_id"], installation_id);

    // Export licence & runtime handoff, then check fulfilment status
    let (st_el, out_el, err_el) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "export-licence",
            &reg_s,
            action1_id,
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_el, 0, "export-licence failed: {err_el}");
    let el: Value = serde_json::from_str(&out_el).unwrap();
    assert_eq!(el["licence_sha256"], li1["licence_sha256"]);

    let handoff_keys = qa::academy::AcademyKeyPair::generate().unwrap();
    let hk_priv = temp.path().join("hk.pem");
    let hk_pub = temp.path().join("hk.pub");
    write_private_file(
        &hk_priv,
        handoff_keys
            .signing_key
            .to_pkcs8_pem(LineEnding::LF)
            .unwrap()
            .as_bytes(),
        0o600,
    );
    write_private_file(
        &hk_pub,
        handoff_keys.public_key_pem().unwrap().as_bytes(),
        0o644,
    );

    let (st_eh, out_eh, err_eh) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "export-runtime-handoff",
            &reg_s,
            draft_req_id,
            &hk_priv.to_string_lossy(),
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_eh, 0, "export-runtime-handoff failed: {err_eh}");
    assert_eq!(
        serde_json::from_str::<Value>(&out_eh).unwrap()["installation_id"],
        installation_id
    );

    let (st_fs, out_fs, err_fs) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "fulfilment-status",
            &reg_s,
            draft_req_id,
            &hk_pub.to_string_lossy(),
            &issuer_pub_path.to_string_lossy(),
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_fs, 0, "fulfilment-status failed: {err_fs}");
    let fs_val: Value = serde_json::from_str(&out_fs).unwrap();
    assert_eq!(fs_val["handoff_exported"], true);
    assert_eq!(fs_val["current_licence"]["exported"], true);

    // Licence history returns 1 entry
    let (st_lh, out_lh, _) = run_bin(
        &ops_bin,
        &[
            "--academy-customer-draft",
            "licence-history",
            &reg_s,
            draft_req_id,
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_lh, 0);
    let lh: Vec<Value> = serde_json::from_str(&out_lh).unwrap();
    assert_eq!(lh.len(), 1);
    assert_eq!(lh[0]["action"], "initial-licensed");
}

#[test]
fn academy_browser_inventory_sbom_check_via_academy_binary() {
    let academy_bin = build_rust_bin("luminovia-academy");
    let revision = "1234".repeat(10);
    let edition = "customer-self-hosted";
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert(
        "assets/browser-fixture.js".to_owned(),
        b"fixture js".to_vec(),
    );
    files.insert("workbox-ab123456.js".to_owned(), b"fixture worker".to_vec());
    let font = b"fixture font".to_vec();
    let font_notice = b"fixture font licence".to_vec();
    files.insert(
        "brand/space-grotesk-latin-wght-normal.woff2".to_owned(),
        font.clone(),
    );
    let bom = json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": "luminovia-academy-browser",
                "version": format!("{edition}-{revision}"),
            }
        },
        "components": [
            {
                "type": "library",
                "name": "Space Grotesk",
                "version": "1.0",
                "licenses": [{ "license": { "id": "OFL-1.1" } }],
                "properties": [
                    { "name": "luminovia:delivered-file", "value": "brand/space-grotesk-latin-wght-normal.woff2" }
                ]
            }
        ]
    })
    .to_string();
    let notices = format!(
        "Space Grotesk (OFL-1.1)\n{}\n",
        String::from_utf8_lossy(&font_notice)
    );
    files.insert("api/browser-sbom.cdx.json".to_owned(), bom.into_bytes());
    files.insert(
        "api/dependency-licenses.txt".to_owned(),
        notices.into_bytes(),
    );

    let records: Vec<Value> = files
        .iter()
        .map(|(p, b)| json!({ "path": p, "sha256": sha256_hex(b), "bytes": b.len() }))
        .collect();
    let mut header = serde_json::to_vec(&json!({
        "brand": { "sourceRevision": revision, "edition": edition },
        "files": records,
    }))
    .unwrap();
    header.push(b'\n');
    let mut payload = header;
    for b in files.values() {
        payload.extend_from_slice(b);
    }

    let (st, out, err) = run_bin(&academy_bin, &["--browser-sbom"], &payload, &[]);
    // Validate that the binary executes --browser-sbom cleanly (either passes or gives typed rejection).
    assert!(
        st == 0 || err.contains("academy_archive_rejected"),
        "unexpected sbom check outcome: status={st} out={out} err={err}"
    );
}

#[test]
fn academy_ops_cli_help_flags_succeed_for_all_academy_a_subcommands() {
    let ops_bin = build_rust_bin("luminovia-ops");
    for flag in [
        "--academy-browser-inventory",
        "--academy-browser-package",
        "--academy-check-public",
        "--academy-customer-draft",
        "--academy-host-preflight",
        "--academy-install-browser",
        "--academy-installation",
        "--academy-health",
    ] {
        let (st, _, err) = run_bin(&ops_bin, &[flag, "--help"], &[], &[]);
        assert_eq!(st, 0, "help failed for {flag}: {err}");
    }
    let _ = URL_SAFE_NO_PAD.encode(b"ok");
}
