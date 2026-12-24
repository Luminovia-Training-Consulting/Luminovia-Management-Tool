//! Translate a bounded document request into a closed set of authorization
//! operations. No caller-supplied method, receipt flag or actor is forwarded.
use super::{Value, json, parse_uuid_bytes};

pub fn document_input(body: &[u8]) -> Value {
    serde_json::from_slice::<Value>(body)
        .ok()
        .as_ref()
        .and_then(document_input_value)
        .unwrap_or(Value::Null)
}

pub fn document_input_value(v: &Value) -> Option<Value> {
    let obj = v.as_object()?;
    let kind = v["kind"].as_str()?;
    let only = |fields: &[&str]| {
        obj.keys()
            .all(|k| k == "kind" || fields.contains(&k.as_str()))
    };
    let id = |field: &str| v[field].as_str().filter(|s| parse_uuid_bytes(s).is_ok());
    let locale = matches!(v["locale"].as_str(), Some("en" | "de"));
    let reason = || {
        v["reason"]
            .as_str()
            .filter(|s| (8..=300).contains(&s.trim().encode_utf16().count()))
    };
    let (name, mut args) = match kind {
        "qualification_passport" if only(&["locale"]) && locale => (
            "own_qualification_passport",
            // Both authorization reads must use exactly the same issue instant.
            // Passport grants accept only whole microseconds.
            json!({"p_locale":v["locale"],"p_as_of":jiff::Timestamp::from_microsecond(
                jiff::Timestamp::now().as_microsecond()
            ).ok()?.to_string()}),
        ),
        "attendance" | "attendance_session" if only(&["id", "format"]) => {
            let mut args = json!({"p_kind":kind,"p_id":id("id")?});
            if let Some(format) = obj.get("format") {
                match format.as_str()? {
                    "pdf" => {}
                    "csv" => args["p_format"] = json!("csv"),
                    _ => return None,
                }
            }
            ("course_document_access", args)
        }
        "resource" | "exam" | "completion" | "attendance_evidence" if only(&["id"]) => (
            "course_document_access",
            json!({"p_kind":kind,"p_id":id("id")?}),
        ),
        "retained_course_file"
            if only(&[
                "organisation_id",
                "run_id",
                "id",
                "version_id",
                "file_kind",
                "reason",
            ]) && matches!(v["file_kind"].as_str(), Some("exam" | "material")) =>
        {
            (
                "retained_course_file_access",
                json!({"p_organisation_id":id("organisation_id")?,
                "p_run_id":id("run_id")?,"p_file_kind":v["file_kind"],"p_file_id":id("id")?,
                "p_version_id":id("version_id")?,"p_reason":reason()?,"p_record_access":false}),
            )
        }
        "course_chat_attachment" if only(&["id", "version_id", "organisation_id", "reason"]) => {
            if obj.contains_key("organisation_id") || obj.contains_key("reason") {
                id("organisation_id")?;
                reason()?;
            }
            (
                "course_chat_attachment_access",
                json!({"p_message_id":id("id")?,"p_version_id":id("version_id")?,
                "p_organisation_id":v["organisation_id"],"p_reason":v["reason"]}),
            )
        }
        "wiki_resource" if only(&["id"]) => ("wiki_attachment_access", json!({"p_id":id("id")?})),
        "request_resource" if only(&["id", "request_id"]) => (
            "client_request_document_access",
            json!({"p_request_id":id("request_id")?,"p_version_id":id("id")?}),
        ),
        "participant_submission" | "teaching_outline" if only(&["id", "version_id"]) => (
            if kind == "participant_submission" {
                "course_submission_access"
            } else {
                "course_teaching_outline_access"
            },
            json!({"p_run_id":id("id")?,"p_version_id":id("version_id")?}),
        ),
        "portfolio_evidence"
            if only(&["id", "version_id", "revision", "shared"])
                && (1..=30).contains(&v["revision"].as_u64()?) =>
        {
            (
                "learning_portfolio_evidence_access",
                json!({"p_id":id("id")?,"p_version_id":id("version_id")?,
                "p_revision":v["revision"],"p_shared":v["shared"].as_bool()?}),
            )
        }
        "assignment_confirmation"
            if only(&["id", "locale"]) && (!obj.contains_key("locale") || locale) =>
        {
            ("assignment_confirmation", json!({"p_claim_id":id("id")?}))
        }
        "earnings_statement" if only(&["from", "until", "all"]) => {
            for field in ["from", "until"] {
                let s = v[field].as_str()?;
                if s.len() != 10 || s.parse::<jiff::civil::Date>().is_err() {
                    return None;
                }
            }
            let all = match obj.get("all") {
                Some(b) => b.as_bool()?,
                None => false,
            };
            (
                "finance_statement",
                json!({"p_from":v["from"],"p_until":v["until"],"p_all":all}),
            )
        }
        _ => return None,
    };
    // Only the storage-only adapter calls this projection. It uses native
    // rendering for these documents and a distinct CSV path for attendance.
    let lines = match kind {
        "assignment_confirmation" => {
            if locale {
                args["p_render_locale"] = v["locale"].clone();
            }
            true
        }
        "earnings_statement" | "completion" | "qualification_passport" => true,
        "attendance" | "attendance_session" => v["format"] != "csv",
        _ => false,
    };
    if lines {
        args["p_render_lines"] = Value::Bool(true);
    }
    // Only the authorized resource ID enters the admin journal. Neither
    // private chat downloads nor qualification passports are journalled.
    let journal = match kind {
        "participant_submission" => Some(id("version_id")?),
        "resource"
        | "exam"
        | "wiki_resource"
        | "request_resource"
        | "attendance"
        | "attendance_session"
        | "attendance_evidence"
        | "completion"
        | "assignment_confirmation"
        | "retained_course_file" => Some(id("id")?),
        _ => None,
    };
    let receipt = match kind {
        "participant_submission" => "submission",
        "retained_course_file" => "retained",
        _ => "none",
    };
    let delivery = if lines {
        "pdf"
    } else if args["p_format"] == "csv" {
        "csv"
    } else {
        "storage"
    };
    Some(
        json!({"delivery":delivery,"name":name,"args":args,"renderLines":lines,"journal":journal,"receipt":receipt}),
    )
}
