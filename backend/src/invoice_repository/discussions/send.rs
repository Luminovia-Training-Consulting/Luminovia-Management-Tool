use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Message {
    p_room_id: String,
    p_body: String,
    p_client_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attachment {
    p_room_id: String,
    p_body: String,
    p_client_id: String,
    p_document_id: String,
    p_version_id: String,
}

// Archive and draft imports must acquire the same course and membership
// locks as ordinary participant-course messages.
pub(in crate::invoice_repository) async fn lock_course_poster(
    db: &mut PgConnection,
    room_id: &str,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.discussion_room',$1,true)")
        .bind(id(room_id)?)
        .execute(&mut *db)
        .await?;
    let internal: bool = sqlx::query_scalar("select internal from private.discussion_poster")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !internal {
        require(
            db,
            "select singleton from private.discussion_identity for share",
        )
        .await?;
        actor(db).await?;
    }
    require(
        db,
        "select id from private.discussion_run for no key update",
    )
    .await?;
    company(db, internal).await?;
    sqlx::query("select user_id from private.discussion_learner for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select user_id from private.discussion_enrolment for share")
        .fetch_all(&mut *db)
        .await?;
    require(db, "select id from private.discussion_room for share").await?;
    require(
        db,
        "select room_id from private.discussion_member for share",
    )
    .await
}
pub(super) async fn message(db: &mut PgConnection, p: Message) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    lock_course_poster(db, &room).await?;
    let sent = chat_write::send_message(db, &room, &p.p_body, &id(&p.p_client_id)?, None).await?;
    Ok(Value::String(sent))
}
pub(super) async fn attachment(db: &mut PgConnection, p: Attachment) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let doc = id(&p.p_document_id)?;
    let version = id(&p.p_version_id)?;
    lock_course_poster(db, &room).await?;
    sqlx::query("select set_config('luminovia.discussion_doc',$1,true),set_config('luminovia.discussion_version',$2,true)")
 .bind(&doc).bind(version).execute(&mut *db).await?;
    require(db, "select id from private.discussion_document for share").await?;
    require(db, "select id from private.discussion_version for share").await?;
    let sent =
        chat_write::send_message(db, &room, &p.p_body, &id(&p.p_client_id)?, Some(&doc)).await?;
    Ok(Value::String(sent))
}
