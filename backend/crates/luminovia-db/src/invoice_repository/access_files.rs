//! Signed file grants only. The gateway still verifies bytes and controls
//! downloads. Service-only storage lookups are never routed here.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, nested::call, parse_uuid_bytes,
    period::bounded, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod dao;
mod reports {
    use super::*;
    use luminovia_domain::attendance_csv::{
        AttendanceFacts, AttendancePerson, AttendanceReport, AttendanceSession,
        write_attendance_csv,
    };
    use sha2::{Digest, Sha256};
    use std::collections::BTreeMap;
    fn decode(s: &str) -> Result<Value> {
        serde_json::from_str(s).map_err(|_| INVALID)
    }
    async fn brand(db: &mut PgConnection, internal: bool) -> Result<Value> {
        let Some(row) = dao::brand(db).await? else {
            return Ok(Value::Null);
        };
        let pick = |key: &str, fallback: &str| -> Result<Option<String>> {
            if let Some(value) = row
                .try_get::<Option<String>, _>(key)?
                .filter(|value| !value.trim().is_empty())
            {
                return Ok(Some(value));
            }
            Ok(row
                .try_get::<Option<String>, _>(fallback)?
                .filter(|value| !value.trim().is_empty()))
        };
        let name = pick("name", "release_name")?;
        let short_name = pick("short_name", "release_short_name")?;
        let theme_color = pick("theme_color", "release_color")?;
        if internal && name.is_none() {
            return Ok(Value::Null);
        }
        let (default_name, default_short) = if internal {
            ("Luminovia Training & Consulting", "Luminovia Portal")
        } else {
            ("Academy", "Academy")
        };
        Ok(json!({
            "name": name.unwrap_or_else(|| default_name.into()),
            "short_name": short_name.unwrap_or_else(|| default_short.into()),
            "theme_color": theme_color.unwrap_or_else(|| "#172b4b".into()),
        }))
    }
    pub(super) async fn completion(db: &mut PgConnection, internal: bool) -> Result<Value> {
        let row = dao::completion(db).await?.ok_or(DENIED)?;
        let mut result = decode(text(&row, "snapshot")?)?;
        let fields = result.as_object_mut().ok_or(INVALID)?;
        fields.insert("id".into(), json!(text(&row, "id")?));
        fields.insert(
            "issued_at".into(),
            json!(instant(text(&row, "created_at")?)?),
        );
        let selected = match row.try_get::<Option<&str>, _>("academy_pdf_brand")? {
            Some(raw) => decode(raw)?,
            None => brand(db, internal).await?,
        };
        if !internal || !selected.is_null() {
            fields.insert("academy_pdf_brand".into(), selected);
        }
        Ok(result)
    }
    pub(super) async fn attendance(
        db: &mut PgConnection,
        internal: bool,
        csv: bool,
    ) -> Result<Value> {
        let (run, title, session) = dao::report(db).await?.ok_or(DENIED)?;
        let Some(session) = session else {
            if !internal {
                return Err(DENIED);
            }
            let workspace = call(db, "course_workspace", json!({"p_run_id":run})).await?;
            if !workspace["sessions"].is_array() || !workspace["roster"].is_array() {
                return Err(INVALID);
            }
            if csv {
                return Err(DENIED);
            }
            return Ok(
                json!({"id":run,"course":title,"sessions":workspace["sessions"],"roster":workspace["roster"]}),
            );
        };
        let register = call(
            db,
            "course_session_register",
            json!({"p_run_id":run,"p_session_id":session}),
        )
        .await?;
        let marks = bounded(dao::minutes(db).await?)?
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        let members = register["rows"].as_array().ok_or(INVALID)?;
        let mut roster = Vec::with_capacity(members.len());
        for member in members {
            let key = member["user_id"].as_str().ok_or(INVALID)?;
            let minutes = if member["status"].is_null() {
                None
            } else {
                marks.get(key).copied().flatten()
            };
            roster.push(json!({"user_id":key,"name":member["name"],"sessions":[{"session_id":session,
 "status":member["status"],"arrival_at":member["arrival_at"],"departure_at":member["departure_at"],"minutes":minutes}]}));
        }
        let mut result = json!({"report_scope":"session","id":run,"course":title,"time_zone":register["time_zone"],
 "sessions":[{"id":session,"starts_at":register["starts_at"],"ends_at":register["ends_at"]}],"roster":roster});
        let selected = brand(db, internal).await?;
        if !internal || !selected.is_null() {
            result["academy_pdf_brand"] = selected;
        }
        if csv {
            if result["report_scope"] != "session" {
                return Err(DENIED);
            }
            let session_facts = result["sessions"]
                .as_array()
                .and_then(|v| (v.len() == 1).then(|| &v[0]))
                .ok_or(INVALID)?;
            let csv_report = AttendanceReport {
                course_id: run.clone(),
                course: title.clone(),
                time_zone: result["time_zone"].as_str().ok_or(INVALID)?.to_owned(),
                session: AttendanceSession {
                    id: session_facts["id"].as_str().ok_or(INVALID)?.to_owned(),
                    starts_at: session_facts["starts_at"]
                        .as_str()
                        .ok_or(INVALID)?
                        .to_owned(),
                    ends_at: session_facts["ends_at"].as_str().ok_or(INVALID)?.to_owned(),
                },
                roster: result["roster"]
                    .as_array()
                    .ok_or(INVALID)?
                    .iter()
                    .map(|person| {
                        Ok(AttendancePerson {
                            user_id: person["user_id"].as_str().ok_or(INVALID)?.to_owned(),
                            name: person["name"].as_str().ok_or(INVALID)?.to_owned(),
                            attendance: {
                                let fact = person["sessions"]
                                    .as_array()
                                    .and_then(|v| v.first())
                                    .ok_or(INVALID)?;
                                if fact["session_id"].as_str() != Some(session.as_str()) {
                                    return Err(INVALID);
                                }
                                AttendanceFacts {
                                    status: optional_string(&fact["status"])?,
                                    arrival_at: optional_string(&fact["arrival_at"])?,
                                    departure_at: optional_string(&fact["departure_at"])?,
                                    minutes: optional_i64(&fact["minutes"])?,
                                }
                            },
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
            };
            let original = serde_json::to_vec(&result).map_err(|_| INVALID)?;
            let digest = Sha256::digest(&original);
            let mut bytes = Vec::new();
            write_attendance_csv(&csv_report, &mut bytes).map_err(|_| INVALID)?;
            let csv_text = String::from_utf8(bytes).map_err(|_| INVALID)?;
            let object = result.as_object_mut().ok_or(INVALID)?;
            object.remove("roster");
            object.insert("csv".into(), json!(csv_text));
            object.insert(
                "facts_sha256".into(),
                json!(
                    digest
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>()
                ),
            );
        }
        Ok(result)
    }

    fn optional_string(value: &Value) -> Result<Option<String>> {
        if value.is_null() {
            Ok(None)
        } else {
            value.as_str().map(|s| Some(s.to_owned())).ok_or(INVALID)
        }
    }
    fn optional_i64(value: &Value) -> Result<Option<i64>> {
        if value.is_null() {
            Ok(None)
        } else {
            value.as_i64().map(Some).ok_or(INVALID)
        }
    }
}
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 ACCESS_FILES_ROUTES,AccessFilesRequest,access_files;
 Course(Course),"course_document_access",false,course;
 Request(Brief),"client_request_document_access",false,brief;
 Chat(Chat),"course_chat_attachment_access",true,chat;
 Retained(Retained),"retained_course_file_access",true,retained;
 Qualification(Proof),"qualification_evidence_access",false,qualification;
 Portfolio(Portfolio),"learning_portfolio_evidence_access",false,portfolio;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Course {
    p_kind: String,
    p_id: String,
    p_format: Option<String>,
    #[serde(default)]
    p_render_lines: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brief {
    p_request_id: String,
    p_version_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chat {
    p_message_id: String,
    p_version_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    p_organisation_id: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    p_reason: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Retained {
    p_organisation_id: String,
    p_run_id: String,
    p_file_kind: String,
    p_file_id: String,
    p_version_id: String,
    p_reason: String,
    p_record_access: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    p_evidence_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Portfolio {
    p_id: String,
    p_revision: i32,
    p_shared: bool,
    p_version_id: String,
}

fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
#[derive(Default)]
struct Keys<'a> {
    kind: &'a str,
    version: Option<&'a str>,
    org: Option<&'a str>,
    run: Option<&'a str>,
    revision: Option<i32>,
}
async fn bind(db: &mut PgConnection, key: &str, p: Keys<'_>) -> Result<()> {
    local_context!(db,
        "access_id" => id(key)?,
        "access_kind" => p.kind,
        "access_version" => p.version.map(id).transpose()?.unwrap_or_default(),
        "access_org" => p.org.map(id).transpose()?.unwrap_or_default(),
        "access_run" => p.run.map(id).transpose()?.unwrap_or_default(),
        "access_revision" => p.revision.map(|v|v.to_string()).unwrap_or_default(),
    )
    .await?;
    Ok(())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn metadata(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"version_id":text(r,"version_id")?,"name":text(r,"original_name")?,"mime_type":text(r,"mime_type")?,
 "size_bytes":r.try_get::<i64,_>("size_bytes")?,"sha256":text(r,"sha256")?}),
    )
}
async fn document(db: &mut PgConnection, view: dao::Document) -> Result<Value> {
    let row = dao::document(db, view).await?.ok_or(DENIED)?;
    if row.try_get::<Option<&str>, _>("id")?.is_none() {
        return Ok(Value::Null);
    }
    Ok(
        json!({"id":text(&row,"id")?,"document_id":text(&row,"document_id")?,"object_path":text(&row,"object_path")?,
 "name":text(&row,"original_name")?,"mime_type":text(&row,"mime_type")?,"sha256":row.try_get::<Option<&str>,_>("sha256")?}),
    )
}
async fn course(db: &mut PgConnection, p: Course) -> Result<Value> {
    let kind = p.p_kind.as_str();
    if p.p_format.as_deref().is_some_and(|format| format != "csv") {
        return Err(BAD);
    }
    let csv = p.p_format.as_deref() == Some("csv");
    if p.p_render_lines
        && (csv || !matches!(kind, "attendance" | "attendance_session" | "completion"))
    {
        return Err(BAD);
    }
    if csv && !matches!(kind, "attendance" | "attendance_session") {
        return Err(BAD);
    }
    if !matches!(
        kind,
        "resource"
            | "exam"
            | "completion"
            | "attendance"
            | "attendance_session"
            | "attendance_evidence"
    ) {
        return Err(BAD);
    }
    bind(
        db,
        &p.p_id,
        Keys {
            kind,
            ..Keys::default()
        },
    )
    .await?;
    let internal = dao::internal(db).await?.ok_or(DENIED)?;
    let mut result = match kind {
        "resource" => document(db, dao::Document::Material).await,
        "exam" => {
            use super::exams::window;
            window::bind(db, window::Source::File).await?;
            document(db, dao::Document::Exam).await
        }
        "attendance_evidence" if !internal => document(db, dao::Document::Scan).await,
        "completion" => reports::completion(db, internal).await,
        "attendance" => reports::attendance(db, internal, csv).await,
        "attendance_session" if internal => reports::attendance(db, true, csv).await,
        _ if internal => Err(BAD),
        _ => Err(DENIED),
    }?;
    if p.p_render_lines {
        let lines = luminovia_domain::document_lines::course(&result, kind == "completion")
            .ok_or(INVALID)?;
        result["render_lines"] = Value::Array(lines.into_iter().map(Value::String).collect());
    }
    Ok(result)
}
async fn brief(db: &mut PgConnection, p: Brief) -> Result<Value> {
    bind(
        db,
        &p.p_request_id,
        Keys {
            version: Some(&p.p_version_id),
            ..Keys::default()
        },
    )
    .await?;
    document(db, dao::Document::Request).await
}
async fn qualification(db: &mut PgConnection, p: Proof) -> Result<Value> {
    let row = dao::qualification(db, &id(&p.p_evidence_id)?)
        .await?
        .ok_or(DENIED)?;
    Ok(
        json!({"id":text(&row,"id")?,"user_id":text(&row,"user_id")?,"version_id":text(&row,"version_id")?,
 "document_id":text(&row,"document_id")?,"name":text(&row,"original_name")?,"sha256":text(&row,"sha256")?,
 "created_at":instant(text(&row,"created_at")?)?}),
    )
}
async fn portfolio(db: &mut PgConnection, p: Portfolio) -> Result<Value> {
    bind(
        db,
        &p.p_id,
        Keys {
            kind: if p.p_shared { "shared" } else { "own" },
            version: Some(&p.p_version_id),
            revision: Some(p.p_revision),
            ..Keys::default()
        },
    )
    .await?;
    let row = dao::portfolio(db).await?.ok_or(DENIED)?;
    metadata(&row)
}
async fn audit(db: &mut PgConnection, action: &str, run: &str, details: Value) -> Result<()> {
    let n = crate::invoice_repository::journal_dao::ACCESS_FILE_AUDIT
        .record(db, action, run, &details)
        .await?
        .rows_affected();
    if n != 1 {
        return Err(DENIED);
    }
    Ok(())
}
fn purpose(raw: &str) -> Option<&str> {
    let value = raw.trim_matches(' ');
    ((8..=300).contains(&value.chars().count()) && !value.contains('\0')).then_some(value)
}
async fn chat(db: &mut PgConnection, p: Chat) -> Result<Value> {
    let inspection = match (p.p_organisation_id.as_deref(), p.p_reason.as_deref()) {
        (Some(_), Some(reason)) => Some(purpose(reason).ok_or(DENIED)?),
        (None, None) => None,
        _ => return Err(DENIED),
    };
    bind(
        db,
        &p.p_message_id,
        Keys {
            version: Some(&p.p_version_id),
            org: p.p_organisation_id.as_deref(),
            ..Keys::default()
        },
    )
    .await?;
    let row = dao::chat(db).await?.ok_or(DENIED)?;
    let mut result = metadata(&row)?;
    result["object_path"] = json!(text(&row, "object_path")?);
    if let Some(reason) = inspection {
        audit(
            db,
            "course.chat_inspected",
            text(&row, "run_id")?,
            json!({"organisation_id":text(&row,"organisation_id")?,
 "purpose":reason,"message_id":id(&p.p_message_id)?,"attachment_version_id":result["version_id"]}),
        )
        .await?;
    }
    Ok(result)
}
async fn retained(db: &mut PgConnection, p: Retained) -> Result<Value> {
    bind(
        db,
        &p.p_file_id,
        Keys {
            kind: &p.p_file_kind,
            version: Some(&p.p_version_id),
            org: Some(&p.p_organisation_id),
            run: Some(&p.p_run_id),
            revision: None,
        },
    )
    .await?;
    dao::lock_retained(db).await?;
    let reason = purpose(&p.p_reason).ok_or(BAD)?;
    let row = dao::retained(db).await?.ok_or(DENIED)?;
    let result = metadata(&row)?;
    if p.p_record_access {
        audit(db,"course.retained_file_download_authorized",text(&row,"run_id")?,json!({"organisation_id":id(&p.p_organisation_id)?,
 "purpose":reason,"file_kind":p.p_file_kind,"file_id":id(&p.p_file_id)?,"version_id":result["version_id"]})).await?;
    }
    Ok(result)
}
