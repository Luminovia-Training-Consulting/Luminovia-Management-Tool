//! Reservation visibility and idempotent upload terminal-state decisions.
use super::document_http::Service;
use serde_json::{Value, json};

type Failure = (u16, &'static str);

pub(super) async fn current(
    service: &Service,
    token: &str,
    plan: &Value,
    reservation: &Value,
) -> Result<(Value, Value), Failure> {
    let document_id = reservation["document_id"]
        .as_str()
        .ok_or((503, "upload_failed"))?;
    let version_id = reservation["version_id"]
        .as_str()
        .ok_or((503, "upload_failed"))?;
    if let Some(lookup) = plan.get("lookup").filter(|v| !v.is_null()) {
        let operation = lookup["operation"].as_str().ok_or((503, "upload_failed"))?;
        let mut args = lookup["args"].as_object().cloned().unwrap_or_default();
        args.insert("p_document_id".into(), json!(document_id));
        args.insert("p_version_id".into(), json!(version_id));
        let mut status = service
            .rpc(token, operation, &Value::Object(args))
            .await
            .map_err(|_| (403, "access_denied"))?;
        let doc = status
            .get_mut("document")
            .filter(|v| v.is_object())
            .map(Value::take)
            .ok_or((403, "access_denied"))?;
        if lookup["kind"]
            .as_str()
            .is_some_and(|kind| doc["kind"].as_str() != Some(kind))
        {
            return Err((403, "access_denied"));
        }
        let observed = json!({"sha256":status["sha256"],"status":doc["status"]});
        return Ok((doc, observed));
    }
    let doc = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":document_id}),
        )
        .await
        .map_err(|_| (403, "access_denied"))?;
    let observed = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":document_id,"p_version_id":version_id}),
        )
        .await
        .map_err(|_| (503, "upload_failed"))?;
    Ok((doc, observed))
}

pub(super) fn terminal(
    doc: &Value,
    observed: &Value,
    reservation: &Value,
    digest: &str,
) -> Result<bool, Failure> {
    let version = reservation["version_id"]
        .as_str()
        .ok_or((503, "upload_failed"))?;
    if doc["current_version_id"].as_str() != Some(version) {
        return Err((409, "version_superseded"));
    }
    if observed.is_null() {
        return Err((503, "upload_failed"));
    }
    if observed["sha256"].as_str().is_some_and(|sha| sha != digest) {
        return Err((409, "idempotency_conflict"));
    }
    match doc["status"].as_str() {
        Some("clean") if observed["status"] == "clean" && observed["sha256"].as_str().is_some() => {
            Ok(true)
        }
        Some("clean") => Err((503, "upload_failed")),
        Some("rejected") => Err((422, "scan_rejected")),
        _ if observed["status"] == "clean" || observed["status"] == "rejected" => {
            Err((503, "upload_failed"))
        }
        _ => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_only_accepts_a_clean_matching_current_version() {
        let reservation = json!({"version_id":"current"});
        let doc = json!({"current_version_id":"current","status":"clean"});
        let version = json!({"status":"clean","sha256":"digest"});
        let check = |doc: &Value, version: &Value| terminal(doc, version, &reservation, "digest");
        assert_eq!(check(&doc, &version), Ok(true));
        assert_eq!(
            check(&doc, &json!({"status":"clean"})),
            Err((503, "upload_failed"))
        );
        assert_eq!(
            check(&doc, &json!({"status":"clean","sha256":"other"})),
            Err((409, "idempotency_conflict"))
        );
        assert_eq!(
            check(&json!({"current_version_id":"new"}), &version),
            Err((409, "version_superseded"))
        );
        assert_eq!(
            check(
                &json!({"current_version_id":"current","status":"rejected"}),
                &version
            ),
            Err((422, "scan_rejected"))
        );
        let pending = json!({"current_version_id":"current","status":"pending"});
        assert_eq!(check(&pending, &version), Err((503, "upload_failed")));
        assert_eq!(check(&pending, &json!({"status":"pending"})), Ok(false));
    }
}
