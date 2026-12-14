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

async fn open(db: &mut PgConnection) -> Result<bool> {
    let times:Option<(String,String,Option<i32>,String)>=sqlx::query_as("select starts_at::text,ends_at::text,extra::int,clock_timestamp()::text from private.assessment_timed where required and published_at is null").fetch_optional(db).await?;
    let Some((start, end, extra, at)) = times else {
        return Ok(false);
    };
    let deadline = stamp(&end)?
        .as_microsecond()
        .checked_add(i64::from(extra.unwrap_or_default()) * 60_000_000)
        .ok_or(INVALID)?;
    let at = stamp(&at)?;
    Ok(stamp(&start)? <= at && at.as_microsecond() < deadline)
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
        return open(db).await;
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
    if !eligible(db, &run, assignment.as_deref(), exam).await? {
        return Err(DENIED);
    }
    if exam {
        require(db,"select id from private.assessment_papers where not exists(select from private.upload_exam_submitted) limit 1").await?;
    }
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
