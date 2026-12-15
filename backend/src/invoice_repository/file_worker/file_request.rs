use serde::Deserialize;
use serde_json::{Value, json};

const MAX_FILE_BYTES: usize = 100 * 1024 * 1024;
const MAX_SCOPED_BYTES: usize = 10 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    query: String,
    multipart: bool,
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
