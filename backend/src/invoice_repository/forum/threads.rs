use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Metadata {
    p_thread_id: String,
    p_title: String,
    p_category_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Moderate {
    p_thread_id: String,
    p_locked: Option<bool>,
    p_pinned: Option<bool>,
    p_archived: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Answer {
    p_thread_id: String,
    // Explicit null clears the selected answer. An omitted key must not clear it.
    p_post_id: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Subscribe {
    p_thread_id: String,
    p_subscribed: Option<bool>,
}

pub(super) async fn metadata(db: &mut PgConnection, input: Metadata) -> Result<Value> {
    let thread = id(&input.p_thread_id)?;
    context(db, &thread, "").await?;
    sqlx::query("select id from private.forum_lock_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.forum_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    let state = lock(db).await?;
    if !state.moderator && (!state.owner || state.closed) {
        return Err(DENIED);
    }
    let title = bounded(&input.p_title, 1, 200)?;
    if input.p_expected_version < 1 {
        return Err(BAD);
    }
    let cat = id(&input.p_category_id)?;
    category(db, &cat).await?;
    if state.version != input.p_expected_version {
        return Err(STALE);
    }
    let next = state.version.checked_add(1).ok_or(LIMIT)?;
    let version: i32 = sqlx::query_scalar(
        "update private.forum_edit_metadata set
        title=$1,category_id=$2::text::uuid,metadata_version=$3,updated_at=clock_timestamp()
        where metadata_version=$4 returning metadata_version",
    )
    .bind(title)
    .bind(&cat)
    .bind(next)
    .bind(state.version)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(STALE)?;
    audit(
        db,
        &thread,
        "forum.thread_metadata_updated",
        json!({"version":version,"category_changed":state.category!=cat}),
    )
    .await?;
    Ok(json!(version))
}

pub(super) async fn moderate(db: &mut PgConnection, input: Moderate) -> Result<Value> {
    moderator(db).await?;
    let thread = id(&input.p_thread_id)?;
    context(db, &thread, "").await?;
    let (locked, pinned, archived): (bool, bool, bool) = sqlx::query_as(
        "select locked,pinned,archived from private.forum_moderate_thread for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    let changed = sqlx::query(
        "update private.forum_moderate_thread set
        locked=$1,pinned=$2,archived=$3,updated_at=clock_timestamp()",
    )
    .bind(input.p_locked.unwrap_or(locked))
    .bind(input.p_pinned.unwrap_or(pinned))
    .bind(input.p_archived.unwrap_or(archived))
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(
        db,
        &thread,
        "forum.thread_moderated",
        json!({"locked":input.p_locked,"pinned":input.p_pinned,"archived":input.p_archived}),
    )
    .await?;
    Ok(Value::Null)
}

pub(super) async fn answer(db: &mut PgConnection, input: Answer) -> Result<Value> {
    let thread = id(&input.p_thread_id)?;
    let post = match &input.p_post_id {
        Value::Null => None,
        Value::String(s) => Some(id(s)?),
        _ => return Err(BAD),
    };
    context(db, &thread, post.as_deref().unwrap_or_default()).await?;
    let state = lock(db).await?;
    if !state.owner && !state.moderator {
        return Err(DENIED);
    }
    if let Some(key) = &post {
        let replies: Vec<(String, bool)> = sqlx::query_as(
            "select id::text as post_key,deleted_at is null from private.forum_entries p
        where thread_id=$1::text::uuid order by p.created_at,p.id limit 500",
        )
        .bind(&thread)
        .fetch_all(&mut *db)
        .await?;
        if !replies.iter().skip(1).any(|(s, live)| s == key && *live) {
            return Err(BAD);
        }
    }
    let changed = sqlx::query(
        "update private.forum_select_answer set
        accepted_post_id=$1::text::uuid,updated_at=clock_timestamp()",
    )
    .bind(&post)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(
        db,
        &thread,
        "forum.answer_selected",
        json!({"post_id":post}),
    )
    .await?;
    Ok(Value::Null)
}

pub(super) async fn subscribe(db: &mut PgConnection, input: Subscribe) -> Result<Value> {
    let thread = id(&input.p_thread_id)?;
    context(db, &thread, "").await?;
    readable(db, &thread).await?;
    if input.p_subscribed.ok_or(DENIED)? {
        sqlx::query(
            "insert into private.forum_self_subscription(thread_id,user_id)
        values($1::text::uuid,auth.uid()) on conflict do nothing",
        )
        .bind(thread)
        .execute(db)
        .await?;
    } else {
        sqlx::query(
            "delete from private.forum_self_subscription where thread_id=$1::text::uuid
        and user_id=auth.uid()",
        )
        .bind(thread)
        .execute(db)
        .await?;
    }
    Ok(Value::Null)
}
