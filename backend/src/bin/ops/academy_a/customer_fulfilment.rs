//! Academy customer licensing review and handover fulfilment verification.

use super::AcademyError;
use super::common::{decide_registry, read_handoff_bounded};
use super::crypto_tools::ed25519_verifying_key;
use super::draft_registry::{
    handoff_target, history_input, project_draft, project_licence, read_plan,
    read_private_outside_checkout, read_registry, require_registry_root, selected,
    with_registry_lock, write_registry,
};
use super::draft_schema::{
    DraftReceipt, DraftRegistry, FulfilmentReceipt, FulfilmentRequest, LicenceReceipt,
    LicenceRequest,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::Timestamp;
use serde_json::{Value, json};
use std::path::Path;

pub fn licence_filename(action_id: &str) -> String {
    format!("licence-{action_id}.signed")
}

pub fn handoff_filename(installation_id: &str) -> String {
    format!("runtime-handoff-{installation_id}.signed")
}

/// A reviewed licence request with the registry rows it supersedes or reuses.
pub struct LicenceReview<'a> {
    pub terms: Value,
    pub tier: String,
    pub approval_sha256: String,
    pub existing: Option<&'a LicenceReceipt>,
    pub previous: Option<&'a LicenceReceipt>,
    pub previous_terms: Option<Value>,
    pub summary: Value,
}

pub fn review_licence<'a>(
    registry: &'a DraftRegistry,
    request: &LicenceRequest,
) -> Result<LicenceReview<'a>, AcademyError> {
    let mut input = history_input(registry);
    input["wire"] = Value::String(serde_json::to_string(request).unwrap_or_default());
    let res = decide_registry("licence-review", input, None)?;
    if res.get("missing_draft").and_then(Value::as_bool) == Some(true) {
        return Err(AcademyError::new(
            "academy_missing_draft",
            "This licence request needs an approved academy draft.",
        ));
    }
    if res.get("conflict").and_then(Value::as_bool) == Some(true) {
        return Err(AcademyError::new(
            "academy_licence_conflict",
            "This licence action already has different approved terms.",
        ));
    }
    if res.get("conflict").and_then(Value::as_bool) != Some(false) {
        return Err(AcademyError::new(
            "academy_registry_conflict",
            "Invalid Academy registry conflict decision.",
        ));
    }
    let rows = registry.licences.as_deref().unwrap_or(&[]);
    let existing = selected(rows, &res["existing_index"])?;
    let previous = selected(rows, &res["previous_index"])?;
    let (terms, tier, approval_sha256) = read_plan(&res["plan"])?;
    let previous_terms = if previous.is_some() {
        Some(read_plan(&res["previous_plan"])?.0)
    } else {
        None
    };
    let summary = res["summary"].clone();
    if summary.get("action_id").and_then(Value::as_str) != Some(request.action_id.as_str())
        || summary.get("draft_request_id").and_then(Value::as_str)
            != Some(request.draft_request_id.as_str())
        || summary.get("approval").and_then(Value::as_str)
            != Some(format!("ISSUE {approval_sha256}").as_str())
        || existing.is_some_and(|e| e.request.action_id != request.action_id)
        || previous.is_some_and(|p| {
            Some(p.licence_sha256.as_str()) != request.preceding_licence_sha256.as_deref()
        })
    {
        return Err(AcademyError::new(
            "academy_licence_summary",
            "Invalid Academy licence summary.",
        ));
    }
    Ok(LicenceReview {
        terms,
        tier,
        approval_sha256,
        existing,
        previous,
        previous_terms,
        summary,
    })
}

fn read_optional_export(root: &Path, filename: &str) -> Result<Option<Vec<u8>>, AcademyError> {
    match read_private_outside_checkout(&root.join(filename), 17 * 1024) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.code == "ENOENT" => Ok(None),
        Err(e) => Err(e),
    }
}

fn verify_fulfilment_artifacts(
    root: &Path,
    draft: &DraftReceipt,
    licence: Option<&LicenceReceipt>,
    terms: Option<&Value>,
    handoff_key_path: &Path,
    licence_key_path: &Path,
) -> Result<Value, AcademyError> {
    let hk_bytes = read_handoff_bounded(handoff_key_path, false)?;
    let lk_bytes = read_handoff_bounded(licence_key_path, false)?;
    let (_, _, hk_der_b64) = ed25519_verifying_key(&hk_bytes).map_err(|_| {
        AcademyError::new(
            "academy_handover_key",
            "Use independently trusted Ed25519 public keys for handover checks.",
        )
    })?;
    let (_, lk_pem, _) = ed25519_verifying_key(&lk_bytes).map_err(|_| {
        AcademyError::new(
            "academy_handover_key",
            "Use independently trusted Ed25519 public keys for handover checks.",
        )
    })?;
    let handoff = read_optional_export(root, &handoff_filename(&draft.installation_id))?;
    let signed_lic = licence
        .map(|l| read_optional_export(root, &licence_filename(&l.request.action_id)))
        .transpose()?
        .flatten();
    let mut payload = json!({
        "target": handoff_target(draft),
        "public_key": hk_der_b64,
        "observed_ms": Timestamp::now().as_millisecond(),
    });
    if let Some(h) = handoff {
        payload["handoff"] = json!(URL_SAFE_NO_PAD.encode(h));
    }
    if let Some(l) = licence {
        payload["envelope"] = json!(l.envelope);
        payload["terms"] = terms.cloned().unwrap_or(Value::Null);
    }
    if let Some(sl) = signed_lic {
        payload["exported"] = json!(URL_SAFE_NO_PAD.encode(sl));
    }
    let result = decide_registry("handover-artifacts", payload, Some(&lk_pem))?;
    if result.get("error").and_then(Value::as_str) == Some("handoff") {
        return Err(AcademyError::new(
            "academy_handoff_mismatch",
            "The exported runtime handoff does not match the approved target and trusted key.",
        ));
    }
    if result.get("error").is_some() || result.get("now").and_then(Value::as_i64).is_none() {
        return Err(AcademyError::new(
            "academy_licence_mismatch",
            "The current licence or its export does not match the recorded terms and trusted key.",
        ));
    }
    Ok(result)
}

type FulfilmentState = (
    DraftReceipt,
    Option<LicenceReceipt>,
    Option<Value>,
    Option<FulfilmentReceipt>,
);

fn read_fulfilment_state(
    registry: &DraftRegistry,
    draft_id: &str,
) -> Result<FulfilmentState, AcademyError> {
    let mut input = history_input(registry);
    input["draft_id"] = json!(draft_id);
    input["fulfilments"] = Value::Array(
        registry
            .fulfilments
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|r| {
                json!({
                    "receipt": r,
                    "wire": serde_json::to_string(&r.request).unwrap_or_default(),
                })
            })
            .collect(),
    );
    let result = decide_registry("handover-state", input, None)?;
    let draft = registry
        .drafts
        .iter()
        .find(|r| r.draft.request_id == draft_id)
        .ok_or_else(|| {
            AcademyError::new(
                "academy_draft_not_found",
                "The approved customer draft could not be found.",
            )
        })?
        .clone();
    if result.is_null() {
        return Err(AcademyError::new(
            "academy_draft_not_found",
            "The approved customer draft could not be found.",
        ));
    }
    let lic_rows = registry.licences.as_deref().unwrap_or(&[]);
    let ful_rows = registry.fulfilments.as_deref().unwrap_or(&[]);
    let licence = selected(lic_rows, &result["licence_index"])?.cloned();
    let confirmed = selected(ful_rows, &result["confirmed_index"])?.cloned();
    let terms = if licence.is_some() {
        Some(read_plan(&result["plan"])?.0)
    } else {
        None
    };
    Ok((draft, licence, terms, confirmed))
}

fn handover_draft(d: &DraftReceipt) -> Value {
    json!({
        "installation_id": d.installation_id,
        "draft": {
            "request_id": d.draft.request_id,
            "purpose": d.draft.purpose,
            "target": { "edition": d.draft.target.edition },
            "licence": { "release_commit": d.draft.licence.release_commit },
        },
    })
}

pub fn fulfilment_status(
    root: &Path,
    draft_id: &str,
    handoff_key: &Path,
    licence_key: &Path,
) -> Result<Value, AcademyError> {
    require_registry_root(root)?;
    let (registry, _) = read_registry(root, None)?;
    let (draft, licence, terms, confirmed) = read_fulfilment_state(&registry, draft_id)?;
    let artifacts = verify_fulfilment_artifacts(
        root,
        &draft,
        licence.as_ref(),
        terms.as_ref(),
        handoff_key,
        licence_key,
    )?;
    let lic_proj = licence.map_or(Value::Null, |l| {
        json!({
            "request": {
                "action_id": l.request.action_id,
                "release_commit": l.request.release_commit,
            },
            "tier": l.tier,
        })
    });
    decide_registry(
        "readiness",
        json!({
            "operation": "status",
            "draft": handover_draft(&draft),
            "licence": lic_proj,
            "artifacts": artifacts,
            "confirmed": confirmed,
        }),
        None,
    )
}

pub fn fulfilment_action(
    root: &Path,
    request: &FulfilmentRequest,
    handoff_key: &Path,
    licence_key: &Path,
    approval: Option<&str>,
) -> Result<Value, AcademyError> {
    let run_review = || -> Result<Value, AcademyError> {
        let (mut registry, _) = read_registry(root, None)?;
        let (draft, licence, terms, confirmed) =
            read_fulfilment_state(&registry, &request.draft_request_id)?;
        if let Some(ref conf) = confirmed
            && &conf.request != request
        {
            return Err(AcademyError::new(
                "academy_handover_conflict",
                "This academy already has a different confirmed handover.",
            ));
        }
        if confirmed.is_none()
            && licence.as_ref().map(|l| l.request.action_id.as_str())
                != Some(request.licence_action_id.as_str())
        {
            return Err(AcademyError::new(
                "academy_handover_licence_mismatch",
                "Review the current licence action before confirming delivery.",
            ));
        }
        let (plan_val, artifacts_now) = if let Some(ref conf) = confirmed {
            (serde_json::to_value(conf).unwrap_or(Value::Null), None)
        } else {
            let lic = licence.as_ref().ok_or_else(|| {
                AcademyError::new(
                    "academy_handover_licence_mismatch",
                    "Review the current licence action before confirming delivery.",
                )
            })?;
            let artifacts = verify_fulfilment_artifacts(
                root,
                &draft,
                Some(lic),
                terms.as_ref(),
                handoff_key,
                licence_key,
            )?;
            let now_ms = artifacts["now"].as_i64().unwrap_or(0);
            let wire = serde_json::to_string(request).unwrap_or_default();
            let p = decide_registry(
                "fulfilment",
                json!({
                    "draft": project_draft(&draft),
                    "wire": wire,
                    "licence": project_licence(Some(lic)),
                    "artifacts": {
                        "handoff_sha256": artifacts["handoff_sha256"],
                        "licence_exported": artifacts["licence_exported"],
                        "licence_state": artifacts["licence_state"],
                    },
                }),
                None,
            )?;
            let plan_obj = json!({
                "request": request,
                "handoff_sha256": p["handoff_sha256"],
                "licence_sha256": p["licence_sha256"],
                "approval_sha256": p["approval_sha256"],
            });
            (plan_obj, Some(now_ms))
        };
        let summary = decide_registry(
            "readiness",
            json!({
                "operation": "summary",
                "draft": handover_draft(&draft),
                "record": plan_val,
            }),
            None,
        )?;
        let Some(app) = approval else {
            return Ok(summary);
        };
        let expected_app = format!(
            "CONFIRM {}",
            plan_val["approval_sha256"].as_str().unwrap_or("")
        );
        if app != expected_app {
            return Err(AcademyError::new(
                "academy_approval_mismatch",
                "Approval does not match this handover request. Preview it again.",
            ));
        }
        if confirmed.is_some() {
            let mut out = summary;
            out["created"] = json!(false);
            return Ok(out);
        }
        let now_ms = artifacts_now.unwrap_or_else(|| Timestamp::now().as_millisecond());
        let confirmed_at = Timestamp::from_millisecond(now_ms)
            .unwrap_or_else(|_| Timestamp::now())
            .to_string();
        let receipt = FulfilmentReceipt {
            request: request.clone(),
            handoff_sha256: plan_val["handoff_sha256"].as_str().unwrap_or("").to_owned(),
            licence_sha256: plan_val["licence_sha256"].as_str().unwrap_or("").to_owned(),
            approval_sha256: plan_val["approval_sha256"]
                .as_str()
                .unwrap_or("")
                .to_owned(),
            confirmed_at,
        };
        registry
            .fulfilments
            .get_or_insert_default()
            .push(receipt.clone());
        let _ = read_fulfilment_state(&registry, &request.draft_request_id)?;
        write_registry(root, &registry)?;
        let mut out = decide_registry(
            "readiness",
            json!({
                "operation": "summary",
                "draft": handover_draft(&draft),
                "record": receipt,
            }),
            None,
        )?;
        out["created"] = json!(true);
        Ok(out)
    };
    if approval.is_none() {
        run_review()
    } else {
        with_registry_lock(root, run_review)
    }
}
