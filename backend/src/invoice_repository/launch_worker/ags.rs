use super::*;
use crate::invoice_repository::grading::score::Decimal;

// Preserve PostgreSQL numeric's division scale for grades. Extremely small
// JSON numbers can fall below the fixed decimal helper's 28-place input bound.
fn score_ratio(n: f64, d: f64) -> String {
    let ratio =
        Decimal::parse(&n.abs().to_string()).and_then(|a| a.div(Decimal::parse(&d.to_string())?));
    ratio
        .map(Decimal::raw)
        .unwrap_or_else(|_| (n / d).to_string())
}
const MISSING: WorkerError = WorkerError::Missing;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgsRequest {
    pub p_deployment: String,
    pub p_token: String,
    pub p_action: String,
    pub p_item: Option<String>,
    pub p_input: Value,
    pub p_query: Option<Vec<(String, String)>>,
    pub p_canonical: Option<String>,
    #[serde(default)]
    pub p_page: bool,
}
fn string<'a>(v: &'a Value, k: &str) -> Result<Option<&'a str>> {
    match &v[k] {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s)),
        _ => Err(BAD),
    }
}
fn optional_id(v: &Value, k: &str) -> Result<Option<String>> {
    string(v, k)?.map(id).transpose()
}
fn optional_text<'a>(v: &'a Value, k: &str) -> Result<Option<&'a str>> {
    let s = string(v, k)?.filter(|s| !s.is_empty());
    if s.is_some_and(|s| s.chars().count() > 500) {
        return Err(BAD);
    }
    Ok(s)
}
// Jiff also accepts extended time-zone annotations. AGS accepts only
// the RFC 3339 wire form with at most nanosecond precision.
fn ags_timestamp(s: &str) -> Result<jiff::Timestamp> {
    if !matches!(s.as_bytes().get(10), Some(b'T' | b't'))
        || s.split_once('.')
            .is_some_and(|(_, tail)| tail.bytes().take_while(u8::is_ascii_digit).count() > 9)
    {
        return Err(BAD);
    }
    let at = time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
        .map_err(|_| BAD)?;
    jiff::Timestamp::from_nanosecond(at.unix_timestamp_nanos()).map_err(|_| BAD)
}

fn optional_date(v: &Value, k: &str) -> Result<Option<jiff::Timestamp>> {
    string(v, k)?
        .filter(|s| !s.is_empty())
        .map(ags_timestamp)
        .transpose()
}
pub(super) fn maximum(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|n| (0.000001..=1e12).contains(n))
        .ok_or(BAD)
}
fn number(r: &PgRow, key: &str) -> Result<f64> {
    text(r, key)?.parse().map_err(|_| INVALID)
}
fn strip(mut v: Value) -> Result<Value> {
    v.as_object_mut()
        .ok_or(INVALID)?
        .retain(|_, v| !v.is_null());
    Ok(v)
}
fn item(r: &PgRow) -> Result<Value> {
    let opt = |k: &str| r.try_get::<Option<&str>, _>(k);
    let time = |k: &str| -> Result<Option<String>> { Ok(opt(k)?.map(stamp).transpose()?.map(utc)) };
    strip(
        json!({"id":text(r,"id")?,"label":text(r,"label")?,"scoreMaximum":number(r,"score_maximum")?,
        "resourceLinkId":opt("resource_link_id")?,"resourceId":opt("resource_id")?,"tag":opt("tag")?,
        "startDateTime":time("starts_at")?,"endDateTime":time("ends_at")?}),
    )
}
fn page(v: &Value) -> Result<(Option<String>, i64)> {
    let n = match &v["limit"] {
        Value::Null => 100,
        Value::String(s) => s.parse().map_err(|_| BAD)?,
        n => n.as_i64().ok_or(BAD)?,
    };
    if !(1..=200).contains(&n) {
        return Err(BAD);
    }
    Ok((optional_id(v, "after")?, n + 1))
}
pub async fn lti_ags_service(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    execute_ags(tx, installation, arguments(body).ok_or(BAD)?).await
}

pub async fn execute_ags(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    mut s: AgsRequest,
) -> Result<Value> {
    let action = s.p_action.as_str();
    if let Some(pairs) = s.p_query.as_ref() {
        if !matches!(action, "list" | "results")
            || s.p_input.as_object().is_none_or(|o| !o.is_empty())
        {
            return Err(BAD);
        }
        let borrowed: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let parsed = crate::lti_ags::read_input(&borrowed, action == "results").ok_or(BAD)?;
        let mut normalized = serde_json::Map::new();
        for (key, value) in parsed {
            let value = match value {
                crate::lti_ags::InputValue::Text(v) => Value::String(v),
                crate::lti_ags::InputValue::Limit(v) => Value::Number(v.into()),
            };
            normalized.insert(key.to_owned(), value);
        }
        s.p_input = Value::Object(normalized);
    }
    if s.p_page && s.p_query.is_none() {
        return Err(BAD);
    }
    let response = |mut rows: Value| -> Result<Value> {
        if s.p_query.is_none() {
            return Ok(rows);
        }
        let mut envelope = serde_json::Map::new();
        if s.p_page {
            // The query fetches one extra row. Never expose that row or use
            // it as the exclusive cursor, which would skip the next item.
            let limit = s.p_input["limit"].as_u64().unwrap_or(100) as usize;
            let records = rows.as_array_mut().ok_or(INVALID)?;
            let next = if records.len() > limit {
                records.truncate(limit);
                let key = if action == "results" { "userId" } else { "id" };
                let cursor = records.last().ok_or(INVALID)?[key]
                    .as_str()
                    .ok_or(INVALID)?;
                Value::String(id(cursor)?)
            } else {
                Value::Null
            };
            envelope.insert("next_after".to_owned(), next);
        }
        envelope.insert("rows".to_owned(), rows);
        envelope.insert("input".to_owned(), s.p_input.clone());
        Ok(Value::Object(envelope))
    };
    let v = &s.p_input;
    if !matches!(
        action,
        "list" | "read" | "update" | "create" | "delete" | "score" | "results"
    ) || matches!(action, "list" | "create") != s.p_item.is_none()
        || !v.is_object()
        || canonical(v).len() > 8192
    {
        return Err(BAD);
    }
    if matches!(action, "create" | "update") {
        let canonical_uri = s.p_canonical.as_deref().ok_or(BAD)?;
        let parsed = reqwest::Url::parse(canonical_uri).map_err(|_| BAD)?;
        let mut suffix = format!(
            "/functions/v1/learning-lti/ags/{}/lineitems",
            s.p_deployment
        );
        if let Some(item) = &s.p_item {
            suffix.push('/');
            suffix.push_str(item);
        }
        if parsed.scheme() != "https"
            || parsed.host_str().is_none()
            || parsed.username() != ""
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || !parsed.path().ends_with(&suffix)
        {
            return Err(BAD);
        }
        if action == "create" && v.get("id").is_some()
            || action == "update"
                && v.get("id")
                    .is_some_and(|id| id.as_str() != Some(canonical_uri))
        {
            return Err(BAD);
        }
    } else if s.p_canonical.is_some() {
        return Err(BAD);
    }
    let db = &mut **tx;
    let now = scope(
        db,
        installation,
        action,
        Some(&s.p_deployment),
        Some(&s.p_token),
        None,
    )
    .await?;
    let t = tool(db).await?;
    let deployment = text(&t, "id")?;
    if action == "list" {
        let (after, n) = page(v)?;
        let rows=sqlx::query("select id::text,label,score_maximum::text,resource_link_id::text,resource_id,tag,starts_at::text,ends_at::text
 from private.lw_items where archived_at is null and ($1::text is null or id>$1::text::uuid)
 and ($2::text is null or resource_id=$2) and ($3::text is null or tag=$3)
 and ($4::text is null or resource_link_id=$4::text::uuid) order by id limit $5")
            .bind(after).bind(string(v,"resource_id")?).bind(string(v,"tag")?).bind(optional_id(v,"resource_link_id")?).bind(n)
            .fetch_all(db).await?;
        let result = Value::Array(rows.iter().map(item).collect::<Result<_>>()?);
        return response(result);
    }
    if action == "create" {
        return write(db, deployment, None, v).await;
    }
    let key = id(s.p_item.as_deref().ok_or(BAD)?)?;
    sqlx::query("select set_config('luminovia.lti_item',$1,true)")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    let row=sqlx::query("select id::text,label,score_maximum::text,resource_link_id::text,resource_id,tag,starts_at::text,ends_at::text
 from private.lw_items where archived_at is null for no key update").fetch_optional(&mut *db).await?.ok_or(MISSING)?;
    let result = match action {
        "read" => item(&row),
        "delete" => {
            let action_at = jiff::Timestamp::now().to_string();
            if sqlx::query("update private.lw_retire_items set archived_at=$1::text::timestamptz where archived_at is null")
                .bind(action_at).execute(db).await?.rows_affected()!=1{return Err(MISSING)}
            Ok(Value::Bool(true))
        }
        "update" => write(db, deployment, Some(&row), v).await,
        "results" => results(db, number(&row, "score_maximum")?, v).await,
        "score" => score(db, deployment, &key, v, now).await,
        _ => Err(BAD),
    }?;
    response(result)
}
async fn write(
    db: &mut PgConnection,
    deployment: &str,
    prior: Option<&PgRow>,
    v: &Value,
) -> Result<Value> {
    let label = v["label"].as_str().ok_or(BAD)?.trim_matches(' ');
    let max = maximum(&v["scoreMaximum"])?;
    let resource = optional_text(v, "resourceId")?;
    let tag = optional_text(v, "tag")?;
    let start = optional_date(v, "startDateTime")?;
    let end = optional_date(v, "endDateTime")?;
    let link = optional_id(v, "resourceLinkId")?;
    if !(1..=300).contains(&label.chars().count()) || matches!((start,end),(Some(a),Some(b)) if a>b)
    {
        return Err(BAD);
    }
    if let Some(key) = link.as_deref().filter(|l| *l != deployment) {
        sqlx::query("select id from private.lw_links where id=$1::text::uuid for share")
            .bind(key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(MISSING)?;
    }
    let stmt = if let Some(row) = prior {
        if v.get("resourceLinkId").is_some()
            && row.try_get::<Option<&str>, _>("resource_link_id")? != link.as_deref()
        {
            return Err(BAD);
        }
        sqlx::query("update private.lw_edit_items set label=$1,score_maximum=$2::text::numeric,resource_id=$3,tag=$4,starts_at=$5::text::timestamptz,ends_at=$6::text::timestamptz
 where archived_at is null returning id::text,label,score_maximum::text,resource_link_id::text,resource_id,tag,starts_at::text,ends_at::text")
    } else {
        sqlx::query("insert into private.lw_new_items(label,score_maximum,resource_id,tag,starts_at,ends_at,registration_id,resource_link_id)
 values($1,$2::text::numeric,$3,$4,$5::text::timestamptz,$6::text::timestamptz,$7::text::uuid,$8::text::uuid)
 returning id::text,label,score_maximum::text,resource_link_id::text,resource_id,tag,starts_at::text,ends_at::text")
    };
    let stmt = stmt
        .bind(label)
        .bind(max.to_string())
        .bind(resource)
        .bind(tag)
        .bind(start.map(utc))
        .bind(end.map(utc));
    let stmt = if prior.is_some() {
        stmt
    } else {
        stmt.bind(deployment).bind(link)
    };
    item(&stmt.fetch_optional(db).await?.ok_or(MISSING)?)
}
async fn results(db: &mut PgConnection, max: f64, v: &Value) -> Result<Value> {
    let (after, n) = page(v)?;
    let rows=sqlx::query("select g.subject_id::text,g.score_ratio::text,g.comment from private.lw_results g
 join private.lw_subjects s using(registration_id,subject_id) where exists(select from private.lw_learners l where l.user_id=s.user_id)
 and (g.score_ratio is not null or g.comment is not null) and ($1::text is null or g.subject_id=$1::text::uuid)
 and ($2::text is null or g.subject_id>$2::text::uuid) order by g.subject_id limit $3")
        .bind(optional_id(v,"user_id")?).bind(after).bind(n).fetch_all(db).await?;
    let mut records = vec![];
    for r in rows {
        let ratio = r
            .try_get::<Option<&str>, _>("score_ratio")?
            .map(str::parse::<f64>)
            .transpose()
            .map_err(|_| INVALID)?;
        records.push(strip(json!({"userId":text(&r,"subject_id")?,"resultScore":ratio.map(|r|r*max),"resultMaximum":max,
            "comment":r.try_get::<Option<&str>,_>("comment")?}))?);
    }
    Ok(Value::Array(records))
}
async fn score(
    db: &mut PgConnection,
    deployment: &str,
    key: &str,
    v: &Value,
    now: jiff::Timestamp,
) -> Result<Value> {
    let subject = id(v["userId"].as_str().ok_or(BAD)?)?;
    let at = ags_timestamp(v["timestamp"].as_str().ok_or(BAD)?)?;
    let activity = v["activityProgress"].as_str().ok_or(BAD)?;
    let grading = v["gradingProgress"].as_str().ok_or(BAD)?;
    let comment = string(v, "comment")?;
    if at.as_microsecond() - now.as_microsecond() > 300_000_000
        || !matches!(
            activity,
            "Initialized" | "Started" | "InProgress" | "Submitted" | "Completed"
        )
        || !matches!(
            grading,
            "FullyGraded" | "Pending" | "PendingManual" | "Failed" | "NotReady"
        )
        || comment.is_some_and(|s| s.chars().count() > 2000)
        || !(v["scoreMaximum"].is_number() || v["scoreMaximum"].is_null())
    {
        return Err(BAD);
    }
    let ratio = if v["scoreGiven"].is_null() {
        None
    } else {
        let n = v["scoreGiven"]
            .as_f64()
            .filter(|x| (0.0..=1e12).contains(x))
            .ok_or(BAD)?;
        let d = maximum(&v["scoreMaximum"])?;
        Some(score_ratio(n, d))
    };
    sqlx::query("select set_config('luminovia.lti_subject',$1,true)")
        .bind(&subject)
        .execute(&mut *db)
        .await?;
    for sql in [
        "select subject_id from private.lw_subjects for share",
        "select id from private.lw_learner_profile for share",
        "select user_id from private.lw_learner_role for share",
        "select user_id from private.lw_membership for share",
        "select user_id from private.lw_enrolment for share",
    ] {
        sqlx::query(sql)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(MISSING)?;
    }
    // The line item lock serializes all scores on this column. Late events are
    // acknowledged without overwriting newer results or clearing their comments.
    let previous = sqlx::query(
        "select source_at::text,score_ratio::text from private.lw_scores for no key update",
    )
    .fetch_optional(&mut *db)
    .await?;
    let ratio = if grading == "FullyGraded" {
        ratio
    } else {
        previous
            .as_ref()
            .map(|r| r.try_get::<Option<String>, _>("score_ratio"))
            .transpose()?
            .flatten()
    };
    if let Some(old) = previous {
        if stamp(text(&old, "source_at")?)?.as_microsecond() >= at.as_microsecond() {
            return Ok(Value::Bool(true));
        }
        if sqlx::query("update private.lw_scores set source_at=$1::text::timestamptz,score_ratio=$2::text::numeric,activity_progress=$3,grading_progress=$4,comment=$5
 where source_at<$1::text::timestamptz").bind(utc(at)).bind(ratio).bind(activity).bind(grading).bind(comment).execute(db).await?.rows_affected()!=1{return Err(DENIED)}
    } else {
        sqlx::query("insert into private.lw_scores(registration_id,line_item_id,subject_id,source_at,score_ratio,activity_progress,grading_progress,comment)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4::text::timestamptz,$5::text::numeric,$6,$7,$8)")
        .bind(deployment).bind(key).bind(subject).bind(utc(at)).bind(ratio).bind(activity).bind(grading).bind(comment).execute(db).await?;
    }
    Ok(Value::Bool(true))
}
