use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Material {
    p_run_id: String,
    p_name: String,
    p_mime: String,
    p_size: i64,
    p_client_id: String,
    p_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Chat {
    p_room_id: String,
    p_name: String,
    p_mime: String,
    p_size: i64,
    p_client_id: String,
    p_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exam {
    p_run_id: String,
    p_name: String,
    p_size: i64,
    p_client_id: String,
    p_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Register {
    p_session_id: String,
    p_name: String,
    p_size: i64,
    p_client_id: String,
    p_sha256: String,
}

struct Upload {
    target: String,
    name: String,
    mime: String,
    size: i64,
    client: String,
    digest: String,
    purpose: &'static str,
}
pub(super) async fn material(db: &mut PgConnection, p: Material) -> Result<Value> {
    reserve(
        db,
        Upload {
            target: p.p_run_id,
            name: p.p_name,
            mime: p.p_mime,
            size: p.p_size,
            client: p.p_client_id,
            digest: p.p_sha256,
            purpose: "material",
        },
    )
    .await
}
pub(super) async fn chat(db: &mut PgConnection, p: Chat) -> Result<Value> {
    reserve(
        db,
        Upload {
            target: p.p_room_id,
            name: p.p_name,
            mime: p.p_mime,
            size: p.p_size,
            client: p.p_client_id,
            digest: p.p_sha256,
            purpose: "course_chat",
        },
    )
    .await
}
impl Exam {
    fn upload(self, purpose: &'static str) -> Upload {
        Upload {
            target: self.p_run_id,
            name: self.p_name,
            mime: PDF.into(),
            size: self.p_size,
            client: self.p_client_id,
            digest: self.p_sha256,
            purpose,
        }
    }
}
pub(super) async fn paper(db: &mut PgConnection, p: Exam) -> Result<Value> {
    reserve(db, p.upload("student_exam")).await
}
pub(super) async fn key(db: &mut PgConnection, p: Exam) -> Result<Value> {
    reserve(db, p.upload("exam_staff")).await
}
pub(super) async fn register(db: &mut PgConnection, p: Register) -> Result<Value> {
    reserve(
        db,
        Upload {
            target: p.p_session_id,
            name: p.p_name,
            mime: PDF.into(),
            size: p.p_size,
            client: p.p_client_id,
            digest: p.p_sha256,
            purpose: "attendance_evidence",
        },
    )
    .await
}
mod dao;

struct Scope {
    run: String,
    release: String,
    room: Option<String>,
    session: Option<String>,
}
async fn lock(db: &mut PgConnection, u: &Upload) -> Result<Scope> {
    select(db, &u.target).await?;
    actor(db).await?;
    dao::lock(db, dao::Gate::Course).await?;
    dao::lock(db, dao::Gate::Company).await?;
    if u.purpose == "course_chat" {
        dao::lock(db, dao::Gate::Participant).await?;
        dao::lock(db, dao::Gate::Enrolment).await?;
        dao::lock(db, dao::Gate::Room).await?;
        dao::lock(db, dao::Gate::Member).await?;
    } else {
        dao::lock(db, dao::Gate::Client).await?;
        if u.purpose == "attendance_evidence" {
            dao::lock(db, dao::Gate::Session).await?;
        }
    }
    dao::scope(db, u.purpose).await
}

async fn retry(db: &mut PgConnection, u: &Upload, scope: &Scope) -> Result<Option<Value>> {
    let Some(r) = dao::prior(db).await? else {
        return Ok(None);
    };
    let field = |k: &str| r.try_get::<Option<&str>, _>(k);
    if field("run_id")? != Some(scope.run.as_str())
        || field("release_commit")? != Some(scope.release.as_str())
        || field("expected_sha256")? != Some(u.digest.as_str())
        || field("purpose")? != Some(u.purpose)
        || field("session_id")? != scope.session.as_deref()
        || field("room_id")? != scope.room.as_deref()
    {
        return Err(STALE);
    }
    let chat = scope.room.is_some();
    if !r.try_get::<bool, _>("available")?
        || chat
            && (!r.try_get::<bool, _>("message_only")?
                || !r.try_get::<bool, _>("current_version")?
                || field("status")? == Some("clean") && field("sha256")? != Some(u.digest.as_str()))
    {
        return Err(DENIED);
    }
    if r.try_get::<i32, _>("version")? != 1
        || field("original_name")? != Some(u.name.as_str())
        || field("mime_type")? != Some(u.mime.as_str())
        || r.try_get::<i64, _>("size_bytes")? != u.size
        || field("document_room")? != scope.room.as_deref()
        || field("kind")? != Some(if chat { "chat" } else { "material" })
        || field("scope")? != Some(if chat { "room" } else { "personal" })
    {
        return Err(BAD);
    }
    Ok(Some(
        json!({"document_id":field("document_id")?.ok_or(INVALID)?,"version_id":field("version_id")?.ok_or(INVALID)?,"object_path":field("object_path")?.ok_or(DENIED)?,"status":field("status")?.ok_or(INVALID)?}),
    ))
}

async fn reserve(db: &mut PgConnection, mut u: Upload) -> Result<Value> {
    if matches!(
        u.purpose,
        "student_exam" | "exam_staff" | "attendance_evidence"
    ) && !u.name.to_ascii_lowercase().ends_with(".pdf")
    {
        return Err(BAD);
    }
    let scope = lock(db, &u).await?;
    if !(1..=10485760).contains(&u.size)
        || u.digest.len() != 64
        || !u
            .digest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(BAD);
    }
    u.client = id(&u.client)?;
    local_context!(&mut *db, "academy_upload_client" => &u.client).await?;
    crate::invoice_repository::context_dao::Lock::key("documents-global-quota")
        .acquire(&mut *db)
        .await?;
    crate::invoice_repository::context_dao::Lock::actor("documents:", "")
        .acquire(&mut *db)
        .await?;
    if let Some(result) = retry(db, &u, &scope).await? {
        return Ok(result);
    }
    let result = reservations::allocate_academy_document(
        db,
        &u.name,
        &u.mime,
        u.size,
        scope.room.as_deref(),
        &u.client,
    )
    .await?;
    let version = result["version_id"].as_str().ok_or(INVALID)?;
    dao::intake(db, version, scope, u).await?;
    Ok(result)
}
