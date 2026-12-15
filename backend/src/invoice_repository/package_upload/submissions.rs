use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Access {
    p_run_id: String,
    p_version_id: String,
    p_record: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct File {
    p_run_id: String,
    p_name: String,
    p_mime: String,
    p_size: i64,
    p_client_id: String,
    p_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    p_assignment_id: String,
    p_run_id: String,
    p_name: String,
    p_mime: String,
    p_size: i64,
    p_client_id: String,
    p_sha256: String,
}

pub(super) async fn assignment(db: &mut PgConnection, p: Assignment) -> Result<Value> {
    let file = File {
        p_run_id: p.p_run_id,
        p_name: p.p_name,
        p_mime: p.p_mime,
        p_size: p.p_size,
        p_client_id: p.p_client_id,
        p_sha256: p.p_sha256,
    };
    reserve(db, file, Some(id(&p.p_assignment_id)?), false).await
}
pub(super) async fn exam(db: &mut PgConnection, p: File) -> Result<Value> {
    reserve(db, p, None, true).await
}
pub(super) async fn ordinary(db: &mut PgConnection, p: File) -> Result<Value> {
    reserve(db, p, None, false).await
}

async fn eligible(
    db: &mut PgConnection,
    run: &str,
    assignment: Option<&str>,
    exam: bool,
) -> Result<bool> {
    if let Some(key) = assignment {
        return coursework::upload_allowed(db, run, key).await;
    }
    if exam {
        return Ok(super::super::assessments::submission_window(db)
            .await?
            .is_some_and(|window| window.contains(&jiff::Timestamp::now())));
    }
    Ok(
        sqlx::query("select id from private.coursework_actor where intake")
            .fetch_optional(db)
            .await?
            .is_some(),
    )
}

async fn reserve(
    db: &mut PgConnection,
    p: File,
    assignment: Option<String>,
    exam: bool,
) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let client = id(&p.p_client_id)?;
    lock(db, &run, &client, true).await?;
    let window = if exam {
        let window = super::super::assessments::submission_window(db)
            .await?
            .ok_or(DENIED)?;
        if !window.contains(&jiff::Timestamp::now())
            || !super::super::exam_papers::Scope::Submission
                .available(db, &run)
                .await?
        {
            return Err(DENIED);
        }
        Some(window)
    } else {
        if !eligible(db, &run, assignment.as_deref(), false).await? {
            return Err(DENIED);
        }
        None
    };
    let revision = if let Some(key) = &assignment {
        Some(sqlx::query_scalar::<_,i32>("select published_version from private.coursework_definitions where id=$1::text::uuid and version=published_version").bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?)
    } else {
        None
    };
    if !(1..=10_485_760).contains(&p.p_size)
        || !valid_sha(&p.p_sha256)
        || p.p_name.contains('\0')
        || p.p_mime.contains('\0')
    {
        return Err(BAD);
    }
    // Match the allocator's lock order. A replay may only return this exact
    // course, purpose, assignment revision and immutable file.
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('documents-global-quota',0))")
        .execute(&mut *db)
        .await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('documents:'||auth.uid()::text,0))")
        .execute(&mut *db)
        .await?;
    // Waiting on allocator locks can carry the request past its deadline.
    if window
        .as_ref()
        .is_some_and(|w| !w.contains(&jiff::Timestamp::now()))
    {
        return Err(DENIED);
    }
    let replay = sqlx::query(
        "select id::text,document_id::text,object_path,status::text,original_name,mime_type,
 size_bytes::bigint,expected_sha256,assignment_id::text,assignment_version::int,is_exam
 from private.upload_retry",
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some(row) = replay {
        if row.try_get::<&str, _>("original_name")? != p.p_name
            || row.try_get::<&str, _>("mime_type")? != p.p_mime
            || row.try_get::<i64, _>("size_bytes")? != p.p_size
            || row.try_get::<Option<&str>, _>("expected_sha256")? != Some(p.p_sha256.as_str())
            || row.try_get::<Option<&str>, _>("assignment_id")? != assignment.as_deref()
            || row.try_get::<Option<i32>, _>("assignment_version")? != revision
            || row.try_get::<Option<bool>, _>("is_exam")? != Some(exam)
        {
            return Err(CONFLICT);
        }
        return Ok(
            json!({"document_id":row.try_get::<&str,_>("document_id")?,"version_id":row.try_get::<&str,_>("id")?,"object_path":row.try_get::<&str,_>("object_path")?,"status":row.try_get::<&str,_>("status")?}),
        );
    }
    let result = reservations::reserve_personal(
        db,
        &p.p_name,
        &p.p_mime,
        p.p_size,
        "participant_submission",
        &client,
    )
    .await?;
    if window.is_some_and(|w| !w.contains(&jiff::Timestamp::now())) {
        return Err(DENIED);
    }
    let version = result["version_id"].as_str().ok_or(INVALID)?;
    context(db, &run, version, &client).await?;
    sqlx::query(crate::invoice_repository::business_activity::CREATED_UPLOAD_NEW_SUBMISSION)
        .bind(version)
        .bind(run)
        .bind(p.p_sha256)
        .bind(exam)
        .bind(assignment)
        .bind(revision)
        .execute(db)
        .await?;
    Ok(result)
}

pub(super) async fn status(db: &mut PgConnection, p: Status) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    context(db, &run, &id(&p.p_version_id)?, "").await?;
    let Some(row) = sqlx::query(
        "select id::text,owner_id::text,uploaded_by::text,scope,kind,room_id::text,job_id::text,
         original_name,mime_type,size_bytes,status,current_version_id::text,created_at::text,
         deleted_at::text,assignment_id::text,is_exam,sha256
         from private.upload_submission_status where id=$1::text::uuid",
    )
    .bind(id(&p.p_document_id)?)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(Value::Null);
    };
    let assignment = row.try_get::<Option<&str>, _>("assignment_id")?;
    if !eligible(db, &run, assignment, row.try_get("is_exam")?).await? {
        return Ok(Value::Null);
    }
    Ok(json!({"document":document(&row)?,"sha256":row.try_get::<Option<&str>,_>("sha256")?}))
}

pub(super) async fn access(db: &mut PgConnection, p: Access) -> Result<Value> {
    let version = id(&p.p_version_id)?;
    context(db, &id(&p.p_run_id)?, &version, "").await?;
    let row=sqlx::query(
        "select version_id::text,name,mime_type,size_bytes,sha256,review from private.upload_download"
    ).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if p.p_record.unwrap_or(false) && row.try_get::<bool, _>("review")? {
        sqlx::query(crate::admin_activity::UPLOAD_REVIEW_AUDIT)
            .bind(version)
            .execute(db)
            .await?;
    }
    Ok(json!({
        "version_id":row.try_get::<&str,_>("version_id")?,
        "name":row.try_get::<&str,_>("name")?,
        "mime_type":row.try_get::<&str,_>("mime_type")?,
        "size_bytes":row.try_get::<i64,_>("size_bytes")?,
        "sha256":row.try_get::<&str,_>("sha256")?
    }))
}
