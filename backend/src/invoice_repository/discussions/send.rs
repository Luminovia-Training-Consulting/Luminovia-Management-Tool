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
    local_context!(&mut *db, "discussion_room" => id(room_id)?).await?;
    let internal: bool = sqlx::query_scalar("select internal from private.discussion_poster")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !internal {
        require(
            db,
            crate::invoice_repository::row_dao::discussion_identity(),
        )
        .await?;
        actor(db).await?;
    }
    require(
        db,
        crate::invoice_repository::row_dao::discussion_run_no_key_update(),
    )
    .await?;
    company(db, internal).await?;
    crate::invoice_repository::row_dao::discussion_learner()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::discussion_enrolment()
        .drain(&mut *db)
        .await?;
    require(db, crate::invoice_repository::row_dao::discussion_room()).await?;
    require(db, crate::invoice_repository::row_dao::discussion_member()).await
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
    local_context!(&mut *db,
        "discussion_doc" => &doc,
        "discussion_version" => version,
    )
    .await?;
    require(
        db,
        crate::invoice_repository::row_dao::discussion_document(),
    )
    .await?;
    require(db, crate::invoice_repository::row_dao::discussion_version()).await?;
    let sent =
        chat_write::send_message(db, &room, &p.p_body, &id(&p.p_client_id)?, Some(&doc)).await?;
    Ok(Value::String(sent))
}
