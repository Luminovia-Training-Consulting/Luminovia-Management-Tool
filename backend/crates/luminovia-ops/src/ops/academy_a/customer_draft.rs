//! Offline customer Academy draft, licence, and handover registry CLI.
//!
//! Ported from `scripts/academy-customer-draft.mjs`,
//! `scripts/academy-customer-licensing.mjs`, and
//! `scripts/academy-customer-fulfilment.mjs`.

use super::AcademyError;
use super::common::{decide_registry, write_private_file_atomic};
use super::crypto_tools::{
    ed25519_signing_key_from_pem, sign_academy_licence, sign_academy_runtime_handoff,
    verify_licence_offline,
};
use super::customer_fulfilment::{
    LicenceReview, fulfilment_action, fulfilment_status, handoff_filename, licence_filename,
    review_licence,
};
use super::draft_registry::{
    handoff_target, history_input, load_plan, public_review, read_private_json,
    read_private_outside_checkout, read_registry, require_registry_root, selected,
    with_registry_lock, write_registry,
};
use super::draft_schema::{
    DraftReceipt, LicenceReceipt, parse_fulfilment_request, parse_licence_request,
};
use ed25519_dalek::pkcs8::EncodePublicKey;
use jiff::Timestamp;
use luminovia_domain::hex::sha256_hex;
use serde_json::{Value, json};
use std::path::Path;
use std::process::ExitCode;

fn execute_command(args: &[String]) -> Result<Value, AcademyError> {
    let usage = || {
        AcademyError::new(
            "academy_customer_draft_usage",
            "Usage: luminovia-ops --academy-customer-draft COMMAND PRIVATE_REGISTRY INPUT [OPTIONS]. Commands: preview, approve, preview-licence, issue-licence, licence-history, export-licence, export-runtime-handoff, fulfilment-status, preview-fulfilment, confirm-fulfilment. See deploy/academy/README.md for private handover commands.",
        )
    };
    if args.len() < 3 || args.iter().any(String::is_empty) {
        return Err(usage());
    }
    let command = args[0].as_str();
    let root = Path::new(&args[1]);
    let rest = &args[2..];
    let ok_len = match command {
        "preview" | "preview-licence" | "licence-history" | "export-licence" => rest.len() == 1,
        "approve" | "export-runtime-handoff" => rest.len() == 2,
        "issue-licence" => matches!(rest.len(), 3 | 4),
        "fulfilment-status" | "preview-fulfilment" => rest.len() == 3,
        "confirm-fulfilment" => rest.len() == 4,
        _ => false,
    };
    if !ok_len {
        return Err(usage());
    }

    match command {
        "preview" => {
            let plan = load_plan(root, &rest[0])?;
            let (_, existing) = read_registry(root, Some(&plan))?;
            Ok(public_review(
                &plan,
                if existing.is_some() {
                    "approved-draft"
                } else {
                    "preview"
                },
            ))
        }
        "approve" => {
            let plan = load_plan(root, &rest[0])?;
            if rest[1] != format!("APPROVE {}", plan.approval_sha256) {
                return Err(AcademyError::new(
                    "academy_approval_mismatch",
                    "Approval does not match this draft. Preview it again.",
                ));
            }
            with_registry_lock(root, || {
                let (mut registry, existing) = read_registry(root, Some(&plan))?;
                if let Some(rec) = existing {
                    return Ok(json!({
                        "status": rec.status,
                        "installation_id": rec.installation_id,
                        "created": false,
                    }));
                }
                let receipt = DraftReceipt {
                    version: 1,
                    status: "approved-draft".to_owned(),
                    installation_id: plan.runtime["installation_id"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    approval_sha256: plan.approval_sha256.clone(),
                    approved_at: Timestamp::now().to_string(),
                    draft: plan.draft.clone(),
                };
                registry.drafts.push(receipt.clone());
                write_registry(root, &registry)?;
                Ok(json!({
                    "status": receipt.status,
                    "installation_id": receipt.installation_id,
                    "created": true,
                }))
            })
        }
        "preview-licence" => {
            require_registry_root(root)?;
            let req = parse_licence_request(&read_private_json(Path::new(&rest[0]), 16 * 1024)?)?;
            let (registry, _) = read_registry(root, None)?;
            Ok(review_licence(&registry, &req)?.summary)
        }
        "issue-licence" => {
            require_registry_root(root)?;
            let req = parse_licence_request(&read_private_json(Path::new(&rest[0]), 16 * 1024)?)?;
            let approval = &rest[1];
            let key_path = Path::new(&rest[2]);
            let existing_path = rest.get(3).map(Path::new);
            if existing_path.is_some() != req.existing_licence_sha256.is_some() {
                return Err(AcademyError::new(
                    "academy_licence_adoption",
                    "Supply an existing signed licence only when registering it.",
                ));
            }
            with_registry_lock(root, || {
                let (mut registry, _) = read_registry(root, None)?;
                let LicenceReview {
                    terms,
                    tier,
                    approval_sha256,
                    existing,
                    previous,
                    previous_terms,
                    summary,
                } = review_licence(&registry, &req)?;
                if approval != &format!("ISSUE {approval_sha256}") {
                    return Err(AcademyError::new(
                        "academy_approval_mismatch",
                        "Approval does not match this licence request. Preview it again.",
                    ));
                }
                let signing_key = ed25519_signing_key_from_pem(&read_private_outside_checkout(
                    key_path,
                    16 * 1024,
                )?)?;
                let pub_pem = signing_key
                    .verifying_key()
                    .to_public_key_pem(Default::default())
                    .map_err(|e| AcademyError::new("academy_licence_key", e.to_string()))?;
                if let (Some(prev), Some(prev_terms)) = (previous, previous_terms.as_ref()) {
                    let verified = verify_licence_offline(
                        &prev.envelope,
                        pub_pem.as_bytes(),
                        prev_terms["installation_id"].as_str().unwrap_or(""),
                        prev_terms["edition"].as_str().unwrap_or(""),
                        prev_terms["release_commit"].as_str().unwrap_or(""),
                        None,
                    )?;
                    if &verified["terms"] != prev_terms {
                        return Err(AcademyError::new(
                            "academy_previous_licence_mismatch",
                            "The preceding signed licence differs from its recorded terms.",
                        ));
                    }
                }
                let terms_wire = serde_json::to_string(&terms)
                    .map_err(|e| AcademyError::new("academy_licence_terms", e.to_string()))?;
                let envelope = if let Some(ep) = existing_path {
                    String::from_utf8(read_private_outside_checkout(ep, 17 * 1024)?)
                        .map_err(|_| AcademyError::new("academy_utf8", "Invalid UTF-8 envelope"))?
                        .trim()
                        .to_owned()
                } else {
                    sign_academy_licence(&terms_wire, &signing_key)?
                };
                let licence_sha256 = sha256_hex(envelope.as_bytes());
                if existing_path.is_some() {
                    let verified = verify_licence_offline(
                        &envelope,
                        pub_pem.as_bytes(),
                        terms["installation_id"].as_str().unwrap_or(""),
                        terms["edition"].as_str().unwrap_or(""),
                        terms["release_commit"].as_str().unwrap_or(""),
                        None,
                    )?;
                    if Some(licence_sha256.as_str()) != req.existing_licence_sha256.as_deref()
                        || verified["terms"] != terms
                    {
                        return Err(AcademyError::new(
                            "academy_existing_licence_mismatch",
                            "The existing licence differs from the reviewed terms.",
                        ));
                    }
                }
                if let Some(ex) = existing {
                    if ex.licence_sha256 != licence_sha256 {
                        return Err(AcademyError::new(
                            "academy_issuer_mismatch",
                            "Use the original trusted issuer for this already recorded licence.",
                        ));
                    }
                    let mut out = summary;
                    out["created"] = json!(false);
                    return Ok(out);
                }
                let recorded_at = Timestamp::now().to_string();
                let inst_id = terms["installation_id"].as_str().unwrap_or("").to_owned();
                let receipt = LicenceReceipt {
                    request: req,
                    installation_id: inst_id,
                    tier,
                    approval_sha256,
                    recorded_at: recorded_at.clone(),
                    licence_sha256: licence_sha256.clone(),
                    envelope,
                };
                registry.licences.get_or_insert_with(Vec::new).push(receipt);
                write_registry(root, &registry)?;
                let mut out = summary;
                out["recorded_at"] = json!(recorded_at);
                out["licence_sha256"] = json!(licence_sha256);
                out["created"] = json!(true);
                Ok(out)
            })
        }
        "licence-history" => {
            require_registry_root(root)?;
            let (registry, _) = read_registry(root, None)?;
            let mut input = history_input(&registry);
            input["draft_id"] = json!(rest[0]);
            let history = decide_registry("licence-history", input, None)?;
            if history.is_null() {
                return Err(AcademyError::new(
                    "academy_draft_not_found",
                    "The approved academy draft could not be found.",
                ));
            }
            Ok(history)
        }
        "export-licence" => {
            require_registry_root(root)?;
            with_registry_lock(root, || {
                let (registry, _) = read_registry(root, None)?;
                let mut input = history_input(&registry);
                input["action_id"] = json!(rest[0]);
                let res = decide_registry("licence-export", input, None)?;
                let rows = registry.licences.as_deref().unwrap_or(&[]);
                let receipt = selected(rows, &res["index"])?.ok_or_else(|| {
                    AcademyError::new(
                        "academy_licence_not_found",
                        "The approved licence action could not be found.",
                    )
                })?;
                let filename = licence_filename(&receipt.request.action_id);
                let output = root.join(&filename);
                let bytes = format!("{}\n", receipt.envelope).into_bytes();
                match write_private_file_atomic(root, &output, &bytes, false) {
                    Ok(()) => {}
                    Err(e) if e.code == "EEXIST" => {
                        if read_private_outside_checkout(&output, 17 * 1024)? != bytes {
                            return Err(AcademyError::new(
                                "academy_export_occupied",
                                "An unrelated file already occupies the licence output path.",
                            ));
                        }
                    }
                    Err(e) => return Err(e),
                }
                Ok(json!({
                    "filename": filename,
                    "licence_sha256": receipt.licence_sha256,
                }))
            })
        }
        "export-runtime-handoff" => {
            require_registry_root(root)?;
            with_registry_lock(root, || {
                let (registry, _) = read_registry(root, None)?;
                let receipt = registry
                    .drafts
                    .iter()
                    .find(|r| r.draft.request_id == rest[0])
                    .ok_or_else(|| {
                        AcademyError::new(
                            "academy_draft_not_found",
                            "The approved customer draft could not be found.",
                        )
                    })?;
                let key = ed25519_signing_key_from_pem(&read_private_outside_checkout(
                    Path::new(&rest[1]),
                    16 * 1024,
                )?)?;
                let handoff = sign_academy_runtime_handoff(&handoff_target(receipt), &key)?;
                let filename = handoff_filename(&receipt.installation_id);
                let output = root.join(&filename);
                match write_private_file_atomic(root, &output, handoff.as_bytes(), false) {
                    Ok(()) => {}
                    Err(e) if e.code == "EEXIST" => {
                        if read_private_outside_checkout(&output, 16 * 1024)? != handoff.as_bytes()
                        {
                            return Err(AcademyError::new(
                                "academy_export_occupied",
                                "An unrelated file already occupies the runtime handoff path.",
                            ));
                        }
                    }
                    Err(e) => return Err(e),
                }
                Ok(json!({
                    "filename": filename,
                    "installation_id": receipt.installation_id,
                }))
            })
        }
        "fulfilment-status" => {
            fulfilment_status(root, &rest[0], Path::new(&rest[1]), Path::new(&rest[2]))
        }
        "preview-fulfilment" | "confirm-fulfilment" => {
            require_registry_root(root)?;
            let request =
                parse_fulfilment_request(&read_private_json(Path::new(&rest[0]), 16 * 1024)?)?;
            fulfilment_action(
                root,
                &request,
                Path::new(&rest[1]),
                Path::new(&rest[2]),
                rest.get(3).map(String::as_str),
            )
        }
        _ => Err(usage()),
    }
}

/// CLI entrypoint for `--academy-customer-draft`.
pub async fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-customer-draft COMMAND PRIVATE_REGISTRY INPUT [OPTIONS]\nCommands: preview, approve, preview-licence, issue-licence, licence-history, export-licence, export-runtime-handoff, fulfilment-status, preview-fulfilment, confirm-fulfilment"
        );
        return ExitCode::SUCCESS;
    }
    let owned = args.to_vec();
    let res = tokio::task::spawn_blocking(move || execute_command(&owned)).await;
    match res {
        Ok(Ok(val)) => {
            if let Ok(pretty) = serde_json::to_string_pretty(&val) {
                println!("{pretty}");
            }
            ExitCode::SUCCESS
        }
        Ok(Err(e)) => {
            eprintln!("{e}");
            ExitCode::from(e.exit_code)
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::academy_a::draft_parse::parse_draft;

    #[test]
    fn parses_example_draft_and_rejects_reserved_domains_or_paths() {
        let example: Value = serde_json::from_str(include_str!(
            "../../../../../../deploy/academy/customer-draft.example.json"
        ))
        .unwrap();
        let parsed = parse_draft(&example).unwrap();
        assert_eq!(parsed.target.edition, "customer-self-hosted");

        let mut customer_invalid = example.clone();
        customer_invalid["purpose"] = json!("customer");
        assert!(parse_draft(&customer_invalid).is_err());

        let mut bad_path = example.clone();
        bad_path["target"]["runtime_directory"] = json!("/opt/luminovia-portal/sub");
        assert!(parse_draft(&bad_path).is_err());

        let mut vendor = example;
        vendor["target"]["portal_origin"] = json!("https://training.luminovia.org");
        assert!(parse_draft(&vendor).is_err());
    }

    #[test]
    fn validates_licence_and_fulfilment_request_shapes() {
        let id1 = "815bbe46-c413-4aec-aa72-39cfb43155ff";
        let id2 = "8d23d1c1-4ba2-4fd7-aeb6-c43d7df21a79";
        let req = json!({
            "version": 2,
            "action_id": id2,
            "draft_request_id": id1,
            "action": "initial-licensed",
            "preceding_licence_sha256": null,
            "agreement_reference": "AGREEMENT-01",
            "release_commit": "ab".repeat(20),
            "limits": {
                "seat_count": 10,
                "storage_bytes": 1024,
                "api_requests_per_minute": 60,
            },
            "issued_at": "2026-11-20T00:00:00.000Z",
            "starts_at": "2026-11-21T00:00:00.000Z",
            "expires_at": "2027-11-21T00:00:00.000Z",
            "grace_until": "2027-11-28T00:00:00.000Z",
            "lms_package": "standard",
        });
        assert!(parse_licence_request(&req).is_ok());

        let mut trial = req.clone();
        trial["action"] = json!("initial-trial");
        assert!(parse_licence_request(&trial).is_err());

        let mut v1_pkg = req;
        v1_pkg["version"] = json!(1);
        assert!(parse_licence_request(&v1_pkg).is_err());

        let f = json!({
            "version": 1,
            "draft_request_id": id1,
            "licence_action_id": id2,
            "agreement_reference": "AGREEMENT-01",
            "handover_reference": "HANDOVER-01",
        });
        assert!(parse_fulfilment_request(&f).is_ok());
    }
}
