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
    let query = input.query.as_str();
    let learning_read_action = match query {
        "?mode=scorm-download" => Some("course_scorm_download"),
        "?mode=h5p-download" => Some("course_h5p_download"),
        "?mode=peer-feedback-download" => Some("course_peer_feedback_download"),
        _ => None,
    };
    let scoped_intake = matches!(
        query,
        "?mode=academy-material"
            | "?mode=academy-student-exam"
            | "?mode=academy-answer-key"
            | "?mode=academy-course-chat"
            | "?mode=academy-attendance"
            | "?mode=course-submission"
            | "?mode=exam-submission"
            | "?mode=assignment-submission"
            | "?mode=portfolio-evidence"
            | "?mode=expense-receipt"
            | "?mode=scorm-package"
            | "?mode=h5p-package"
    );
    if !(query.is_empty() || scoped_intake || learning_read_action.is_some())
        || (scoped_intake && !input.multipart)
        || (learning_read_action.is_some() && input.multipart)
    {
        return Value::Null;
    }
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
        "archiveFormat":match query {
            "?mode=scorm-package" => Some("scorm"),
            "?mode=h5p-package" => Some("h5p"),
            _ => None,
        },
        "maxBytes":if scoped_intake {MAX_SCOPED_BYTES} else {MAX_FILE_BYTES}
    })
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
