//! Parse transport metadata only. The caller-scoped reservation rechecks
//! ownership, quota and grants before any object may be stored.
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    query: String,
    fields: Vec<(String, Option<String>)>,
}

pub fn upload_input(body: &[u8]) -> Value {
    serde_json::from_slice::<Input>(body)
        .ok()
        .and_then(project)
        .unwrap_or(Value::Null)
}

fn project(input: Input) -> Option<Value> {
    let query = input.query.as_str();
    let mut fields = BTreeMap::new();
    for (name, value) in &input.fields {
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
    let assignment = query == "?mode=assignment-submission";
    let key = match query {
        "?mode=academy-material" | "?mode=academy-student-exam" | "?mode=academy-answer-key" => {
            Some("academy_course_id")
        }
        "?mode=academy-course-chat" => Some("academy_room_id"),
        "?mode=academy-attendance" => Some("academy_session_id"),
        "?mode=course-submission" | "?mode=exam-submission" | "?mode=assignment-submission" => {
            Some("course_run_id")
        }
        "?mode=scorm-package" => Some("scorm_course_id"),
        "?mode=h5p-package" => Some("h5p_course_id"),
        _ => None,
    };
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
    if matches!(query, "?mode=portfolio-evidence" | "?mode=expense-receipt") && fields.len() != 2 {
        return None;
    }
    let scope = get("scope").unwrap_or("personal");
    let kind = get("kind").unwrap_or(if scope == "room" { "chat" } else { "material" });
    let company = kind == "organisation_contract";
    if company {
        uuid("contract_organisation_id")?;
        if !query.is_empty() || fields.len() != 4 {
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
    Some(json!({
        "company":get("contract_organisation_id"),"companyUpload":company,
        "materialRun":get("academy_course_id"),"chatRoom":get("academy_room_id"),
        "attendanceSession":get("academy_session_id"),"submissionRun":get("course_run_id"),
        "archiveRun":get("scorm_course_id").or_else(||get("h5p_course_id")),
        "assignmentId":get("assignment_id"),"clientId":client,"scope":scope,"kind":kind,
        "roomId":room,"jobId":job,"replaceId":replace,"ownerId":owner,
        "messageOnly":message,"courseChat":chat
    }))
}
