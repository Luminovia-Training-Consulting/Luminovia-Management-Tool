//! Draft changes and reviews use a pair of revisions. Lock the run first,
//! then pin the draft and compare both expected versions before writing.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_run_id: String,
    p_action: String,
    p_payload: Value,
}
struct Draft {
    published: i32,
    version: i32,
    review: Option<String>,
    content: Option<String>,
}

fn number(v: &Value, key: &str, min: u64) -> Result<i32> {
    v[key]
        .as_u64()
        .filter(|n| (min..=999999999).contains(n))
        .map(|n| n as i32)
        .ok_or(BAD)
}

async fn current(db: &mut PgConnection, v: &Value, published: i32) -> Result<Draft> {
    let expected = number(v, "published_version", 0)?;
    let version = number(v, "draft_version", 0)?;
    if expected != published {
        return Err(CONFLICT);
    }
    let row: Option<(i32, i32, String)> = sqlx::query_as(
        "select version,base_version,content::text from private.materials_edit_draft for update",
    )
    .fetch_optional(&mut *db)
    .await?;
    let content = match row {
        Some((n, base, text)) if n == version && base == published => Some(text),
        None if version == 0 => None,
        _ => return Err(CONFLICT),
    };
    let review=sqlx::query_scalar("select state from private.materials_edit_reviews where published_version=$1 and draft_version=$2 for update")
 .bind(published).bind(version).fetch_optional(db).await?;
    Ok(Draft {
        published,
        version,
        review,
        content,
    })
}

pub(super) async fn apply(db: &mut PgConnection, p: Change) -> Result<Value> {
    let a = lock(db, &p.p_run_id, false).await?;
    if !a.staff {
        return Err(DENIED);
    }
    let v = &p.p_payload;
    let action = p.p_action.as_str();
    check(
        v.is_object()
            && matches!(
                action,
                "migrate"
                    | "save_draft"
                    | "restore"
                    | "publish"
                    | "request_review"
                    | "approve_review"
                    | "return_review"
                    | "cancel_review"
                    | "schedule_publish"
            ),
    )?;
    let published: i32 = sqlx::query_scalar(
        "select version from private.materials_revisions order by version desc limit 1",
    )
    .fetch_optional(&mut *db)
    .await?
    .unwrap_or(0);
    if action == "migrate" {
        if !a.manager {
            return Err(DENIED);
        }
        migrate(db, &a.run, v, published).await?;
    } else {
        let draft = current(db, v, published).await?;
        match action {
            "save_draft" | "restore" => save(db, &a.run, &draft, v, action == "restore").await?,
            "publish" => publish(db, &a.run, &draft).await?,
            _ => review(db, &a, &draft, action, v).await?,
        }
    }
    studio::read(db, Run { p_run_id: a.run }).await
}

async fn migrate(db: &mut PgConnection, run: &str, v: &Value, published: i32) -> Result<()> {
    let target = number(v, "target_version", 1)?;
    let user = id(str_key(v, "user_id")?)?;
    if target > published {
        return Err(DENIED);
    }
    sqlx::query("select version from private.materials_revisions where version=$1")
        .bind(target)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current:Option<i32>=sqlx::query_scalar("select course_content_version from private.materials_edit_enrolled where user_id=$1::text::uuid for update")
 .bind(&user).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if current == Some(target) {
        return Ok(());
    }
    check(current.is_none_or(|n| n < target))?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_MATERIALS_EDIT_ENROLLED,
    )
    .bind(&user)
    .bind(target)
    .execute(&mut *db)
    .await?;
    audit(
        db,
        run,
        &format!("course.content.participant_migrated:{user}:revision_{target}"),
        json!({}),
    )
    .await
}

async fn save(db: &mut PgConnection, run: &str, d: &Draft, v: &Value, restore: bool) -> Result<()> {
    if matches!(
        d.review.as_deref(),
        Some("requested" | "approved" | "scheduled")
    ) {
        return Err(CONFLICT);
    }
    let text = if restore {
        let source = number(v, "source_version", 1)?;
        sqlx::query_scalar("select content::text from private.materials_revisions where version=$1")
            .bind(source)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?
    } else {
        validate::curriculum(&v["content"])?;
        v["content"].to_string()
    };
    if d.content.is_none() {
        sqlx::query("insert into private.materials_edit_draft(course_run_id,base_version,version,content,updated_by)
 values($1::text::uuid,$2,1,$3::text::jsonb,auth.uid())").bind(run).bind(d.published).bind(text).execute(db).await?;
    } else {
        sqlx::query("update private.materials_edit_draft set base_version=$1,version=$2,content=$3::text::jsonb,updated_by=auth.uid(),updated_at=now() where version=$4 returning version")
 .bind(d.published).bind(d.version+1).bind(text).bind(d.version).fetch_optional(db).await?.ok_or(CONFLICT)?;
    }
    Ok(())
}

async fn publish(db: &mut PgConnection, run: &str, d: &Draft) -> Result<()> {
    let content = d.content.as_ref().ok_or(BAD)?;
    if matches!(
        d.review.as_deref(),
        Some("requested" | "returned" | "scheduled" | "blocked")
    ) {
        return Err(CONFLICT);
    }
    validate::curriculum(&decode(content)?)?;
    let next = d.published.checked_add(1).ok_or(INVALID)?;
    sqlx::query(
        "insert into private.materials_edit_versions(course_run_id,version,content,published_by)
 values($1::text::uuid,$2,$3::text::jsonb,auth.uid())",
    )
    .bind(run)
    .bind(next)
    .bind(content)
    .execute(&mut *db)
    .await?;
    sqlx::query("delete from private.materials_edit_draft where version=$1 returning version")
        .bind(d.version)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(CONFLICT)?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_MATERIALS_EDIT_ENROLLED_2,
    )
    .bind(next)
    .execute(&mut *db)
    .await?;
    audit(db, run, "course.content.published", json!({})).await?;
    if d.review.as_deref() == Some("approved") {
        sqlx::query("update private.materials_edit_reviews set state='published' where published_version=$1 and draft_version=$2 and state='approved'")
 .bind(d.published).bind(d.version).execute(db).await?;
    }
    Ok(())
}

async fn scheduled(db: &mut PgConnection, v: &Value) -> Result<String> {
    let raw = str_key(v, "publish_at")?;
    let body = if let Some(date) = raw.strip_suffix('Z') {
        date
    } else {
        let (date, zone) = raw
            .split_at_checked(raw.len().checked_sub(6).ok_or(BAD)?)
            .ok_or(BAD)?;
        check(zone.starts_with(['+', '-']) && zone.as_bytes().get(3) == Some(&b':'))?;
        date
    };
    check(
        body.as_bytes().get(10) == Some(&b'T')
            && body.as_bytes().get(16) == Some(&b':')
            && (body.len() == 19
                || ((21..=26).contains(&body.len()) && body.as_bytes().get(19) == Some(&b'.'))),
    )?;
    let planned = raw.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
    let now: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(db)
        .await?;
    let delta = planned.as_microsecond() - stamp(&now)?.as_microsecond();
    check((1..=365_i64 * 86400 * 1000000).contains(&delta))?;
    Ok(utc(planned))
}

async fn review(
    db: &mut PgConnection,
    a: &Access,
    d: &Draft,
    action: &str,
    v: &Value,
) -> Result<()> {
    check(d.content.is_some())?;
    let prior = d.review.as_deref();
    if !a.manager
        && (matches!(
            action,
            "approve_review" | "return_review" | "schedule_publish"
        ) || (action == "cancel_review" && matches!(prior, Some("approved" | "scheduled"))))
    {
        return Err(DENIED);
    }
    let state = match (action, prior) {
        ("request_review", None | Some("returned" | "cancelled" | "blocked")) => "requested",
        ("approve_review", Some("requested")) => "approved",
        ("return_review", Some("requested")) => "returned",
        (
            "cancel_review",
            Some("requested" | "approved" | "returned" | "scheduled" | "blocked"),
        ) => "cancelled",
        ("schedule_publish", Some("approved")) => "scheduled",
        _ => return Err(CONFLICT),
    };
    let planned = if state == "scheduled" {
        Some(scheduled(db, v).await?)
    } else {
        None
    };
    let scheduler = planned.as_ref().map(|_| a.actor.as_str());
    if prior.is_none() {
        sqlx::query("insert into private.materials_edit_reviews(run_id,published_version,draft_version,state,publish_at,scheduler_id)
 values($1::text::uuid,$2,$3,$4,$5::text::timestamptz,$6::text::uuid)")
 .bind(&a.run).bind(d.published).bind(d.version).bind(state).bind(&planned).bind(scheduler).execute(&mut *db).await?;
    } else {
        sqlx::query("update private.materials_edit_reviews set state=$3,publish_at=$4::text::timestamptz,scheduler_id=$5::text::uuid
 where published_version=$1 and draft_version=$2 returning state")
 .bind(d.published).bind(d.version).bind(state).bind(&planned).bind(scheduler).fetch_optional(&mut *db).await?.ok_or(CONFLICT)?;
    }
    audit(
        db,
        &a.run,
        &format!("course.content.review_{state}"),
        json!({"published_version":d.published,"draft_version":d.version,"publish_at":planned}),
    )
    .await
}
