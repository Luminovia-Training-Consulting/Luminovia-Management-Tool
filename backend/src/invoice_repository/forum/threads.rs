use super::*;

mod wire_read_dao;

pub(super) use wire_read_dao::cleanup;
pub use wire_read_dao::{
    answer_signature, forum_cleanup_signature, metadata_activity_hooks, moderation_signature,
};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "EditForumThreadMetadataInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Metadata {
    p_thread_id: String,
    p_title: String,
    p_category_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ModerateForumThreadInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Moderate {
    p_thread_id: String,
    p_locked: Option<bool>,
    p_pinned: Option<bool>,
    p_archived: Option<bool>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcceptForumAnswerInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Answer {
    p_thread_id: String,
    // Explicit null clears the selected answer. An omitted key must not clear it.
    #[cfg_attr(feature = "ts-bindings", ts(type = "string | null"))]
    p_post_id: Value,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SubscribeForumThreadInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Subscribe {
    p_thread_id: String,
    p_subscribed: Option<bool>,
}

pub(super) async fn metadata(db: &mut PgConnection, input: Metadata) -> Result<Value> {
    let thread = id(&input.p_thread_id)?;
    context(db, &thread, "").await?;
    crate::invoice_repository::row_dao::forum_lock_profile()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::forum_lock_roles()
        .drain(&mut *db)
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
    let version = wire_read_dao::update_metadata(
        db,
        title,
        &cat,
        next,
        state.version,
        jiff::Timestamp::now().to_string(),
    )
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
    let (locked, pinned, archived): (bool, bool, bool) =
        crate::invoice_repository::projection_dao::forum_moderate_thread()
            .record_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    let changed = wire_read_dao::moderate(
        db,
        input.p_locked.unwrap_or(locked),
        input.p_pinned.unwrap_or(pinned),
        input.p_archived.unwrap_or(archived),
        crate::invoice_repository::period::write_time(),
    )
    .await?;
    if changed != 1 {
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
        let replies = wire_read_dao::replies(db, &thread).await?;
        if !replies.iter().skip(1).any(|(s, live)| s == key && *live) {
            return Err(BAD);
        }
    }
    let changed = wire_read_dao::answer(
        db,
        post.as_deref(),
        crate::invoice_repository::period::write_time(),
    )
    .await?;
    if changed != 1 {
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
        wire_read_dao::subscribe(db, &thread).await?;
    } else {
        crate::invoice_repository::mutation_dao::delete_forum_self_subscription(db, thread).await?;
    }
    Ok(Value::Null)
}
