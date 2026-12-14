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

pub(super) async fn audit(db: &mut PgConnection, input: Download) -> Result<Value> {
    let actor = id(&input.p_actor_id)?;
    let resource = id(&input.p_resource_id)?;
    sqlx::query("select set_config('luminovia.file_worker_actor',$1,true),set_config('luminovia.file_worker_document',$2,true)")
        .bind(&actor).bind(&resource).execute(&mut *db).await?;
    present(db, "select id from private.file_worker_audit_profile").await?;
    sqlx::query(
        "insert into private.file_worker_admin_audit(actor_id,action,resource_id)
        values($1::text::uuid,'document.file_downloaded',$2::text::uuid)",
    )
    .bind(actor)
    .bind(resource)
    .execute(db)
    .await?;
    Ok(Value::Null)
}

pub(super) async fn learning(db: &mut PgConnection, input: Learning) -> Result<Value> {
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
    sqlx::query("select set_config('luminovia.file_worker_version',$1,true),set_config('luminovia.file_worker_kind',$2,true),
        set_config('luminovia.file_worker_hash',$3,true),set_config('luminovia.file_worker_run',$4,true),
        set_config('luminovia.file_worker_round',$5,true)")
        .bind(id(&input.p_version_id)?).bind(input.p_kind).bind(input.p_sha256).bind(run.unwrap_or_default())
        .bind(input.p_round_number.map(|v|v.to_string()).unwrap_or_default()).execute(&mut *db).await?;
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "select document_id::text, object_path,scanner_version,edition
        from private.file_worker_learning_path",
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some((document, path, scanner, edition)) = row {
        if (format_receipt(&scanner, &edition) || scanner.starts_with("ClamAV "))
            && !fenced(db, &document).await?
        {
            return Ok(json!(path));
        }
    }
    Ok(Value::Null)
}

pub(super) async fn submission(db: &mut PgConnection, input: Submission) -> Result<Value> {
    sqlx::query("select set_config('luminovia.file_worker_version',$1,true),set_config('luminovia.file_worker_run',$2,true)")
        .bind(id(&input.p_version_id)?).bind(id(&input.p_run_id)?).execute(&mut *db).await?;
    let row: Option<(String, String)> = sqlx::query_as(
        "select document_id::text,object_path from private.file_worker_submission_path",
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some((document, path)) = row {
        if !fenced(db, &document).await? {
            return Ok(json!(path));
        }
    }
    Ok(Value::Null)
}

pub(super) async fn wiki(db: &mut PgConnection, input: Wiki) -> Result<Value> {
    sqlx::query("select set_config('luminovia.file_worker_version',$1,true),set_config('luminovia.file_worker_attachment',$2,true)")
        .bind(id(&input.p_version_id)?).bind(id(&input.p_id)?).execute(&mut *db).await?;
    let row: Option<(String, String)> =
        sqlx::query_as("select document_id::text,object_path from private.file_worker_wiki_path")
            .fetch_optional(&mut *db)
            .await?;
    if let Some((document, path)) = row {
        let dedicated = file_predicate(
            db,
            "select private.course_document_is_dedicated($1::text::uuid)",
            &document,
        )
        .await?;
        if !dedicated {
            return Ok(json!(path));
        }
    }
    Ok(Value::Null)
}
