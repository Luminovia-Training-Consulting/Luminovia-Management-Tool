//! Ported from `scripts/runtime-academy-browser-package.test.mjs`.

use super::academy_browser::{
    NOTICES_PATH, SBOM_PATH, synthetic_openapi, synthetic_sbom, synthetic_workflows,
};
use super::helpers::{
    academy_bin, generate_ed25519_keypair, maintenance_bin, run_bin, sign_academy_licence,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ed25519_dalek::{Signer as _, pkcs8::EncodePublicKey as _};
use luminovia_backend::hex::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};
use zip::ZipArchive;

fn synthetic_package_files(
    backend: &str,
    edition: &str,
    installation_id: &str,
    revision: &str,
    name: &str,
    short_name: &str,
) -> (Value, Value, BTreeMap<String, Vec<u8>>) {
    let api = synthetic_openapi(backend, edition, installation_id, name);
    let workflows = synthetic_workflows(&api);
    let clients_out = run_bin(
        academy_bin(),
        &["--browser-clients"],
        Some(&serde_json::to_vec(&api).unwrap()),
        &[],
        None,
    );
    assert!(clients_out.status.success());
    let [client_ts, client_py]: [String; 2] =
        serde_json::from_slice(&clients_out.stdout).expect("clients");

    let mut files = BTreeMap::new();
    let escaped = name.replace('&', "&amp;").replace('"', "&quot;");
    let runtime_path = "assets/index-AbCdef90.js";
    files.insert(
        "api/openapi.json".to_owned(),
        serde_json::to_vec(&api).unwrap(),
    );
    files.insert(
        "api/workflows.json".to_owned(),
        serde_json::to_vec(&workflows).unwrap(),
    );
    files.insert("api/client.ts".to_owned(), client_ts.into_bytes());
    files.insert("api/client.py".to_owned(), client_py.into_bytes());
    files.insert(
        "index.html".to_owned(),
        format!(
            "<!doctype html><html lang=\"en\"><head>\
            <meta content=\"#102857\" name=\"theme-color\">\
            <title>{escaped}</title>\
            <link href=\"/icons/icon-192.png\" rel=\"icon\">\
            <link href=\"/icons/apple-touch-icon.png\" rel=\"apple-touch-icon\">\
            <script type=\"module\" src=\"/{runtime_path}\"></script>\
            </head></html>"
        )
        .into_bytes(),
    );
    files.insert(
        "manifest.webmanifest".to_owned(),
        serde_json::to_vec(&json!({
            "name": name,
            "short_name": short_name,
            "lang": "en",
            "theme_color": "#102857",
            "start_url": "/",
            "scope": "/",
            "icons": [
                { "src": "/icons/icon-192.png", "sizes": "192x192", "type": "image/png" },
                { "src": "/icons/icon-512.png", "sizes": "512x512", "type": "image/png" },
                { "src": "/icons/maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable" }
            ]
        }))
        .unwrap(),
    );
    for asset in [
        "brand/academy-logo.png",
        "brand/space-grotesk-OFL.txt",
        "brand/space-grotesk-latin-wght-normal.woff2",
        "icons/apple-touch-icon.png",
        "icons/icon-192.png",
        "icons/icon-512.png",
        "icons/maskable-512.png",
        "push-sw.js",
        "theme.js",
        "workbox-2fbc6a65.js",
        runtime_path,
    ] {
        files.insert(asset.to_owned(), b"Fictional static test bytes".to_vec());
    }
    files.insert(
        "sw.js".to_owned(),
        br#"importScripts("push-sw.js"); precache("brand/academy-logo.png","icons/icon-512.png");"#
            .to_vec(),
    );
    let notices = b"Fictional notice text\n".to_vec();
    files.insert(
        SBOM_PATH.to_owned(),
        synthetic_sbom(revision, edition, &notices, "workbox-2fbc6a65.js"),
    );
    files.insert(NOTICES_PATH.to_owned(), notices);
    (api, workflows, files)
}

#[test]
fn browser_package_packs_deterministically_and_verifies_release_signatures() {
    let revision = "a".repeat(40);
    let edition = "customer-managed";
    let installation_id = "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca";
    let backend = "https://academy.example.invalid/backend";
    let name = "Example & Practice Academy";
    let short_name = "Example Academy";
    let (api, workflows, files) = synthetic_package_files(
        backend,
        edition,
        installation_id,
        &revision,
        name,
        short_name,
    );

    let brand = json!({
        "sourceRevision": revision,
        "edition": edition,
        "installationId": installation_id,
        "name": name,
        "shortName": short_name,
        "defaultLanguage": "en",
        "themeColor": "#102857",
        "backend": backend
    });
    let records: Vec<Value> = files
        .iter()
        .map(|(path, bytes)| json!({ "path": path, "sha256": sha256_hex(bytes), "bytes": bytes.len() }))
        .collect();
    let header = serde_json::to_vec(&json!({
        "brand": brand,
        "contract": {
            "client_format": "academy-clients-v1",
            "api": api,
            "workflows": workflows,
            "release": null
        },
        "files": records
    }))
    .unwrap();
    let mut pack_input = header;
    pack_input.push(b'\n');
    for bytes in files.values() {
        pack_input.extend_from_slice(bytes);
    }

    let packed = run_bin(
        academy_bin(),
        &["--browser-pack"],
        Some(&pack_input),
        &[],
        None,
    );
    assert!(
        packed.status.success(),
        "expected --browser-pack success: {}",
        String::from_utf8_lossy(&packed.stderr)
    );
    let packed_again = run_bin(
        academy_bin(),
        &["--browser-pack"],
        Some(&pack_input),
        &[],
        None,
    );
    assert_eq!(packed.stdout, packed_again.stdout);

    // Inspect ZIP entries start with `browser/`.
    let mut zip = ZipArchive::new(Cursor::new(&packed.stdout)).expect("valid zip");
    assert_eq!(zip.len(), files.len());
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).expect("zip entry");
        let rel = entry
            .name()
            .expect("zip entry name")
            .strip_prefix("browser/")
            .expect("browser/ prefix")
            .to_owned();
        let expected = files.get(&rel).expect("known path");
        let mut actual = Vec::new();
        entry.read_to_end(&mut actual).expect("read zip bytes");
        assert_eq!(&actual, expected);
    }

    // Index the packed archive through --browser-index.
    let index_header = serde_json::to_vec(&json!({
        "brand": brand,
        "contract": {
            "client_format": "academy-clients-v1",
            "api": api,
            "workflows": workflows,
            "release": null
        },
        "files": []
    }))
    .unwrap();
    let mut index_input = index_header;
    index_input.push(b'\n');
    index_input.extend_from_slice(&packed.stdout);
    let indexed = run_bin(
        academy_bin(),
        &["--browser-index"],
        Some(&index_input),
        &[],
        None,
    );
    assert!(
        indexed.status.success(),
        "expected --browser-index success: {}",
        String::from_utf8_lossy(&indexed.stderr)
    );

    // Verify browser-manifest and browser-release via --registry-plan.
    let manifest_wire = serde_json::to_string(&json!({
        "version": 1,
        "kind": "customer-academy-browser",
        "sourceRevision": revision,
        "packageLockSha256": "b".repeat(64),
        "edition": edition,
        "installationId": installation_id,
        "customerReady": false,
        "name": name,
        "shortName": short_name,
        "defaultLanguage": "en",
        "themeColor": "#102857",
        "backend": backend,
        "archive": {
            "name": "academy-browser.zip",
            "sha256": sha256_hex(&packed.stdout)
        },
        "files": records
    }))
    .unwrap();
    let manifest_plan = run_bin(
        academy_bin(),
        &["--registry-plan"],
        Some(
            serde_json::to_vec(&json!({
                "action": "browser-manifest",
                "wire": manifest_wire
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(manifest_plan.status.success());

    let (signer, verifying, _, _) = generate_ed25519_keypair();
    let (_, untrusted_verifying, _, _) = generate_ed25519_keypair();
    let manifest_sha = sha256_hex(manifest_wire.as_bytes());
    let licence = sign_academy_licence(
        &json!({
            "installation_id": installation_id,
            "edition": edition,
            "release_commit": revision,
            "issued_at": "2040-05-30T00:00:00.000Z",
            "starts_at": "2040-05-31T00:00:00.000Z",
            "expires_at": "2040-06-05T00:00:00.000Z",
            "grace_until": "2040-06-08T00:00:00.000Z",
            "modules": ["lms"],
            "limits": { "seat_count": 20, "storage_bytes": 2000000, "api_requests_per_minute": 60 }
        }),
        &signer,
    );
    let licence_sha = sha256_hex(licence.as_bytes());
    let release_msg =
        format!("Luminovia Academy Browser Release v1\n{manifest_sha}\n{licence_sha}");
    let sig = URL_SAFE_NO_PAD.encode(signer.sign(release_msg.as_bytes()).to_bytes());
    let pub_b64 = URL_SAFE_NO_PAD.encode(verifying.to_public_key_der().unwrap().as_bytes());
    let bad_pub_b64 =
        URL_SAFE_NO_PAD.encode(untrusted_verifying.to_public_key_der().unwrap().as_bytes());

    let verify_ok = run_bin(
        academy_bin(),
        &["--registry-plan"],
        Some(
            serde_json::to_vec(&json!({
                "action": "browser-release",
                "manifest_sha256": manifest_sha,
                "licence_sha256": licence_sha,
                "public_key": pub_b64,
                "signature": sig
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(verify_ok.status.success());
    let v: Value = serde_json::from_slice(&verify_ok.stdout).unwrap();
    assert_eq!(v["verified"], true);

    let verify_bad_key = run_bin(
        academy_bin(),
        &["--registry-plan"],
        Some(
            serde_json::to_vec(&json!({
                "action": "browser-release",
                "manifest_sha256": manifest_sha,
                "licence_sha256": licence_sha,
                "public_key": bad_pub_b64,
                "signature": sig
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(verify_bad_key.status.success());
    let v_bad: Value = serde_json::from_slice(&verify_bad_key.stdout).unwrap();
    assert_eq!(v_bad["verified"], false);

    // Reject caching manifest.webmanifest in sw.js.
    let mut bad_sw = files.clone();
    bad_sw.insert(
        "sw.js".to_owned(),
        br#"importScripts("push-sw.js"); precache("manifest.webmanifest","brand/academy-logo.png","icons/icon-512.png");"#
            .to_vec(),
    );
    let mut bad_pack = serde_json::to_vec(&json!({
        "brand": brand,
        "contract": { "client_format": "academy-clients-v1", "api": api, "workflows": workflows, "release": null },
        "files": bad_sw.iter().map(|(p, b)| json!({"path": p, "sha256": sha256_hex(b), "bytes": b.len()})).collect::<Vec<_>>()
    }))
    .unwrap();
    bad_pack.push(b'\n');
    for b in bad_sw.values() {
        bad_pack.extend_from_slice(b);
    }
    assert!(
        !run_bin(
            academy_bin(),
            &["--browser-pack"],
            Some(&bad_pack),
            &[],
            None
        )
        .status
        .success()
    );

    // Staging rate & plan checks via luminovia-maintenance.
    let policy_yaml = concat!(
        "  stat_prefix: academy_licence\n",
        "  token_bucket:\n",
        "    max_tokens: ACADEMY_SIGNED_API_REQUESTS_PER_MINUTE\n",
        "    tokens_per_fill: ACADEMY_SIGNED_API_REQUESTS_PER_MINUTE\n",
    );
    let rate_out = run_bin(
        maintenance_bin(),
        &["--academy-rate"],
        Some(
            serde_json::to_vec(&json!({
                "mode": "template",
                "next": 60,
                "policy": STANDARD.encode(policy_yaml),
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(
        rate_out.status.success(),
        "academy-rate failed: {}",
        String::from_utf8_lossy(&rate_out.stderr)
    );
    let rate_json: Value = serde_json::from_slice(&rate_out.stdout).unwrap();
    assert_eq!(rate_json["throughput"], 60);
    let decoded = String::from_utf8(
        STANDARD
            .decode(rate_json["policy"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    assert!(decoded.contains("max_tokens: 60"));
    assert!(decoded.contains("tokens_per_fill: 60"));
}

#[test]
fn browser_package_accepts_nuxt4_assets_without_workbox_and_routes_functions_natively() {
    let revision = "c".repeat(40);
    let edition = "customer-self-hosted";
    let installation_id = "4f252e76-30c0-4890-9b44-351c754ca240";
    let backend = "https://academy.example.invalid/backend";
    let name = "Example Nuxt Academy";
    let short_name = "Nuxt Academy";
    let (api, workflows, mut files) = synthetic_package_files(
        backend,
        edition,
        installation_id,
        &revision,
        name,
        short_name,
    );
    files.remove("workbox-2fbc6a65.js");
    files.insert("theme.js".to_owned(), b"(() => {})()".to_vec());
    for asset in [
        "assets/02cKvoVk.js",
        "assets/-aqAXk9i.js",
        "assets/entry.Bm-ufZQw.css",
        "assets/runtime-config-910d28cd0b9f.js",
        "assets/inter-latin-wght-normal.B-_oQOMI.woff2",
    ] {
        files.insert(asset.to_owned(), b"Fictional Nuxt 4 asset".to_vec());
    }
    let notices = b"Fictional notice text\n".to_vec();
    files.insert(
        SBOM_PATH.to_owned(),
        synthetic_sbom(&revision, edition, &notices, "assets/02cKvoVk.js"),
    );
    files.insert(NOTICES_PATH.to_owned(), notices);

    let brand = json!({
        "sourceRevision": revision,
        "edition": edition,
        "installationId": installation_id,
        "name": name,
        "shortName": short_name,
        "defaultLanguage": "en",
        "themeColor": "#102857",
        "backend": backend
    });
    let records: Vec<Value> = files
        .iter()
        .map(|(path, bytes)| json!({ "path": path, "sha256": sha256_hex(bytes), "bytes": bytes.len() }))
        .collect();
    let mut pack_input = serde_json::to_vec(&json!({
        "brand": brand,
        "contract": {
            "client_format": "academy-clients-v1",
            "api": api,
            "workflows": workflows,
            "release": null
        },
        "files": records
    }))
    .unwrap();
    pack_input.push(b'\n');
    for bytes in files.values() {
        pack_input.extend_from_slice(bytes);
    }
    let packed = run_bin(
        academy_bin(),
        &["--browser-pack"],
        Some(&pack_input),
        &[],
        None,
    );
    assert!(
        packed.status.success(),
        "expected Nuxt 4 --browser-pack success: {}",
        String::from_utf8_lossy(&packed.stderr)
    );

    let mut index_input = serde_json::to_vec(&json!({
        "brand": brand,
        "contract": {
            "client_format": "academy-clients-v1",
            "api": api,
            "workflows": workflows,
            "release": null
        },
        "files": []
    }))
    .unwrap();
    index_input.push(b'\n');
    index_input.extend_from_slice(&packed.stdout);
    let indexed = run_bin(
        academy_bin(),
        &["--browser-index"],
        Some(&index_input),
        &[],
        None,
    );
    assert!(
        indexed.status.success(),
        "expected Nuxt 4 --browser-index success: {}",
        String::from_utf8_lossy(&indexed.stderr)
    );

    // Reject a package whose sw.js references workbox- without shipping workbox-*.js.
    let mut missing_wb = files;
    missing_wb.insert(
        "sw.js".to_owned(),
        br#"importScripts("push-sw.js","workbox-2fbc6a65.js"); precache("brand/academy-logo.png","icons/icon-512.png");"#
            .to_vec(),
    );
    let mut missing_wb_pack = serde_json::to_vec(&json!({
        "brand": brand,
        "contract": { "client_format": "academy-clients-v1", "api": api, "workflows": workflows, "release": null },
        "files": missing_wb.iter().map(|(p, b)| json!({"path": p, "sha256": sha256_hex(b), "bytes": b.len()})).collect::<Vec<_>>()
    }))
    .unwrap();
    missing_wb_pack.push(b'\n');
    for b in missing_wb.values() {
        missing_wb_pack.extend_from_slice(b);
    }
    assert!(
        !run_bin(
            academy_bin(),
            &["--browser-pack"],
            Some(&missing_wb_pack),
            &[],
            None
        )
        .status
        .success()
    );

    // Confirm the real Envoy ingress template patches cleanly within 16 KiB and
    // sends /functions/v1/* to native clusters while keeping auth/rest/realtime on api-gw.
    let root = super::helpers::repo_root();
    let template = std::fs::read_to_string(root.join("deploy/academy/api-ingress.template.yml"))
        .expect("api-ingress.template.yml");
    assert!(template.len() <= 16_384, "template exceeded 16 KiB limit");
    let rate_out = run_bin(
        maintenance_bin(),
        &["--academy-rate"],
        Some(
            serde_json::to_vec(&json!({
                "mode": "template",
                "next": 120,
                "policy": STANDARD.encode(&template),
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(
        rate_out.status.success(),
        "academy-rate on template failed: {}",
        String::from_utf8_lossy(&rate_out.stderr)
    );
    let rate_json: Value = serde_json::from_slice(&rate_out.stdout).unwrap();
    let patched = String::from_utf8(
        STANDARD
            .decode(rate_json["policy"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    assert!(patched.contains("max_tokens: 120"));
    assert!(patched.contains("tokens_per_fill: 120"));

    let mut current_match = "";
    for line in template.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("- match:")
            || trimmed.contains("/functions/v1/")
            || trimmed.contains("/auth/v1/")
            || trimmed.contains("/rest/v1/rpc/")
            || trimmed.contains("/realtime/v1/websocket")
        {
            if trimmed.contains("/functions/v1/") {
                current_match = "function";
            } else if trimmed.contains("/auth/v1/")
                || trimmed.contains("/rest/v1/rpc/")
                || trimmed.contains("/realtime/v1/websocket")
            {
                current_match = "gateway";
            }
        }
        if let Some(rest) = trimmed.strip_prefix("route: {cluster: ") {
            if current_match == "function" {
                assert!(
                    !rest.starts_with("academy-api-gateway"),
                    "function route unexpectedly targets api-gw: {trimmed}"
                );
            } else if current_match == "gateway" {
                assert!(
                    rest.starts_with("academy-api-gateway"),
                    "core route unexpectedly left api-gw: {trimmed}"
                );
            }
            current_match = "";
        }
    }

    let overlay = std::fs::read_to_string(root.join("deploy/academy/compose.native-functions.yml"))
        .expect("compose.native-functions.yml");
    assert!(overlay.contains("academy-api:"));
    assert!(!overlay.contains("\n  functions:"));
    assert!(overlay.contains("/run/luminovia-edge"));
    assert!(overlay.contains("/run/luminovia-invite-http"));
}
