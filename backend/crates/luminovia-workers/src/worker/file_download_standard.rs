//! Standard caller-authorized clean-file download, with audit and a final
//! version/access check before the bytes leave the service.
use super::file_download_flow::{Download, DownloadBody, DownloadReply};
use super::{file_download_http::Service, uuid};
use luminovia_domain::upload_policy::canonical_sha256 as valid_digest;
use serde_json::{Value, json};

use luminovia_domain::upload_policy::MAX_FILE_SIZE;

pub(super) async fn handle(service: &Service, token: &str, actor: &str, input: &Value) -> Download {
    if token.is_empty() || !uuid(actor) {
        return Err((401, "authentication_required"));
    }
    let Some(action) = input.get("action").and_then(Value::as_str) else {
        return Err((400, "invalid_request"));
    };
    let Some(id) = input
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| uuid(id))
    else {
        return Err((400, "invalid_request"));
    };
    let requested_version = match input.get("version_id") {
        None => None,
        Some(value) => match value.as_str().filter(|id| uuid(id)) {
            Some(id) => Some(id),
            None => return Err((400, "invalid_request")),
        },
    };
    if action != "download" {
        return Err((400, "invalid_request"));
    }

    let document = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":id}),
        )
        .await
        .map_err(|_| (403, "access_denied"))?;
    if !document.is_object() {
        return Err((403, "access_denied"));
    }
    let document_id = document["id"]
        .as_str()
        .filter(|value| value.eq_ignore_ascii_case(id))
        .ok_or((403, "access_denied"))?;
    let version_id = requested_version
        .or_else(|| document["current_version_id"].as_str())
        .filter(|value| uuid(value))
        .ok_or((409, "file_not_clean"))?;

    let version = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":document_id,"p_version_id":version_id}),
        )
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    if !version.is_object()
        || version["status"] != "clean"
        || !version["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(version_id))
    {
        return Err((409, "file_not_clean"));
    }
    let object_path = version["object_path"]
        .as_str()
        .filter(|path| !path.is_empty())
        .ok_or((409, "file_not_clean"))?;
    let size = version["size_bytes"]
        .as_u64()
        .and_then(|size| usize::try_from(size).ok())
        .filter(|size| (1..=MAX_FILE_SIZE).contains(size))
        .ok_or((409, "file_not_clean"))?;
    let sha256 = match &version["sha256"] {
        Value::Null => None,
        Value::String(value) if valid_digest(value) => Some(value.as_str()),
        _ => return Err((409, "file_not_clean")),
    };
    let original_name = version["original_name"]
        .as_str()
        .ok_or((503, "download_unavailable"))?;
    let mime = version["mime_type"]
        .as_str()
        .filter(|mime| !mime.is_empty())
        .ok_or((503, "download_unavailable"))?;

    let stream = service
        .open_clean_stream(object_path, size, true, false, sha256)
        .await
        .map_err(|error| {
            let status = error.status();
            if status == 409 {
                (409, "file_not_clean")
            } else if status == 404 {
                (404, "file_not_found")
            } else {
                (503, "download_unavailable")
            }
        })?;

    // The visibility query is repeated after opening the Storage stream because
    // the caller may have lost resource access while the check was in flight.
    let current = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":document_id}),
        )
        .await
        .map_err(|_| (403, "access_denied"))?;
    if !current.is_object()
        || !current["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(document_id))
    {
        return Err((403, "access_denied"));
    }

    let admin_download = matches!(
        current["scope"].as_str(),
        Some("personal" | "job_before" | "job_after")
    ) && matches!(
        current["kind"].as_str(),
        Some("material" | "invoice" | "participant_submission")
    );
    if admin_download {
        service
            .evidence(
                token,
                "record_admin_file_download",
                &json!({"p_actor_id":actor,"p_resource_id":document_id}),
            )
            .await
            .map_err(|_| (503, "download_unavailable"))?;
    } else {
        let receipt = service
            .evidence(
                token,
                "record_document_download",
                &json!({
                    "p_actor_id":actor,
                    "p_document_id":document_id,
                    "p_version_id":version_id,
                    "p_sha256":version["sha256"],
                }),
            )
            .await
            .map_err(|_| (503, "download_unavailable"))?;
        if receipt != Value::Bool(true) {
            return Err((503, "download_unavailable"));
        }
    }

    let latest = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":document_id,"p_version_id":version_id}),
        )
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    if !same_version(&version, &latest) {
        return Err((403, "access_denied"));
    }

    let content_length = stream.content_length();
    let etag = stream.etag();
    Ok(DownloadReply {
        body: DownloadBody::Stream(Box::new(stream)),
        mime: mime.to_owned(),
        meta: download_disposition(original_name),
        content_length,
        etag,
    })
}

fn same_version(before: &Value, after: &Value) -> bool {
    after.is_object()
        && after["status"] == "clean"
        && [
            "id",
            "object_path",
            "size_bytes",
            "sha256",
            "original_name",
            "mime_type",
        ]
        .iter()
        .all(|key| before.get(*key) == after.get(*key))
}

pub(super) fn download_disposition(input: &str) -> String {
    let name = super::upload_form::safe_name(input);
    let mut encoded = String::new();
    for byte in name.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'!' | b'~') {
            encoded.push(*byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    format!("attachment; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn final_download_check_rejects_revocation_and_metadata_changes() {
        let original = json!({"id":"version","object_path":"document/version","sha256":"a".repeat(64),"size_bytes":10,"original_name":"lesson.pdf","mime_type":"application/pdf","status":"clean"});
        assert!(same_version(&original, &original));
        assert!(!same_version(&original, &Value::Null));
        for key in original.as_object().unwrap().keys() {
            let mut changed = original.clone();
            changed[key] = Value::Null;
            assert!(!same_version(&original, &changed), "{key}");
        }
    }
}
