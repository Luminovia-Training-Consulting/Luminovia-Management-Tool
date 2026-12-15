use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Create {
    p_category_id: String,
    p_title: String,
    p_content: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Add {
    p_thread_id: String,
    p_content: Value,
    p_client_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_post_id: String,
    p_content: Value,
    p_expected_version: Option<i32>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delete {
    p_post_id: String,
}

async fn rate(db: &mut PgConnection) -> Result<()> {
    let nth: Option<String> = sqlx::query_scalar(
        "select p.created_at::text from private.forum_own_posts p order by p.created_at desc offset 19 limit 1")
        .fetch_optional(db).await?;
    if crate::invoice_repository::period::reached(jiff::Timestamp::now(), nth.as_deref(), 60)? {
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
    let key: String =
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_FORUM_NEW_POST)
            .bind(thread)
            .bind(client)
            .bind(&doc.source)
            .bind(&doc.text)
            .bind(&doc.hash)
            .fetch_one(db)
            .await?;
    Ok(key)
}

pub(super) async fn create(db: &mut PgConnection, input: Create) -> Result<Value> {
    sqlx::query("select id from private.forum_actor where staff")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let title = bounded(&input.p_title, 1, 200)?;
    let cat = id(&input.p_category_id)?;
    category(db, &cat).await?;
    let doc = document::validate(&input.p_content)?;
    author_lock(db).await?;
    rate(db).await?;
    let thread: String =
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_FORUM_NEW_THREAD)
            .bind(cat)
            .bind(title)
            .fetch_one(&mut *db)
            .await?;
    context(db, &thread, "").await?;
    insert(db, &thread, None, &doc).await?;
    sqlx::query(
        "insert into private.forum_self_subscription(thread_id,user_id)
        values($1::text::uuid,auth.uid())",
    )
    .bind(&thread)
    .execute(db)
    .await?;
    Ok(Value::String(thread))
}

async fn touch(db: &mut PgConnection, action_at: &str) -> Result<()> {
    let changes =
        sqlx::query("update private.forum_edit_activity set updated_at=$1::text::timestamptz")
            .bind(action_at)
            .execute(db)
            .await?;
    if changes.rows_affected() != 1 {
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
    let previous: Option<(String, String, String)> = sqlx::query_as(
        "select id::text,thread_id::text,request_hash from private.forum_own_posts
        where client_id=$1::text::uuid",
    )
    .bind(&client)
    .fetch_optional(&mut *db)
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
    // Tombstones still consume one of the thread's 500 slots.
    let full = sqlx::query(
        "select 1 from private.forum_entries where thread_id=$1::text::uuid offset 499 limit 1",
    )
    .bind(&thread)
    .fetch_optional(&mut *db)
    .await?
    .is_some();
    if full {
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
    let (thread, own, moderator, deleted): (String, bool, bool, bool) = sqlx::query_as(
        "select p.thread_id::text,p.author_id=a.id,a.moderator,p.deleted_at is not
        null from private.forum_entries p cross join private.forum_actor a where
        p.id=$1::text::uuid",
    )
    .bind(post)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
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
    let (own, version, content, deleted): (bool, i32, String, bool) = sqlx::query_as(
        "select author_id=auth.uid(),version,content::text,deleted_at is not null
        from private.forum_lock_post for update",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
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
    sqlx::query(
        "insert into
        private.forum_new_revision(post_id,version,editor_id,previous_content)
        values($1::text::uuid,$2,auth.uid(),$3::text::jsonb)",
    )
    .bind(key)
    .bind(revision.version)
    .bind(&revision.content)
    .execute(db)
    .await?;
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
    let nth: Option<String> = sqlx::query_scalar(
        "select r.created_at::text from private.forum_own_revisions r order by r.created_at desc offset 19 limit 1")
        .fetch_optional(&mut *db).await?;
    if crate::invoice_repository::period::reached(observed, nth.as_deref(), 60)? {
        return Err(LIMIT);
    }
    let action_at = observed.to_string();
    let next = save_revision(db, &post, &old).await?;
    let changes =
        sqlx::query(crate::invoice_repository::business_activity::UPDATED_FORUM_EDIT_POST)
            .bind(doc.source)
            .bind(doc.text)
            .bind(next)
            .bind(old.version)
            .bind(&action_at)
            .execute(&mut *db)
            .await?;
    if changes.rows_affected() != 1 {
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
    let changes =
        sqlx::query(crate::invoice_repository::business_activity::UPDATED_FORUM_EDIT_TOMBSTONE)
            .bind(tombstone.to_string())
            .bind(next)
            .bind(old.version)
            .bind(jiff::Timestamp::now().to_string())
            .execute(&mut *db)
            .await?;
    if changes.rows_affected() != 1 {
        return Err(STALE);
    }
    let accepted = state.accepted.filter(|key| key != &post);
    let changes = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_FORUM_EDIT_CLEANUP,
    )
    .bind(accepted)
    .bind(crate::invoice_repository::period::write_time())
    .execute(&mut *db)
    .await?;
    if changes.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(db, &post, "forum.post_deleted", json!({"thread_id":thread})).await?;
    Ok(Value::Null)
}
