//! Ported from:
//! - `scripts/runtime-academy-customer-draft.test.mjs`
//! - `scripts/runtime-academy-health.test.mjs`
//! - `scripts/runtime-academy-licence.test.mjs`

use super::helpers::{
    academy_bin, generate_ed25519_keypair, repo_root, run_bin, sign_academy_licence,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signer as _, pkcs8::EncodePublicKey as _};
use serde_json::{Value, json};
use std::fs;

#[test]
fn academy_customer_draft_plans_packages_and_rejects_duplicates() {
    let example_path = repo_root().join("deploy/academy/customer-draft.example.json");
    let mut draft: Value =
        serde_json::from_slice(&fs::read(&example_path).expect("read draft example"))
            .expect("parse draft example");
    let legacy_wire = serde_json::to_string(&draft).unwrap();
    let legacy_out = run_bin(
        academy_bin(),
        &["--registry-plan"],
        Some(
            serde_json::to_vec(&json!({ "action": "draft-plan", "drafts": [legacy_wire] }))
                .unwrap()
                .as_slice(),
        ),
        &[],
        None,
    );
    assert!(legacy_out.status.success());
    let legacy: Value = serde_json::from_slice(&legacy_out.stdout).unwrap();
    assert_eq!(
        legacy["unsigned_licence_selection"]["modules"],
        json!(["lms"])
    );

    draft["licence"]["lms_package"] = json!("standard");
    let std_wire = serde_json::to_string(&draft).unwrap();
    let std_out = run_bin(
        academy_bin(),
        &["--registry-plan"],
        Some(
            serde_json::to_vec(&json!({ "action": "draft-plan", "drafts": [std_wire] }))
                .unwrap()
                .as_slice(),
        ),
        &[],
        None,
    );
    assert!(std_out.status.success());
    let standard: Value = serde_json::from_slice(&std_out.stdout).unwrap();
    assert_eq!(
        standard["unsigned_licence_selection"]["modules"],
        json!(["lms-standard"])
    );
    assert_ne!(standard["approval_sha256"], legacy["approval_sha256"]);

    // Verify duplicate host/directory or duplicate domain fails closed.
    let dup_out = run_bin(
        academy_bin(),
        &["--registry-plan"],
        Some(
            serde_json::to_vec(&json!({
                "action": "verify-drafts",
                "drafts": [
                    {
                        "wire": legacy_wire,
                        "installation_id": legacy["runtime"]["installation_id"],
                        "approval_sha256": legacy["approval_sha256"],
                    },
                    {
                        "wire": std_wire,
                        "installation_id": standard["runtime"]["installation_id"],
                        "approval_sha256": standard["approval_sha256"],
                    }
                ]
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(!dup_out.status.success());

    // Invalid external origin or reserved root is rejected cleanly.
    let mut bad = draft;
    bad["target"]["portal_origin"] = json!("http://example.invalid");
    let bad_out = run_bin(
        academy_bin(),
        &["--registry-plan"],
        Some(
            serde_json::to_vec(&json!({
                "action": "draft-plan",
                "drafts": [serde_json::to_string(&bad).unwrap()]
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(bad_out.status.success());
    let bad_val: Value = serde_json::from_slice(&bad_out.stdout).unwrap();
    assert_eq!(bad_val["error"], "invalid_target");
}

#[test]
fn academy_licence_validates_bindings_expiry_grace_and_rejects_deployed_fixtures() {
    let (_, _, _, pub_pem) = generate_ed25519_keypair();
    let (signing, _, _, good_pub_pem) = generate_ed25519_keypair();
    let expected = json!({
        "installation_id": "9b225490-5319-4b8c-b551-e5ce93a2fafe",
        "edition": "customer-self-hosted",
        "release_commit": "ab".repeat(20),
    });
    let terms = json!({
        "installation_id": expected["installation_id"],
        "edition": expected["edition"],
        "release_commit": expected["release_commit"],
        "issued_at": "2026-11-21T00:00:00.000Z",
        "starts_at": "2026-11-22T00:00:00.000Z",
        "expires_at": "2026-12-22T00:00:00.000Z",
        "grace_until": "2026-12-29T00:00:00.000Z",
        "modules": ["lms"],
        "limits": {
            "seat_count": 30,
            "storage_bytes": 300_000_000,
            "api_requests_per_minute": 60
        }
    });

    let terms_check = run_bin(
        academy_bin(),
        &["--validate-terms"],
        Some(serde_json::to_vec(&terms).unwrap().as_slice()),
        &[],
        None,
    );
    assert!(terms_check.status.success());

    let mut bad_grace = terms.clone();
    bad_grace["grace_until"] = json!("2027-02-01T00:00:00.000Z");
    assert!(
        !run_bin(
            academy_bin(),
            &["--validate-terms"],
            Some(serde_json::to_vec(&bad_grace).unwrap().as_slice()),
            &[],
            None,
        )
        .status
        .success()
    );

    let envelope = sign_academy_licence(&terms, &signing);
    let starts_ms: i64 = 1_795_305_600_000;
    let expires_ms: i64 = 1_797_897_600_000;
    let grace_ms: i64 = 1_798_502_400_000;

    for (now_ms, expected_state) in [
        (starts_ms - 1, "not-yet-valid"),
        (starts_ms, "active"),
        (expires_ms, "grace"),
        (grace_ms, "expired"),
    ] {
        let req = serde_json::to_vec(&json!({
            "installation_id": expected["installation_id"],
            "edition": expected["edition"],
            "release_commit": expected["release_commit"],
            "envelope": envelope,
            "previous_envelope": null,
            "observed_ms": now_ms,
        }))
        .unwrap();
        let out = run_bin(
            academy_bin(),
            &["--verify-licence"],
            Some(&req),
            &[("PORTAL_ACADEMY_VERIFY_KEY", &good_pub_pem)],
            None,
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let verified: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(verified["state"], expected_state);
    }

    // Wrong public key or mismatched target is rejected.
    let bad_key = serde_json::to_vec(&json!({
        "installation_id": expected["installation_id"],
        "edition": expected["edition"],
        "release_commit": expected["release_commit"],
        "envelope": envelope,
        "previous_envelope": null,
        "observed_ms": starts_ms,
    }))
    .unwrap();
    assert!(
        !run_bin(
            academy_bin(),
            &["--verify-licence"],
            Some(&bad_key),
            &[("PORTAL_ACADEMY_VERIFY_KEY", &pub_pem)],
            None
        )
        .status
        .success()
    );

    let bad_target = serde_json::to_vec(&json!({
        "installation_id": expected["installation_id"],
        "edition": "customer-managed",
        "release_commit": expected["release_commit"],
        "envelope": envelope,
        "previous_envelope": null,
        "observed_ms": starts_ms,
    }))
    .unwrap();
    assert!(
        !run_bin(
            academy_bin(),
            &["--verify-licence"],
            Some(&bad_target),
            &[("PORTAL_ACADEMY_VERIFY_KEY", &good_pub_pem)],
            None
        )
        .status
        .success()
    );

    // Deployed operator refuses fixture-only inventory flags.
    for flag in ["--inventory-plan", "--read-inventory"] {
        let res = run_bin(academy_bin(), &[flag], Some(b"{}"), &[], None);
        assert!(!res.status.success());
        assert!(res.stdout.is_empty());
    }
}

#[test]
fn academy_health_evaluates_topology_quotas_namespace_and_backup_states() {
    let expected = json!({
        "installation_id": "9b225490-5319-4b8c-b551-e5ce93a2fafe",
        "edition": "customer-self-hosted",
        "release_commit": "7".repeat(40),
    });
    let (signing, verifying, _, _) = generate_ed25519_keypair();
    let project = "academy-9b22549053194b8cb551e5ce93a2fafe";
    let network = "academy_backend_9b22549053194b8cb551e5ce93a2fafe";
    let mut profile = expected.clone();
    let now_secs = jiff::Timestamp::now().as_second();
    profile["observed_at"] = json!(now_secs);
    profile["licence_sha256"] = json!("b".repeat(64));
    profile["owners"] = json!({
        "schemaVersion": 5,
        "deliveryOwner": "native-delivery-v1",
        "functionOwner": "native-functions-v1",
        "relayOwner": "native-relay-v1",
        "composeOwner": "native-compose-v1"
    });
    profile["profile"] = json!({
        "nativeFunctionsRecorded": true,
        "nativeRelayRecorded": true,
        "nativeComposeRecorded": true,
        "inventory": { "edgeInputs": 0, "legacyDeliveryWorkers": 0, "pythonRelay": false }
    });
    profile["probes"] = json!({ "rust_api": "healthy", "file_validation": "format-only" });

    let prep = run_bin(
        academy_bin(),
        &["--registry-plan"],
        Some(
            serde_json::to_vec(&json!({
                "action": "runtime-profile-target",
                "profile": profile
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(prep.status.success());
    let wire = serde_json::from_slice::<Value>(&prep.stdout).unwrap()["wire"]
        .as_str()
        .unwrap()
        .to_owned();
    let pub_b64 = URL_SAFE_NO_PAD.encode(verifying.to_public_key_der().unwrap().as_bytes());
    let sig = URL_SAFE_NO_PAD.encode(
        signing
            .sign(format!("Luminovia Academy Native Runtime v1\n{wire}").as_bytes())
            .to_bytes(),
    );

    let healthy_input = json!({
        "expected": expected,
        "licence_digest": "b".repeat(64),
        "staged_digest": "b".repeat(64),
        "native_profile": {
            "public_key": pub_b64,
            "envelope": { "signature": sig, "wire": wire }
        },
        "expectIngress": true,
        "context": { "project": project },
        "records": [],
        "topology": "recognised",
        "licence_status": "active",
        "limits": { "seat_count": 9, "storage_bytes": 100_000, "api_requests_per_minute": 80 },
        "current": {
            "installation_id": expected["installation_id"],
            "edition": expected["edition"],
            "release_commit": expected["release_commit"],
            "licence_status": "active",
            "course_access_status": "active",
            "migration_ledger": {
                "count": 784,
                "last_version": "20261213161000",
                "sha256": "c".repeat(64)
            },
            "quota_usage": { "occupied_seats": 4, "used_storage_bytes": 27182 },
            "native_inventory": {
                "ledger": "verified",
                "seats": "available",
                "storage": "available"
            }
        },
        "backup": { "state": "fresh", "age_minutes": 60, "digest_verified": true },
        "services": {
            "db": "healthy",
            "auth": "healthy",
            "rest": "healthy",
            "realtime": "healthy",
            "storage": "healthy",
            "api-gw": "healthy",
            "mail-relay": "healthy",
            "api-ingress": "running",
            "web": "running"
        }
    });

    let healthy_out = run_bin(
        academy_bin(),
        &["--health-report"],
        Some(serde_json::to_vec(&healthy_input).unwrap().as_slice()),
        &[],
        None,
    );
    assert!(
        healthy_out.status.success(),
        "{}",
        String::from_utf8_lossy(&healthy_out.stderr)
    );
    let report: Value = serde_json::from_slice(&healthy_out.stdout).unwrap();
    assert_eq!(report["status"], "healthy");
    assert_eq!(report["staged_licence"], "matched");
    assert_eq!(report["quotas"]["seats"]["state"], "available");

    // Staged digest mismatch and quota overflow degrade health.
    let mut degraded = healthy_input.clone();
    degraded.as_object_mut().unwrap().remove("native_profile");
    degraded["services"]["functions"] = json!("healthy");
    degraded["staged_digest"] = json!("9".repeat(64));
    degraded["current"]["quota_usage"] =
        json!({ "occupied_seats": 9, "used_storage_bytes": 100_001 });
    degraded["current"]["native_inventory"] = json!({
        "ledger": "verified",
        "seats": "at_capacity",
        "storage": "over_capacity"
    });
    let degraded_out = run_bin(
        academy_bin(),
        &["--health-report"],
        Some(serde_json::to_vec(&degraded).unwrap().as_slice()),
        &[],
        None,
    );
    assert!(degraded_out.status.success());
    let deg_report: Value = serde_json::from_slice(&degraded_out.stdout).unwrap();
    assert_eq!(deg_report["status"], "degraded");
    assert_eq!(deg_report["staged_licence"], "target_mismatch");
    assert_eq!(deg_report["quotas"]["seats"]["state"], "at_capacity");
    assert_eq!(deg_report["quotas"]["storage"]["state"], "over_capacity");

    // Topology validates mail-relay container namespace sharing and rejects foreign networks.
    let auth_id = "0".repeat(64);
    let topo_network = format!("{project}-backend");
    let image = format!("fixture@sha256:{}", "a".repeat(64));
    let mut topo_req = json!({
        "expected": expected,
        "licence_digest": healthy_input["licence_digest"],
        "expectIngress": false,
        "context": {
            "project": project,
            "network": network,
            "data": "/opt/academy/data",
            "browser": "/opt/academy/browser",
            "boundMounts": {
                "db": ["/var/lib/postgresql/data", "/opt/academy/data/postgres", true],
                "storage": ["/var/lib/storage", "/opt/academy/data/storage", true]
            }
        },
        "native_profile": healthy_input["native_profile"],
        "records": [
            { "service": "db", "project": project, "id": "1".repeat(64), "image": image, "status": "running", "health": "healthy",
              "networks": { &topo_network: {} }, "ports": {},
              "mounts": [{ "Type": "bind", "Destination": "/var/lib/postgresql/data", "Source": "/opt/academy/data/postgres", "RW": true }] },
            { "service": "auth", "project": project, "id": auth_id, "image": image, "status": "running", "health": "healthy",
              "networks": { &topo_network: {} }, "ports": {}, "mounts": [] },
            { "service": "rest", "project": project, "id": "2".repeat(64), "image": image, "status": "running", "health": "healthy",
              "networks": { &topo_network: {} }, "ports": {}, "mounts": [] },
            { "service": "realtime", "project": project, "id": "3".repeat(64), "image": image, "status": "running", "health": "healthy",
              "networks": { &topo_network: {} }, "ports": {}, "mounts": [] },
            { "service": "storage", "project": project, "id": "4".repeat(64), "image": image, "status": "running", "health": "healthy",
              "networks": { &topo_network: {} }, "ports": {},
              "mounts": [{ "Type": "bind", "Destination": "/var/lib/storage", "Source": "/opt/academy/data/storage", "RW": true }] },
            { "service": "api-gw", "project": project, "id": "5".repeat(64), "image": image, "status": "running", "health": "healthy",
              "networks": { &topo_network: {} }, "ports": {}, "mounts": [] },
            { "service": "mail-relay", "project": project, "id": "6".repeat(64), "image": image, "status": "running", "health": "healthy",
              "networkMode": format!("container:{auth_id}"), "networks": {}, "ports": {}, "mounts": [] }
        ]
    });
    let topo_ok = run_bin(
        academy_bin(),
        &["--health-topology"],
        Some(serde_json::to_vec(&topo_req).unwrap().as_slice()),
        &[],
        None,
    );
    assert!(topo_ok.status.success());
    let topo_val: Value = serde_json::from_slice(&topo_ok.stdout).unwrap();
    assert_eq!(topo_val["services"]["mail-relay"], "healthy");

    topo_req["records"][6]["networkMode"] = json!(format!("container:{}", "f".repeat(64)));
    let topo_bad = run_bin(
        academy_bin(),
        &["--health-topology"],
        Some(serde_json::to_vec(&topo_req).unwrap().as_slice()),
        &[],
        None,
    );
    assert!(topo_bad.status.success());
    let topo_bad_val: Value = serde_json::from_slice(&topo_bad.stdout).unwrap();
    assert_eq!(topo_bad_val["services"]["mail-relay"], "ownership_mismatch");
}
