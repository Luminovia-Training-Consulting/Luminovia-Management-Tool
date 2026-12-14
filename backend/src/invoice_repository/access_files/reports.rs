use super::*;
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
pub(super) async fn attendance(db: &mut PgConnection, internal: bool) -> Result<Value> {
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
    Ok(result)
}
