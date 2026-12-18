//! Port of `scripts/runtime-academy-licence.test.mjs`.

use super::helpers::{build_rust_bin, run_bin};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};

#[test]
fn academy_licence_operator_binary_and_fixture_boundary() {
    let academy_bin = build_rust_bin("--bin", "luminovia-academy");
    let fixture_bin = build_rust_bin("--example", "academy_inventory_fixture");
    let release = "ab".repeat(20);
    let (terms, keypair, envelope, now) =
        crate::qa::academy::synthetic_academy_fixture("customer-self-hosted", &release).unwrap();
    let pub_pem = keypair.public_key_pem().unwrap();

    let (st, out, _) = run_bin(
        &academy_bin,
        &["--validate-terms"],
        &serde_json::to_vec(&terms).unwrap(),
        &[],
    );
    assert_eq!(st, 0);
    let win: Value = serde_json::from_str(&out).unwrap();
    assert!(win["starts"].as_i64().is_some());

    let mut bad_mod = serde_json::to_value(&terms).unwrap();
    bad_mod["modules"] = json!(["lms", "finance"]);
    assert_ne!(
        run_bin(
            &academy_bin,
            &["--validate-terms"],
            &serde_json::to_vec(&bad_mod).unwrap(),
            &[]
        )
        .0,
        0
    );

    let mut bad_grace = terms.clone();
    bad_grace.grace_until = "2027-02-01T00:00:00.000Z".to_owned();
    assert_ne!(
        run_bin(
            &academy_bin,
            &["--validate-terms"],
            &serde_json::to_vec(&bad_grace).unwrap(),
            &[]
        )
        .0,
        0
    );

    let verify_req =
        |env_str: &str, exp: &crate::qa::academy::AcademyTerms, at_ms: i64, pk: &str| {
            let payload = json!({
                "installation_id": exp.installation_id,
                "edition": exp.edition,
                "release_commit": exp.release_commit,
                "envelope": env_str,
                "observed_ms": at_ms,
            });
            run_bin(
                &academy_bin,
                &["--verify-licence"],
                &serde_json::to_vec(&payload).unwrap(),
                &[("PORTAL_ACADEMY_VERIFY_KEY", pk)],
            )
        };
    let (st, out, _) = verify_req(&envelope, &terms, now, &pub_pem);
    assert_eq!(st, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap()["state"],
        "active"
    );

    for mut wrong in [terms.clone(), terms.clone(), terms.clone()] {
        wrong.installation_id = crate::qa::util::random_uuid();
        assert_ne!(verify_req(&envelope, &wrong, now, &pub_pem).0, 0);
    }
    let mut wrong_ed = terms.clone();
    wrong_ed.edition = "customer-managed".to_owned();
    assert_ne!(verify_req(&envelope, &wrong_ed, now, &pub_pem).0, 0);
    let mut wrong_rel = terms.clone();
    wrong_rel.release_commit = "12".repeat(20);
    assert_ne!(verify_req(&envelope, &wrong_rel, now, &pub_pem).0, 0);

    let (_, sig_part) = envelope.split_once('.').unwrap();
    let mut tampered = terms.clone();
    tampered.limits.seat_count = 3000;
    let tampered_env = format!(
        "{}.{sig_part}",
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&tampered).unwrap())
    );
    assert_ne!(verify_req(&tampered_env, &terms, now, &pub_pem).0, 0);
    let untrusted = crate::qa::academy::AcademyKeyPair::generate().unwrap();
    assert_ne!(
        verify_req(&envelope, &terms, now, &untrusted.public_key_pem().unwrap()).0,
        0
    );

    let plan_input = serde_json::to_vec(&json!({
        "terms": terms,
        "exact": true,
        "operational": false,
    }))
    .unwrap();
    let (st_fix, out_fix, err_fix) = run_bin(&fixture_bin, &["--inventory-plan"], &plan_input, &[]);
    assert_eq!(st_fix, 0, "fixture failed: {err_fix}");
    assert!(
        !serde_json::from_str::<Value>(&out_fix).unwrap()["sql"]
            .as_str()
            .unwrap_or("")
            .is_empty()
    );

    let (st_dep, out_dep, _) = run_bin(&academy_bin, &["--inventory-plan"], &plan_input, &[]);
    assert_eq!(st_dep, 1);
    assert_eq!(out_dep, "");

    let snapshot = [
        json!({
            "installation_id": terms.installation_id,
            "edition": terms.edition,
            "release_commit": terms.release_commit,
            "operational": false,
        })
        .to_string(),
        json!({
            "installation_id": terms.installation_id,
            "edition": terms.edition,
            "release_commit": terms.release_commit,
            "issued_at": terms.issued_at,
            "starts_at": terms.starts_at,
            "expires_at": terms.expires_at,
            "grace_until": terms.grace_until,
            "modules": terms.modules,
            "limits": terms.limits,
            "licence_starts_at": terms.starts_at,
            "licence_expires_at": terms.expires_at,
            "licence_grace_until": terms.grace_until,
            "access_release": terms.release_commit,
            "database_time": terms.starts_at,
        })
        .to_string(),
        "absent".to_owned(),
        "inventory-end".to_owned(),
    ]
    .join("\n");
    let (st_read, out_read, err_read) = run_bin(
        &fixture_bin,
        &["--read-inventory"],
        snapshot.as_bytes(),
        &[],
    );
    assert_eq!(st_read, 0, "read-inventory failed: {err_read}");
    assert_eq!(
        serde_json::from_str::<Value>(&out_read).unwrap()["licence_status"],
        "active"
    );

    let (st_dep2, out_dep2, _) = run_bin(
        &academy_bin,
        &["--read-inventory"],
        snapshot.as_bytes(),
        &[],
    );
    assert_eq!(st_dep2, 1);
    assert_eq!(out_dep2, "");
}
