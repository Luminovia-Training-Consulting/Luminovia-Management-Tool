use super::*;
use crate::attendance_csv::{
    AttendanceFacts, AttendancePerson, AttendanceReport, AttendanceSession, write_attendance_csv,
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
pub(super) async fn attendance(db: &mut PgConnection, internal: bool, csv: bool) -> Result<Value> {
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
