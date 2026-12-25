//! Parse transport metadata only. The caller-scoped reservation rechecks
//! ownership, quota and grants before any object may be stored.
use super::upload_mode::UploadMode;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    query: String,
    name: String,
    declared: String,
    fields: Vec<(String, Option<String>)>,
}

pub fn upload_input(body: &[u8]) -> Value {
    serde_json::from_slice::<Input>(body)
        .ok()
        .and_then(|input| {
            upload_input_parts(&input.query, &input.name, &input.declared, &input.fields)
        })
        .unwrap_or(Value::Null)
}

fn contains_bidi_control(name: &str) -> bool {
    name.chars()
        .any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

fn has_valid_extension(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
}

/// Native callers that already parsed the bounded multipart stream can use
/// the same validation and projection without serializing an intermediate
/// JSON request. The wire adapter above remains the worker IPC entry point.
pub fn upload_input_parts(
    query: &str,
    name: &str,
    declared: &str,
    metadata: &[(String, Option<String>)],
) -> Option<Value> {
    if contains_bidi_control(name) {
        return None;
    }
    let mode = UploadMode::parse(query)?;
    let mut fields = BTreeMap::new();
    for (name, value) in metadata {
        if (name == "file") != value.is_none()
            || fields.insert(name.as_str(), value.as_deref()).is_some()
        {
            return None;
        }
    }
    let get = |key: &str| fields.get(key).copied().flatten();
    let uuid = |key: &str| -> Option<&str> {
        let text = get(key)?;
        super::parse_uuid_bytes(text).ok()?;
        Some(text)
    };
    if !fields.contains_key("file") {
        return None;
    }
    let client = uuid("client_id")?;
    let assignment = mode == UploadMode::AssignmentSubmission;
    let key = mode.target();
    if let Some(key) = key {
        uuid(key)?;
        if fields.len() != 3 + usize::from(assignment) {
            return None;
        }
    } else if [
        "academy_course_id",
        "academy_room_id",
        "academy_session_id",
        "course_run_id",
        "scorm_course_id",
        "h5p_course_id",
    ]
    .iter()
    .any(|k| fields.contains_key(k))
    {
        return None;
    }
    if assignment {
        uuid("assignment_id")?;
    } else if get("assignment_id").is_some() {
        return None;
    }
    if matches!(
        mode,
        UploadMode::PortfolioEvidence | UploadMode::ExpenseReceipt
    ) && fields.len() != 2
    {
        return None;
    }
    let scope = get("scope").unwrap_or("personal");
    let kind = get("kind").unwrap_or(if scope == "room" { "chat" } else { "material" });
    let company = kind == "organisation_contract";
    if company {
        uuid("contract_organisation_id")?;
        if mode != UploadMode::General || fields.len() != 4 {
            return None;
        }
    } else if get("contract_organisation_id").is_some() {
        return None;
    }
    let optional = |field: &str| get(field).filter(|s| !s.is_empty());
    let room = get("academy_room_id").or_else(|| optional("room_id"));
    let job = optional("job_id");
    let replace = optional("replace_id");
    let owner = optional("owner_id");
    for id in [room, job, replace, owner].into_iter().flatten() {
        super::parse_uuid_bytes(id).ok()?;
    }
    let message = get("message_only");
    if message.is_some()
        && (message != Some("true")
            || scope != "room"
            || kind != "chat"
            || room.is_none()
            || job.is_some()
            || replace.is_some()
            || owner.is_some())
    {
        return None;
    }
    let chat = get("course_chat");
    if chat.is_some() && (chat != Some("true") || message != Some("true")) {
        return None;
    }
    // The operation is selected exclusively by validated modes. The gateway
    // supplies the actual size, detected MIME type and digest after byte checks.
    let (operation, args, mime, digest) = match mode {
        UploadMode::ScormPackage => (
            "reserve_course_scorm_package",
            json!({"p_run_id":get("scorm_course_id")}),
            false,
            true,
        ),
        UploadMode::H5PPackage => (
            "reserve_course_h5p_package",
            json!({"p_run_id":get("h5p_course_id")}),
            false,
            true,
        ),
        UploadMode::PortfolioEvidence => {
            ("reserve_learning_portfolio_evidence", json!({}), true, true)
        }
        UploadMode::ExpenseReceipt => ("reserve_expense_receipt", json!({}), true, true),
        UploadMode::CourseSubmission => (
            "reserve_course_submission",
            json!({"p_run_id":get("course_run_id")}),
            true,
            true,
        ),
        UploadMode::ExamSubmission => (
            "reserve_course_exam_submission",
            json!({"p_run_id":get("course_run_id")}),
            true,
            true,
        ),
        UploadMode::AssignmentSubmission => (
            "reserve_course_assignment_submission",
            json!({"p_run_id":get("course_run_id"),"p_assignment_id":get("assignment_id")}),
            true,
            true,
        ),
        UploadMode::AcademyAttendance => (
            "reserve_academy_attendance_pdf",
            json!({"p_session_id":get("academy_session_id")}),
            false,
            true,
        ),
        UploadMode::AcademyCourseChat => (
            "reserve_academy_course_chat_file",
            json!({"p_room_id":room}),
            true,
            true,
        ),
        UploadMode::AcademyStudentExam => (
            "reserve_academy_student_exam_pdf",
            json!({"p_run_id":get("academy_course_id")}),
            false,
            true,
        ),
        UploadMode::AcademyAnswerKey => (
            "reserve_academy_answer_key_pdf",
            json!({"p_run_id":get("academy_course_id")}),
            false,
            true,
        ),
        UploadMode::AcademyMaterial => (
            "reserve_academy_course_material",
            json!({"p_run_id":get("academy_course_id")}),
            true,
            true,
        ),
        UploadMode::General if company => (
            "reserve_organisation_contract",
            json!({"p_organisation_id":get("contract_organisation_id")}),
            false,
            true,
        ),
        UploadMode::General if message.is_some() => (
            if chat.is_some() {
                "reserve_course_chat_document"
            } else {
                "reserve_message_document"
            },
            json!({"p_room_id":room}),
            true,
            false,
        ),
        UploadMode::General => (
            "reserve_document",
            json!({"p_scope":scope,"p_kind":kind,"p_room_id":room,"p_job_id":job,"p_replace_id":replace,"p_owner_id":owner}),
            true,
            false,
        ),
    };
    // Keep status access tied to the same target as the reservation. Course
    // participants cannot read general document tables.
    let status = |op: &str, target: Value, expected: Option<&str>| json!({"operation":op,"args":target,"kind":expected});
    let lookup = match operation {
        "reserve_course_scorm_package" => status(
            "course_scorm_upload_status",
            args.clone(),
            Some("scorm_package"),
        ),
        "reserve_course_h5p_package" => status(
            "course_h5p_upload_status",
            args.clone(),
            Some("h5p_package"),
        ),
        "reserve_expense_receipt" => status(
            "expense_receipt_upload_status",
            json!({}),
            Some("expense_receipt"),
        ),
        "reserve_learning_portfolio_evidence" => status(
            "learning_portfolio_evidence_upload_status",
            json!({}),
            Some("portfolio_evidence"),
        ),
        "reserve_organisation_contract" => status(
            "organisation_contract_upload_status",
            args.clone(),
            Some("organisation_contract"),
        ),
        "reserve_course_submission"
        | "reserve_course_assignment_submission"
        | "reserve_course_exam_submission" => status(
            "course_submission_status",
            json!({"p_run_id":get("course_run_id")}),
            None,
        ),
        "reserve_academy_attendance_pdf" => {
            status("academy_attendance_upload_status", args.clone(), None)
        }
        "reserve_academy_course_material"
        | "reserve_academy_student_exam_pdf"
        | "reserve_academy_answer_key_pdf" => {
            status("academy_course_material_status", args.clone(), None)
        }
        "reserve_course_chat_document" | "reserve_academy_course_chat_file" => {
            status("course_chat_upload_status", args.clone(), None)
        }
        "reserve_document" | "reserve_message_document" => Value::Null,
        _ => return None,
    };
    let scan = match mode {
        UploadMode::PortfolioEvidence | UploadMode::ScormPackage | UploadMode::H5PPackage => {
            Some("learning_upload_scan")
        }
        _ if get("course_run_id").is_some() => Some("course_submission_scan"),
        _ if key.is_some() => Some("academy_course_material_scan"),
        _ => None,
    };
    use luminovia_domain::upload_policy::expected_mime;
    let format = mode.archive();
    let expected = has_valid_extension(name)
        .then(|| expected_mime(name, declared, format).ok())
        .flatten();
    Some(json!({
        "expectedMime":expected,
        "reservation":{"operation":operation,"args":args,"mime":mime,"digest":digest},
        "lookup":lookup,"scan":scan,
        "pdf":company || kind == "invoice" || matches!(mode,UploadMode::AcademyStudentExam | UploadMode::AcademyAnswerKey | UploadMode::AcademyAttendance),
        "submissionRun":get("course_run_id"),"clientId":client,"kind":kind
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn general_fields() -> Vec<(String, Option<String>)> {
        vec![
            (
                "client_id".to_owned(),
                Some("00000000-0000-0000-0000-000000000001".to_owned()),
            ),
            ("file".to_owned(), None),
        ]
    }

    #[test]
    fn upload_input_parts_rejects_bidi_control_characters() {
        let fields = general_fields();
        for ch in ('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}') {
            let name = format!("invoice{ch}fdp.pdf");
            assert!(
                upload_input_parts("", &name, "application/pdf", &fields).is_none(),
                "expected rejection for U+{:04X}",
                ch as u32
            );
        }
    }

    #[test]
    fn upload_input_parts_requires_dot_extension_for_expected_mime() {
        let fields = general_fields();
        for bare in ["pdf", "txt", ".pdf", "notes."] {
            let plan = upload_input_parts("", bare, "", &fields).expect("plan should parse");
            assert!(
                plan["expectedMime"].is_null(),
                "expected null expectedMime for {bare:?}"
            );
        }
        let valid =
            upload_input_parts("", "notes.pdf", "application/pdf", &fields).expect("valid plan");
        assert_eq!(valid["expectedMime"], "application/pdf");
        let scorm_fields = vec![
            (
                "client_id".to_owned(),
                Some("00000000-0000-0000-0000-000000000001".to_owned()),
            ),
            (
                "scorm_course_id".to_owned(),
                Some("00000000-0000-0000-0000-000000000002".to_owned()),
            ),
            ("file".to_owned(), None),
        ];
        let bare_zip = upload_input_parts("?mode=scorm-package", "zip", "", &scorm_fields)
            .expect("scorm plan");
        assert!(bare_zip["expectedMime"].is_null());
        let valid_zip = upload_input_parts("?mode=scorm-package", "course.zip", "", &scorm_fields)
            .expect("valid scorm plan");
        assert_eq!(valid_zip["expectedMime"], "application/zip");
    }
}
