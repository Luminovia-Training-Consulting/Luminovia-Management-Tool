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
struct Scope {
    run: String,
    release: String,
    room: Option<String>,
    session: Option<String>,
}
async fn lock(db: &mut PgConnection, u: &Upload) -> Result<Scope> {
    select(db, &u.target).await?;
    actor(db).await?;
    sqlx::query("select id from private.academy_upload_lock_course for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.academy_upload_lock_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if u.purpose == "course_chat" {
        sqlx::query("select user_id from private.academy_upload_lock_participant for share")
            .execute(&mut *db)
            .await?;
        sqlx::query("select user_id from private.academy_upload_lock_enrolment for share")
            .execute(&mut *db)
            .await?;
        sqlx::query("select id from private.academy_upload_lock_room for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select user_id from private.academy_upload_lock_member for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    } else {
        sqlx::query("select user_id from private.academy_upload_lock_client for share")
            .execute(&mut *db)
            .await?;
        if u.purpose == "attendance_evidence" {
            sqlx::query("select id from private.academy_upload_lock_session for share")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
    }
    let (run,release,room,session):(String,String,Option<String>,Option<String>)=sqlx::query_as("select id::text,installed_release,room_id::text,session_id::text from private.academy_upload_scope where purpose=$1 and not internal").bind(u.purpose).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(Scope {
        run,
        release,
        room,
        session,
    })
}

async fn retry(db: &mut PgConnection, u: &Upload, scope: &Scope) -> Result<Option<Value>> {
    let Some(r)=sqlx::query("select version_id::text,document_id::text,run_id::text,release_commit,expected_sha256,purpose,session_id::text,room_id::text,
 available,version,original_name,mime_type,size_bytes::bigint,object_path,status::text,sha256,document_room::text,kind::text,scope::text,message_only,current_version from private.academy_upload_prior")
 .fetch_optional(db).await? else{return Ok(None)};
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
    sqlx::query("select set_config('luminovia.academy_upload_client',$1,true)")
        .bind(&u.client)
        .execute(&mut *db)
        .await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('documents-global-quota',0))")
        .execute(&mut *db)
        .await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('documents:'||auth.uid()::text,0))")
        .execute(&mut *db)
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
    sqlx::query("insert into private.academy_upload_lock_intake(version_id,run_id,release_commit,expected_sha256,purpose,session_id,room_id)
 values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6::text::uuid,$7::text::uuid)").bind(version).bind(scope.run).bind(scope.release).bind(u.digest).bind(u.purpose).bind(scope.session).bind(scope.room).execute(db).await?;
    Ok(result)
}
