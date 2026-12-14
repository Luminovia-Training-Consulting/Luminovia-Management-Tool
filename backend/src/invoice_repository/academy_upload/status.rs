use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Material {
    p_run_id: String,
    p_document_id: String,
    p_version_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Register {
    p_session_id: String,
    p_document_id: String,
    p_version_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Chat {
    p_room_id: String,
    p_document_id: String,
    p_version_id: String,
}
pub(super) async fn material(db: &mut PgConnection, p: Material) -> Result<Value> {
    read(db, &p.p_run_id, &p.p_document_id, &p.p_version_id).await
}
pub(super) async fn register(db: &mut PgConnection, p: Register) -> Result<Value> {
    read(db, &p.p_session_id, &p.p_document_id, &p.p_version_id).await
}
pub(super) async fn chat(db: &mut PgConnection, p: Chat) -> Result<Value> {
    read(db, &p.p_room_id, &p.p_document_id, &p.p_version_id).await
}

async fn read(db: &mut PgConnection, target: &str, document: &str, version: &str) -> Result<Value> {
    select(db, target).await?;
    let doc = id(document)?;
    let key = id(version)?;
    sqlx::query("select set_config('luminovia.academy_upload_doc',$1,true),set_config('luminovia.academy_upload_version',$2,true)").bind(&doc).bind(&key).execute(&mut *db).await?;
    let Some(r)=sqlx::query("select owner_id::text,uploaded_by::text,scope::text,kind::text,room_id::text,job_id::text,original_name,mime_type,size_bytes::bigint,status::text,created_at::text,sha256,internal,purpose,version_status::text,expected_sha256,version_mime from private.academy_upload_status")
 .fetch_optional(db).await? else{return Ok(Value::Null)};
    let purpose: &str = r.try_get("purpose")?;
    let hash: Option<&str> = r.try_get("sha256")?;
    if purpose == "attendance_evidence"
        && (r.try_get::<&str, _>("mime_type")? != PDF
            || r.try_get::<&str, _>("version_mime")? != PDF)
    {
        return Ok(Value::Null);
    }
    if !r.try_get::<bool, _>("internal")?
        && matches!(purpose, "attendance_evidence" | "course_chat")
        && r.try_get::<&str, _>("version_status")? == "clean"
        && (hash.is_none() || hash != r.try_get::<Option<&str>, _>("expected_sha256")?)
    {
        return Ok(Value::Null);
    }
    let mut data = json!({"id":doc,"current_version_id":key,"deleted_at":null,"size_bytes":r.try_get::<i64,_>("size_bytes")?,"created_at":instant(r.try_get("created_at")?)?});
    for field in [
        "owner_id",
        "uploaded_by",
        "scope",
        "kind",
        "room_id",
        "job_id",
        "original_name",
        "mime_type",
        "status",
    ] {
        data[field] = json!(r.try_get::<Option<&str>, _>(field)?);
    }
    Ok(json!({"document":data,"sha256":hash}))
}
