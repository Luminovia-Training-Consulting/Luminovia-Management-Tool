use super::upload_mode::UploadMode;
use crate::upload_policy::ArchiveFormat;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::upload_policy::MAX_FILE_SIZE as MAX_FILE_BYTES;
const MAX_SCOPED_BYTES: usize = 10 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    query: String,
    multipart: bool,
    #[serde(default)]
    download: Option<Value>,
}

/// Project the exact upload/read query modes into the native files policy.
pub fn file_request(body: &[u8]) -> Value {
    let Ok(input) = serde_json::from_slice::<Input>(body) else {
        return Value::Null;
    };
    let Some((mode, learning_read_action)) = request_mode(&input.query, input.multipart) else {
        return Value::Null;
    };
    let scoped_intake = mode.is_some_and(|m| m != UploadMode::General);
    // Validate the bounded download command alongside the existing mode
    // projection so callers pay for one worker request. Authorization and
    // resource grants remain in the authenticated handlers/RPCs.
    // Older gateways only project the mode and validate the body locally.
    if let Some(download) = input.download.as_ref()
        && (input.multipart || !valid_download(download, learning_read_action))
    {
        return Value::Null;
    }
    json!({
        "scopedIntake":scoped_intake,
        "learningReadAction":learning_read_action,
        "archiveFormat":match mode.and_then(UploadMode::archive) {
            Some(ArchiveFormat::Scorm) => Some("scorm"),
            Some(ArchiveFormat::H5p) => Some("h5p"),
            _ => None,
        },
        "maxBytes":byte_limit(scoped_intake)
    })
}

fn byte_limit(scoped: bool) -> usize {
    if scoped {
        MAX_SCOPED_BYTES
    } else {
        MAX_FILE_BYTES
    }
}

/// Resolve the allowed multipart mode before consuming the body.
pub fn multipart_limits(query: &str) -> Option<(usize, Option<ArchiveFormat>)> {
    let mode = request_mode(query, true)?.0?;
    Some((byte_limit(mode != UploadMode::General), mode.archive()))
}

fn request_mode(
    query: &str,
    multipart: bool,
) -> Option<(Option<UploadMode>, Option<&'static str>)> {
    let learning_read_action = match query {
        "?mode=scorm-download" => Some("course_scorm_download"),
        "?mode=h5p-download" => Some("course_h5p_download"),
        "?mode=peer-feedback-download" => Some("course_peer_feedback_download"),
        _ => None,
    };
    let mode = UploadMode::parse(query);
    let scoped_intake = mode.is_some_and(|m| m != UploadMode::General);
    if (mode.is_none() && learning_read_action.is_none())
        || (scoped_intake && !multipart)
        || (learning_read_action.is_some() && multipart)
    {
        return None;
    }
    Some((mode, learning_read_action))
}

/// Native downloads cannot select a scoped multipart upload.
pub fn file_download_request(query: &str, download: &Value) -> bool {
    request_mode(query, false).is_some_and(|(_, action)| valid_download(download, action))
}

fn valid_download(value: &Value, learning_action: Option<&str>) -> bool {
    let Some(item) = value.as_object() else {
        return false;
    };
    let Some(action) = item.get("action").and_then(Value::as_str) else {
        return false;
    };
    if learning_action.is_some_and(|expected| action != expected) {
        return false;
    }
    let uuid = |key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .is_some_and(|s| super::parse_uuid_bytes(s).is_ok())
    };
    let exact =
        |keys: &[&str]| item.len() == keys.len() && keys.iter().all(|key| item.contains_key(*key));
    match action {
        "job_source_available" | "job_source_download" => {
            exact(&["action", "job_id", "source_id"]) && uuid("job_id") && uuid("source_id")
        }
        "avatar" => uuid("user_id") && item.get("version_id").is_none_or(|_| uuid("version_id")),
        "qualification_evidence_download" => uuid("evidence_id"),
        "contract_review_download" => {
            exact(&["action", "user_id", "version_id"]) && uuid("user_id") && uuid("version_id")
        }
        "organisation_contract_download" => {
            exact(&["action", "organisation_id", "id"]) && uuid("organisation_id") && uuid("id")
        }
        "course_peer_feedback_download" => {
            exact(&["action", "run_id", "round", "version_id"])
                && uuid("run_id")
                && uuid("version_id")
                && item.get("round").and_then(Value::as_f64).is_some_and(|n| {
                    n.is_finite() && n.fract() == 0.0 && (1.0..=999_999_999.0).contains(&n)
                })
        }
        "expense_receipt_download" => {
            exact(&["action", "expense_id", "version_id"])
                && uuid("expense_id")
                && uuid("version_id")
        }
        "course_scorm_download" | "course_h5p_download" => {
            exact(&["action", "run_id", "version_id"]) && uuid("run_id") && uuid("version_id")
        }
        "download" => uuid("id") && item.get("version_id").is_none_or(|_| uuid("version_id")),
        _ => false,
    }
}
