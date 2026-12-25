//! Ported from:
//! - `scripts/runtime-academy-browser-inventory.test.mjs`
//! - `scripts/runtime-academy-client-assets.test.mjs`

#[cfg(unix)]
use super::helpers::write_tree_file;
use super::helpers::{academy_bin, run_bin};
use luminovia_backend::hex::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use tempfile::TempDir;

pub(super) const SBOM_PATH: &str = "api/browser-sbom.cdx.json";
pub(super) const NOTICES_PATH: &str = "api/dependency-licenses.txt";

pub(super) fn synthetic_openapi(
    backend: &str,
    edition: &str,
    installation_id: &str,
    name: &str,
) -> Value {
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": format!("{name} API"),
            "version": "1.39.0",
            "description": "Synthetic Academy API contract for offline client and package tests."
        },
        "servers": [{ "url": backend }],
        "x-portal-installation": {
            "installation_id": installation_id,
            "edition": edition,
            "customer_ready": false
        },
        "paths": {
            "/rest/v1/rpc/installation_capabilities": {
                "get": {
                    "operationId": "readAcademyInstallationCapabilities",
                    "security": [{ "apiKey": [] }],
                    "responses": {
                        "200": {
                            "description": "OK",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "properties": {
                                            "installation_id": { "const": installation_id },
                                            "edition": { "const": edition }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "/functions/v1/accounts/v1/academy/invitations/{id}/retry": {
                "post": {
                    "operationId": "retryAcademyInvitationDelivery",
                    "security": [{ "apiKey": [], "bearerAuth": [] }],
                    "parameters": [
                        {
                            "name": "id",
                            "in": "path",
                            "required": true,
                            "schema": { "type": "string", "format": "uuid" }
                        }
                    ],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": { "schema": { "type": "object" } }
                        }
                    },
                    "responses": { "200": { "description": "OK" } }
                }
            },
            "/functions/v1/company-integration": {
                "get": {
                    "operationId": "integrationCourseIndex",
                    "security": [{ "integrationKey": [] }],
                    "parameters": [
                        { "name": "limit", "in": "query", "required": false, "schema": { "type": "integer" } },
                        { "name": "after", "in": "query", "required": false, "schema": { "type": "string" } }
                    ],
                    "responses": {
                        "200": { "description": "OK" },
                        "429": { "description": "Rate limited" }
                    }
                }
            },
            "/rest/v1/rpc/admin_audit_events": {
                "get": {
                    "operationId": "native_admin_audit_events",
                    "security": [{ "apiKey": [], "bearerAuth": [] }],
                    "responses": { "200": { "description": "OK" } }
                }
            },
            "/functions/v1/human-login": {
                "post": {
                    "operationId": "humanLogin",
                    "security": [],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": { "schema": { "type": "object" } }
                        }
                    },
                    "responses": { "302": { "description": "Redirect" } }
                }
            }
        },
        "components": {
            "securitySchemes": {
                "apiKey": { "type": "apiKey", "in": "header", "name": "apikey" },
                "bearerAuth": { "type": "http", "scheme": "bearer" },
                "integrationKey": { "type": "http", "scheme": "bearer" }
            }
        }
    })
}

pub(super) fn synthetic_workflows(api: &Value) -> Value {
    json!({
        "apiVersion": api["info"]["version"],
        "installation": api["x-portal-installation"],
        "workflows": []
    })
}

fn build_sbom_payload(files: &BTreeMap<String, Vec<u8>>, revision: &str, edition: &str) -> Vec<u8> {
    let records: Vec<Value> = files
        .iter()
        .map(|(path, bytes)| {
            json!({
                "path": path,
                "sha256": sha256_hex(bytes),
                "bytes": bytes.len(),
            })
        })
        .collect();
    let header = serde_json::to_vec(&json!({
        "brand": { "sourceRevision": revision, "edition": edition },
        "contract": null,
        "files": records,
    }))
    .expect("serialize sbom header");
    let mut payload = Vec::with_capacity(header.len() + 1);
    payload.extend_from_slice(&header);
    payload.push(b'\n');
    for bytes in files.values() {
        payload.extend_from_slice(bytes);
    }
    payload
}

pub(super) fn synthetic_sbom(
    revision: &str,
    edition: &str,
    notices: &[u8],
    shipped_worker: &str,
) -> Vec<u8> {
    let notices_sha = sha256_hex(notices);
    serde_json::to_vec_pretty(&json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "serialNumber": format!("urn:uuid:00000000-0000-4000-8000-{}", &revision[..12]),
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": "Luminovia Academy",
                "version": revision
            },
            "properties": [
                { "name": "academy:edition", "value": edition },
                { "name": "academy:dependency-notices-sha256", "value": notices_sha }
            ]
        },
        "components": [{
            "bom-ref": "fixture-worker@1.0.0",
            "type": "library",
            "name": "fixture-worker",
            "version": "1.0.0",
            "licenses": [{ "license": { "id": "MIT" } }],
            "properties": [{ "name": "academy:shipped-in", "value": shipped_worker }]
        }]
    }))
    .expect("sbom json")
}

#[test]
fn browser_inventory_validates_sbom_and_rejects_tampered_notices_or_edition() {
    let revision = "1234".repeat(10);
    let edition = "customer-self-hosted";
    let runtime = "assets/browser-fixture.js";
    let worker = "workbox-ab123456.js";
    let notices = b"Fictional fixture-ui licence\n".to_vec();
    let sbom = synthetic_sbom(&revision, edition, &notices, worker);

    let mut files = BTreeMap::new();
    files.insert(runtime.to_owned(), b"fixture browser module".to_vec());
    files.insert(worker.to_owned(), b"fixture library\n".to_vec());
    files.insert(
        "brand/space-grotesk-latin-wght-normal.woff2".to_owned(),
        b"fixture font".to_vec(),
    );
    files.insert(SBOM_PATH.to_owned(), sbom);
    files.insert(NOTICES_PATH.to_owned(), notices);

    let ok_out = run_bin(
        academy_bin(),
        &["--browser-sbom"],
        Some(&build_sbom_payload(&files, &revision, edition)),
        &[],
        None,
    );
    assert!(
        ok_out.status.success(),
        "expected --browser-sbom success, got stderr: {}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    assert_eq!(ok_out.stdout, b"ok");

    let mut without_notices = files.clone();
    without_notices.remove(NOTICES_PATH);
    let missing_out = run_bin(
        academy_bin(),
        &["--browser-sbom"],
        Some(&build_sbom_payload(&without_notices, &revision, edition)),
        &[],
        None,
    );
    assert!(!missing_out.status.success());

    let wrong_edition = run_bin(
        academy_bin(),
        &["--browser-sbom"],
        Some(&build_sbom_payload(&files, &revision, "customer-managed")),
        &[],
        None,
    );
    assert!(!wrong_edition.status.success());
    assert!(String::from_utf8_lossy(&wrong_edition.stderr).contains("differs"));

    let mut tampered = files.clone();
    tampered.insert(
        NOTICES_PATH.to_owned(),
        b"Changed dependency notices".to_vec(),
    );
    let tampered_out = run_bin(
        academy_bin(),
        &["--browser-sbom"],
        Some(&build_sbom_payload(&tampered, &revision, edition)),
        &[],
        None,
    );
    assert!(!tampered_out.status.success());

    let mut no_wb = files;
    no_wb.remove(worker);
    let nuxt_chunk = "assets/02cKvoVk.js";
    let notices = b"Fictional fixture-ui licence\n".to_vec();
    no_wb.insert(nuxt_chunk.to_owned(), b"export default 1".to_vec());
    no_wb.insert("sw.js".to_owned(), b"importScripts('/push-sw.js')".to_vec());
    no_wb.insert(
        SBOM_PATH.to_owned(),
        synthetic_sbom(&revision, edition, &notices, nuxt_chunk),
    );
    no_wb.insert(NOTICES_PATH.to_owned(), notices);
    let no_wb_ok = run_bin(
        academy_bin(),
        &["--browser-sbom"],
        Some(&build_sbom_payload(&no_wb, &revision, edition)),
        &[],
        None,
    );
    assert!(
        no_wb_ok.status.success(),
        "expected workbox-free --browser-sbom success: {}",
        String::from_utf8_lossy(&no_wb_ok.stderr)
    );

    no_wb.insert(
        "sw.js".to_owned(),
        b"importScripts('/push-sw.js', '/workbox-ab123456.js')".to_vec(),
    );
    let wb_missing = run_bin(
        academy_bin(),
        &["--browser-sbom"],
        Some(&build_sbom_payload(&no_wb, &revision, edition)),
        &[],
        None,
    );
    assert!(!wb_missing.status.success());
}

#[cfg(unix)]
#[test]
fn browser_inventory_unix_builds_sbom_strips_maps_and_rejects_lockfile_mismatch() {
    let dir = TempDir::new().expect("temp dir");
    let root = dir.path();
    let revision = "1234".repeat(10);
    let edition = "customer-self-hosted";
    let runtime = "assets/browser-fixture.js";
    let worker = "workbox-ab123456.js";

    for name in ["fixture-ui", "fixture-worker", "fixture-unused"] {
        write_tree_file(
            root,
            &format!("node_modules/{name}/package.json"),
            serde_json::to_string(&json!({ "name": name, "version": "1.0.0", "license": "MIT" }))
                .expect("pkg json")
                .as_bytes(),
        );
        write_tree_file(
            root,
            &format!("node_modules/{name}/LICENSE"),
            format!("Fictional {name} licence\n").as_bytes(),
        );
    }
    let lock = json!({
        "packages": {
            "node_modules/fixture-ui": { "version": "1.0.0", "license": "MIT" },
            "node_modules/fixture-worker": { "version": "1.0.0", "license": "MIT" },
            "node_modules/fixture-unused": { "version": "1.0.0", "license": "MIT" }
        }
    });
    write_tree_file(
        root,
        "package-lock.json",
        serde_json::to_vec(&lock).expect("lock json").as_slice(),
    );
    write_tree_file(root, &format!("dist/{runtime}"), b"fixture browser module");
    write_tree_file(root, "dist/api/openapi.json", b"{}");
    write_tree_file(
        root,
        "dist/brand/space-grotesk-latin-wght-normal.woff2",
        b"fixture font",
    );
    write_tree_file(
        root,
        "dist/brand/space-grotesk-OFL.txt",
        b"fixture font licence",
    );
    write_tree_file(
        root,
        "dist/sw.js",
        b"fixture worker\n//# sourceMappingURL=sw.js.map\n",
    );
    write_tree_file(
        root,
        "dist/sw.js.map",
        br#"{"sources":["/private/temporary/worker-source.js"]}"#,
    );
    write_tree_file(
        root,
        &format!("dist/{worker}"),
        format!("fixture library\n//# sourceMappingURL={worker}.map\n").as_bytes(),
    );
    write_tree_file(
        root,
        &format!("dist/{worker}.map"),
        br#"{"sources":["/private/node_modules/fixture-worker/index.js"]}"#,
    );
    let trace = json!({
        runtime: ["/private/node_modules/fixture-ui/index.js"]
    });
    write_tree_file(
        root,
        "trace.json",
        serde_json::to_vec(&trace).expect("trace json").as_slice(),
    );

    let req = serde_json::to_vec(&json!({
        "dist": root.join("dist"),
        "tracePath": root.join("trace.json"),
        "modules": root.join("node_modules"),
        "packageLock": root.join("package-lock.json"),
        "revision": revision,
        "edition": edition,
    }))
    .expect("inventory request");

    let out = run_bin(
        academy_bin(),
        &["--browser-inventory"],
        Some(&req),
        &[],
        None,
    );
    assert!(
        out.status.success(),
        "expected --browser-inventory success: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let sbom: Value = serde_json::from_slice(&fs::read(root.join("dist").join(SBOM_PATH)).unwrap())
        .expect("valid sbom");
    let names: Vec<&str> = sbom["components"]
        .as_array()
        .expect("components")
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert_eq!(names, vec!["fixture-ui", "fixture-worker", "Space Grotesk"]);

    let notices = fs::read_to_string(root.join("dist").join(NOTICES_PATH)).expect("notices");
    assert!(notices.contains("Fictional fixture-worker licence"));
    assert!(!notices.contains("fixture-unused"));
    assert!(!notices.contains("/private/"));
    assert!(
        !fs::read_to_string(root.join("dist/sw.js"))
            .unwrap()
            .contains("sourceMappingURL")
    );
    assert!(!root.join(format!("dist/{worker}.map")).exists());

    write_tree_file(
        root,
        "dist/sw.js.map",
        br#"{"sources":["/private/temporary/worker-source.js"]}"#,
    );
    write_tree_file(
        root,
        &format!("dist/{worker}.map"),
        br#"{"sources":["/private/node_modules/fixture-worker/index.js"]}"#,
    );
    write_tree_file(
        root,
        "node_modules/fixture-ui/package.json",
        br#"{"name":"fixture-ui","version":"2.0.0","license":"MIT"}"#,
    );
    let mismatch = run_bin(
        academy_bin(),
        &["--browser-inventory"],
        Some(&req),
        &[],
        None,
    );
    assert!(!mismatch.status.success());
    assert!(
        String::from_utf8_lossy(&mismatch.stderr).contains("dependency metadata"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&mismatch.stderr)
    );
}

#[test]
fn academy_client_assets_bind_installation_and_reject_invalid_editions_or_paths() {
    let base = "https://academy.example.invalid/backend";
    for (edition, installation_id) in [
        (
            "customer-self-hosted",
            "4f252e76-30c0-4890-9b44-351c754ca240",
        ),
        ("customer-managed", "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca"),
    ] {
        let doc = synthetic_openapi(base, edition, installation_id, "Fictional Academy");
        let bytes = serde_json::to_vec(&doc).expect("openapi bytes");
        let out = run_bin(
            academy_bin(),
            &["--browser-clients"],
            Some(&bytes),
            &[],
            None,
        );
        assert!(
            out.status.success(),
            "expected --browser-clients success: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let pair: [String; 2] = serde_json::from_slice(&out.stdout).expect("client pair json");
        let [ts_client, py_client] = pair;
        assert!(ts_client.contains(base));
        assert!(ts_client.contains(edition));
        assert!(ts_client.contains(installation_id));
        assert!(ts_client.contains("humanLogin"));
        assert!(ts_client.contains("native_admin_audit_events"));
        assert!(!ts_client.contains("native_claim_job"));
        assert!(py_client.contains(installation_id));
        assert!(py_client.contains("readAcademyInstallationCapabilities"));

        let out2 = run_bin(
            academy_bin(),
            &["--browser-clients"],
            Some(&bytes),
            &[],
            None,
        );
        assert_eq!(out.stdout, out2.stdout);
    }

    let mut internal = synthetic_openapi(
        base,
        "internal",
        "4f252e76-30c0-4890-9b44-351c754ca240",
        "Internal",
    );
    let err_out = run_bin(
        academy_bin(),
        &["--browser-clients"],
        Some(&serde_json::to_vec(&internal).unwrap()),
        &[],
        None,
    );
    assert!(!err_out.status.success());

    internal["x-portal-installation"]["edition"] = json!("customer-self-hosted");
    for bad_param in [
        json!({"name": "id", "in": "path", "required": false, "schema": {"type": "string", "format": "uuid"}}),
        json!({"name": "other", "in": "path", "required": true, "schema": {"type": "string", "format": "uuid"}}),
        json!({"name": "id", "in": "path", "required": true, "schema": {"type": "string"}}),
    ] {
        let mut bad = internal.clone();
        bad["paths"]["/functions/v1/accounts/v1/academy/invitations/{id}/retry"]["post"]["parameters"] =
            json!([bad_param]);
        let res = run_bin(
            academy_bin(),
            &["--browser-clients"],
            Some(&serde_json::to_vec(&bad).unwrap()),
            &[],
            None,
        );
        assert!(!res.status.success());
    }
}
