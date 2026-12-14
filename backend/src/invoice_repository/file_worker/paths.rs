use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Download {
    p_actor_id: String,
    p_resource_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Learning {
    p_kind: String,
    p_version_id: String,
    p_sha256: String,
    p_run_id: Option<String>,
    p_round_number: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Submission {
    p_run_id: String,
    p_version_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Wiki {
    p_id: String,
    p_version_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SourceDownload {
    p_actor_id: String,
    p_job_id: String,
    p_source_id: String,
}

// Only the authenticated file worker may issue a receipt after hashing the
// PDF. Never expose a browser RPC for manufacturing download records.
pub(super) async fn source_download(db: &mut PgConnection, input: SourceDownload) -> Result<Value> {
    let actor = id(&input.p_actor_id)?;
    let job = id(&input.p_job_id)?;
    let source = id(&input.p_source_id)?;
    sqlx::query(
        "select set_config('luminovia.file_worker_actor',$1,true),
        set_config('luminovia.file_worker_document',$2,true),
        set_config('luminovia.file_worker_attachment',$3,true)",
    )
    .bind(&actor)
    .bind(&job)
    .bind(&source)
    .execute(&mut *db)
    .await?;
    let result = sqlx::query(
        "insert into private.file_worker_source_audit(actor_id,action,resource_id,details)
        values ($1::text::uuid,'job.source_downloaded',$2::text::uuid,$3::text::jsonb)",
    )
    .bind(actor)
    .bind(job)
    .bind(json!({"source_id":source}).to_string())
    .execute(db)
    .await?;
    if result.rows_affected() != 1 {
        return Err(STATE);
    }
    Ok(Value::Bool(true))
}

pub(super) async fn audit(db: &mut PgConnection, input: Download) -> Result<Value> {
    let actor = id(&input.p_actor_id)?;
    let resource = id(&input.p_resource_id)?;
    sqlx::query("select set_config('luminovia.file_worker_actor',$1,true),set_config('luminovia.file_worker_document',$2,true)")
        .bind(&actor).bind(&resource).execute(&mut *db).await?;
    present(db, "select id from private.file_worker_audit_profile").await?;
    let receipt = sqlx::query(
        "insert into private.file_worker_admin_audit(actor_id,action,resource_id)
        values($1::text::uuid,'document.file_downloaded',$2::text::uuid)",
    )
    .bind(actor)
    .bind(resource)
    .execute(db)
    .await?;
    if receipt.rows_affected() != 1 {
        return Err(STATE);
    }
    Ok(Value::Null)
}

pub(super) async fn learning(
    db: &mut PgConnection,
    input: Learning,
    readable: bool,
) -> Result<Value> {
    let run = input.p_run_id.as_deref().map(id).transpose()?;
    let valid = match input.p_kind.as_str() {
        "portfolio_evidence" => run.is_none() && input.p_round_number.is_none(),
        "peer_feedback" => run.is_some() && input.p_round_number.is_some(),
        "h5p_package" | "scorm_package" => run.is_some() && input.p_round_number.is_none(),
        _ => false,
    };
    if !valid || !digest(&input.p_sha256) {
        return Ok(Value::Null);
    }
    let version = id(&input.p_version_id)?;
    if !readable {
        return Ok(Value::Null);
    }
    sqlx::query("select set_config('luminovia.file_worker_version',$1,true),set_config('luminovia.file_worker_kind',$2,true),
        set_config('luminovia.file_worker_hash',$3,true),set_config('luminovia.file_worker_run',$4,true),
        set_config('luminovia.file_worker_round',$5,true)")
        .bind(version).bind(input.p_kind).bind(input.p_sha256).bind(run.unwrap_or_default())
        .bind(input.p_round_number.map(|v|v.to_string()).unwrap_or_default()).execute(&mut *db).await?;
    let row: Option<(String, String, String, bool, bool)> = sqlx::query_as(
        "select object_path,scanner_version,edition,operation_fence,storage_fence
        from private.file_worker_learning_path",
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some((path, scanner, edition, false, false)) = row {
        if format_receipt(&scanner, &edition) || scanner.starts_with("ClamAV ") {
            return Ok(json!(path));
        }
    }
    Ok(Value::Null)
}

pub(super) async fn submission(
    db: &mut PgConnection,
    input: Submission,
    readable: bool,
) -> Result<Value> {
    let version = id(&input.p_version_id)?;
    let run = id(&input.p_run_id)?;
    if !readable {
        return Ok(Value::Null);
    }
    sqlx::query("select set_config('luminovia.file_worker_version',$1,true),set_config('luminovia.file_worker_run',$2,true)")
        .bind(version).bind(run).execute(&mut *db).await?;
    let row: Option<(String, bool, bool)> = sqlx::query_as(
        "select object_path,operation_fence,storage_fence from private.file_worker_submission_path",
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some((path, false, false)) = row {
        return Ok(json!(path));
    }
    Ok(Value::Null)
}

pub(super) async fn wiki(db: &mut PgConnection, input: Wiki) -> Result<Value> {
    sqlx::query("select set_config('luminovia.file_worker_version',$1,true),set_config('luminovia.file_worker_attachment',$2,true)")
        .bind(id(&input.p_version_id)?).bind(id(&input.p_id)?).execute(&mut *db).await?;
    let row: Option<(String, bool, bool)> = sqlx::query_as(
        "select object_path,allocated,academy_evidence from private.file_worker_wiki_path",
    )
    .fetch_optional(db)
    .await?;
    Ok(match row {
        Some((path, false, false)) => json!(path),
        _ => Value::Null,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DocumentDownload {
    p_actor_id: String,
    p_document_id: String,
    p_version_id: String,
    p_sha256: Option<String>,
}

pub(super) async fn document_download(
    db: &mut PgConnection,
    input: DocumentDownload,
) -> Result<Value> {
    let actor = id(&input.p_actor_id)?;
    let document = id(&input.p_document_id)?;
    if input.p_sha256.as_deref().is_some_and(|sha| !digest(sha)) {
        return Err(BAD);
    }
    sqlx::query(
        "select set_config('luminovia.file_worker_actor',$1,true),
        set_config('luminovia.file_worker_document',$2,true),
        set_config('luminovia.file_worker_version',$3,true),
        set_config('luminovia.file_worker_hash',$4,true)",
    )
    .bind(&actor)
    .bind(&document)
    .bind(id(&input.p_version_id)?)
    .bind(input.p_sha256.unwrap_or_default())
    .execute(&mut *db)
    .await?;
    let result = sqlx::query(
        "insert into private.file_worker_file_audit(actor_id,action,resource_id)
        values ($1::text::uuid,'document.downloaded',$2::text::uuid)",
    )
    .bind(actor)
    .bind(document)
    .execute(db)
    .await?;
    if result.rows_affected() != 1 {
        return Err(STATE);
    }
    Ok(Value::Bool(true))
}
