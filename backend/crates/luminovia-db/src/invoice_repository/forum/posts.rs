use super::*;
pub(super) mod wire_read_dao;
use crate::invoice_repository::write_limits::{Capacity, Rate};
pub use wire_read_dao::{forum_creation_hooks, forum_edit_hooks};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateForumThreadInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    p_category_id: String,
    p_title: String,
    p_content: Value,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AddForumPostInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Add {
    p_thread_id: String,
    p_content: Value,
    p_client_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "EditForumPostInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Edit {
    p_post_id: String,
    p_content: Value,
    p_expected_version: Option<i32>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeleteForumPostInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Delete {
    p_post_id: String,
}

async fn rate(db: &mut PgConnection) -> Result<()> {
    if Rate::ForumPost.reached(db, None).await? {
        return Err(LIMIT);
    }
    Ok(())
}

async fn insert(
    db: &mut PgConnection,
    thread: &str,
    client: Option<&str>,
    doc: &document::Document,
) -> Result<String> {
    let client = client
        .map(str::to_owned)
        .map_or_else(crate::invoice_repository::request_keys::fresh, Ok)?;
    let key = wire_read_dao::insert_post(db, thread, &client, doc).await?;
    Ok(key)
}

pub(super) async fn create(db: &mut PgConnection, input: Create) -> Result<Value> {
    if !wire_read_dao::staff(db).await? {
        return Err(DENIED);
    }
    let title = bounded(&input.p_title, 1, 200)?;
    let cat = id(&input.p_category_id)?;
    category(db, &cat).await?;
    let doc = document::validate(&input.p_content)?;
    author_lock(db).await?;
    rate(db).await?;
    let thread = wire_read_dao::insert_thread(db, &cat, title).await?;
    context(db, &thread, "").await?;
    insert(db, &thread, None, &doc).await?;
    crate::invoice_repository::insert_dao::forum_self_subscription(db, &thread).await?;
    Ok(Value::String(thread))
}

async fn touch(db: &mut PgConnection, action_at: &str) -> Result<()> {
    if wire_read_dao::touch(db, action_at).await? != 1 {
        return Err(STALE);
    }
    Ok(())
}

pub(super) async fn add(db: &mut PgConnection, input: Add) -> Result<Value> {
    let thread = id(&input.p_thread_id)?;
    context(db, &thread, "").await?;
    readable(db, &thread).await?;
    let client = id(&input.p_client_id)?;
    let doc = document::validate(&input.p_content)?;
    author_lock(db).await?;
    // A committed retry remains valid after a thread lock or a post edit.
    let previous: Option<(String, String, String)> =
        crate::invoice_repository::projection_dao::forum_own_posts_for_client_id(&client)
            .record_optional(&mut *db)
            .await?;
    if let Some((key, original, hash)) = previous {
        if original != thread || hash != doc.hash {
            return Err(BAD);
        }
        return Ok(Value::String(key));
    }
    if lock(db).await?.closed {
        return Err(DENIED);
    }
    if Capacity::Thread(&thread).full(db).await? {
        return Err(LIMIT);
    }
    rate(db).await?;
    let action_at = jiff::Timestamp::now().to_string();
    let post = insert(db, &thread, Some(&client), &doc).await?;
    touch(db, &action_at).await?;
    crate::invoice_repository::notification_create::Notice::Reply
        .insert(db, &thread)
        .await?;
    Ok(Value::String(post))
}

async fn target(db: &mut PgConnection, post: &str, delete: bool) -> Result<String> {
    let (thread, own, moderator, deleted) = wire_read_dao::target(db, post).await?.ok_or(DENIED)?;
    if !(own && !deleted || delete && (own || moderator)) {
        return Err(DENIED);
    }
    context(db, &thread, post).await?;
    Ok(thread)
}

struct Revision {
    version: i32,
    content: String,
    deleted: bool,
}
async fn revision(db: &mut PgConnection, moderator: bool) -> Result<Revision> {
    let (own, version, content, deleted) = wire_read_dao::revision(db).await?.ok_or(DENIED)?;
    if !own && !moderator {
        return Err(DENIED);
    }
    Ok(Revision {
        version,
        content,
        deleted,
    })
}
async fn save_revision(db: &mut PgConnection, key: &str, revision: &Revision) -> Result<i32> {
    let next = revision.version.checked_add(1).ok_or(LIMIT)?;
    wire_read_dao::save_revision(db, key, revision.version, &revision.content).await?;
    Ok(next)
}

pub(super) async fn edit(db: &mut PgConnection, input: Edit) -> Result<Value> {
    let post = id(&input.p_post_id)?;
    target(db, &post, false).await?;
    let doc = document::validate(&input.p_content)?;
    author_lock(db).await?;
    if lock(db).await?.closed {
        return Err(DENIED);
    }
    let old = revision(db, false).await?;
    if old.deleted {
        return Err(DENIED);
    }
    if Some(old.version) != input.p_expected_version {
        return Err(STALE);
    }
    let observed = jiff::Timestamp::now();
    if Rate::ForumRevision.reached(db, Some(observed)).await? {
        return Err(LIMIT);
    }
    let action_at = observed.to_string();
    let next = save_revision(db, &post, &old).await?;
    let changes =
        wire_read_dao::edit_post(db, &doc.source, &doc.text, next, old.version, &action_at).await?;
    if changes != 1 {
        return Err(STALE);
    }
    touch(db, &action_at).await?;
    Ok(Value::Null)
}

pub(super) async fn delete(db: &mut PgConnection, input: Delete) -> Result<Value> {
    let post = id(&input.p_post_id)?;
    let thread = target(db, &post, true).await?;
    let state = lock(db).await?;
    if state.closed && !state.moderator {
        return Err(DENIED);
    }
    let old = revision(db, state.moderator).await?;
    if old.deleted {
        return Ok(Value::Null);
    }
    let next = save_revision(db, &post, &old).await?;
    let tombstone = json!({"type":"doc","content":[{"type":"paragraph"}]});
    let changes = wire_read_dao::edit_tombstone(
        db,
        &tombstone.to_string(),
        next,
        old.version,
        &jiff::Timestamp::now().to_string(),
    )
    .await?;
    if changes != 1 {
        return Err(STALE);
    }
    let accepted = state.accepted.filter(|key| key != &post);
    let changes = threads::cleanup(
        db,
        accepted.as_deref(),
        crate::invoice_repository::period::write_time(),
    )
    .await?;
    if changes != 1 {
        return Err(STALE);
    }
    audit(db, &post, "forum.post_deleted", json!({"thread_id":thread})).await?;
    Ok(Value::Null)
}
