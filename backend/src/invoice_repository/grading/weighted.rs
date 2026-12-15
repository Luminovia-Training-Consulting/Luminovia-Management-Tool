use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_run_id: String,
    p_user_id: Option<String>,
    p_before_revision: Option<i32>,
}

pub(super) async fn policy(db: &mut PgConnection) -> Result<Value> {
    let version = super::super::ordered_rows::number(
        db,
        sqlx::query("select version::int from private.grading_policy"),
    )
    .await?;
    let row = if let Some(version) = version {
        sqlx::query("select version::int,threshold::int,missing_required,separate_reviewer,items::text,categories::text,created_at::text from private.grading_policy where version=$1")
            .bind(version).fetch_optional(&mut *db).await?
    } else {
        None
    };
    let Some(r) = row else { return Ok(Value::Null) };
    Ok(
        json!({"version":int(&r,"version")?,"threshold":int(&r,"threshold")?,"missing_required":text(&r,"missing_required")?,
 "separate_reviewer":flag(&r,"separate_reviewer")?,"items":parse(&text(&r,"items")?)?,"categories":parse(&text(&r,"categories")?)?,"created_at":time(&r,"created_at")?}),
    )
}
pub(super) async fn sources(db: &mut PgConnection) -> Result<Vec<Value>> {
    let mut out: Vec<_> = ["quiz", "exam", "text_exam"]
        .into_iter()
        .map(|key| json!({"key":key,"label":null}))
        .collect();
    let rows: Vec<(String, String)> =
        sqlx::query_as("select id::text,title from private.grading_sources order by title,id")
            .fetch_all(db)
            .await?;
    for (key, label) in rows {
        out.push(json!({"key":key,"label":label}));
    }
    Ok(out)
}
pub(super) async fn exemptions(db: &mut PgConnection, version: i32) -> Result<Value> {
    let mut out = json!({});
    let rows=super::super::ordered_rows::first(db,sqlx::query("select item_key,revision::int,excused,reason from private.grading_exemptions where policy_version=$1 order by item_key,revision desc")
 .bind(version)).await?;
    for r in rows {
        out[text(&r, "item_key")?] = json!({"revision":int(&r,"revision")?,"excused":flag(&r,"excused")?,"reason":text(&r,"reason")?});
    }
    Ok(out)
}
pub(super) async fn draft(db: &mut PgConnection) -> Result<Value> {
    let revision = super::super::ordered_rows::number(
        db,
        sqlx::query("select revision::int from private.grading_reviews"),
    )
    .await?;
    let row = if let Some(revision) = revision {
        sqlx::query("select revision::int,policy_version::int,prior_release::int,fingerprint,reviewed_at::text,own_review,reason from private.grading_reviews where revision=$1")
            .bind(revision).fetch_optional(&mut *db).await?
    } else {
        None
    };
    let Some(r) = row else { return Ok(Value::Null) };
    Ok(
        json!({"revision":int(&r,"revision")?,"policy_version":int(&r,"policy_version")?,"prior_release":int(&r,"prior_release")?,
 "fingerprint":text(&r,"fingerprint")?,"reviewed_at":time(&r,"reviewed_at")?,"own_review":flag(&r,"own_review")?,"reason":text(&r,"reason")?}),
    )
}
pub(super) async fn latest(db: &mut PgConnection) -> Result<i32> {
    Ok(super::super::ordered_rows::latest(
        db,
        sqlx::query("select revision::int from private.grading_releases"),
        "revision",
    )
    .await?
    .map(|r| int(&r, "revision"))
    .transpose()?
    .unwrap_or(0))
}
pub(super) async fn page(db: &mut PgConnection, q: Page) -> Result<Value> {
    let ctx = Context::load(db, &q.p_run_id).await?;
    if q.p_before_revision.is_some_and(|x| x < 1) {
        return Err(BAD);
    }
    let mut target = q.p_user_id.as_deref().map(id).transpose()?;
    if !ctx.staff && target.is_none() {
        target = Some(ctx.actor.clone())
    }
    let mut history = Vec::new();
    let mut next = None;
    let mut release = 0;
    if let Some(person) = &target {
        ctx.subject(db, person).await?;
        release = latest(db).await?;
        let mut rows=sqlx::query("select revision::int,released_at::text,result::text,reason from private.grading_releases
 where ($1::int is null or revision<$1) order by revision desc limit 21").bind(q.p_before_revision).fetch_all(&mut *db).await?;
        if rows.len() > 20 {
            next = Some(int(&rows[19], "revision")?);
            rows.truncate(20)
        }
        for r in rows {
            history.push(json!({"revision":int(&r,"revision")?,"released_at":time(&r,"released_at")?,"result":parse(&text(&r,"result")?)?,"reason":optional(&r,"reason")?}))
        }
    }
    let mut payload = json!({"can_manage":ctx.manage,"policy":null,"sources":[],"preview":null,"fingerprint":null,"review":null,
 "exemptions":{},"latest_release":release,"history":history,"next_before":next});
    if ctx.staff {
        let active = policy(db).await?;
        payload["sources"] = Value::Array(sources(db).await?);
        if target.is_some() && !active.is_null() {
            let version = active["version"].as_i64().ok_or(INVALID)? as i32;
            let exceptions = exemptions(db, version).await?;
            let calculated = snapshot::calculate(db, &active, &exceptions).await?;
            payload["preview"] = calculated.preview;
            payload["fingerprint"] = json!(calculated.fingerprint);
            payload["review"] = draft(db).await?;
            payload["exemptions"] = exceptions;
        }
        payload["policy"] = active;
    }
    Ok(payload)
}
