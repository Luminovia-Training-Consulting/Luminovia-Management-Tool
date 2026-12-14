use super::*;
use crate::attendance_csv::{
    AttendanceFacts, AttendancePerson, AttendanceReport, AttendanceSession, write_attendance_csv,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
async fn brand(db: &mut PgConnection) -> Result<Value> {
    let Some(row)=sqlx::query("select name,short_name,theme_color,release_name,release_short_name,release_color from private.access_file_brand").fetch_optional(db).await? else{return Ok(Value::Null)};
    let field = |key: &str, fallback: &str, default: &str| -> Result<String> {
        Ok(row
            .try_get::<Option<String>, _>(key)?
            .or(row.try_get::<Option<String>, _>(fallback)?)
            .unwrap_or_else(|| default.into()))
    };
    Ok(
        json!({"name":field("name","release_name","Academy")?,"short_name":field("short_name","release_short_name","Academy")?,
 "theme_color":field("theme_color","release_color","#172b4b")?}),
    )
}
pub(super) async fn completion(db: &mut PgConnection, internal: bool) -> Result<Value> {
    let row=sqlx::query("select id::text,snapshot::text,created_at::text,academy_pdf_brand::text from private.access_file_completion").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let mut result = decode(text(&row, "snapshot")?)?;
    let fields = result.as_object_mut().ok_or(INVALID)?;
    fields.insert("id".into(), json!(text(&row, "id")?));
    fields.insert(
        "issued_at".into(),
        json!(instant(text(&row, "created_at")?)?),
    );
    if !internal {
        let selected = match row.try_get::<Option<&str>, _>("academy_pdf_brand")? {
            Some(raw) => decode(raw)?,
            None => brand(db).await?,
        };
        fields.insert("academy_pdf_brand".into(), selected);
    }
    Ok(result)
}
pub(super) async fn attendance(db: &mut PgConnection, internal: bool, csv: bool) -> Result<Value> {
    let (run, title, session) = sqlx::query_as::<_, (String, String, Option<String>)>(
        "select id::text,title,session_id::text from private.access_file_report",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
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
    let marks = bounded(
        sqlx::query_as::<_, (String, Option<i32>)>(
            "select user_id::text,minutes::int from private.access_file_minutes limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?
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
    if !internal {
        result["academy_pdf_brand"] = brand(db).await?;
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
