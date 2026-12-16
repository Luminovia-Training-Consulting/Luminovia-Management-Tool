use super::*;

async fn file(db: &mut PgConnection) -> Result<()> {
    require(
        db,
        crate::invoice_repository::row_dao::filing_document_share(),
    )
    .await?;
    require(db, crate::invoice_repository::row_dao::filing_version()).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Outline {
    p_run_id: String,
    p_version_id: String,
    p_expected_revision: i32,
}
pub(super) async fn outline(db: &mut PgConnection, p: Outline) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let version = id(&p.p_version_id)?;
    target(db, &run, Some(&version), None).await?;
    actor(db).await?;
    crate::invoice_repository::context_dao::Lock::actor("", "")
        .acquire(&mut *db)
        .await?;
    require(db, crate::invoice_repository::row_dao::filing_outline_run()).await?;
    file(db).await?;
    require(db, crate::invoice_repository::row_dao::filing_outline()).await?;
    let previous: Option<(String, i32)> =
        sqlx::query_as("select version_id::text,revision from private.filing_outlines for update")
            .fetch_optional(&mut *db)
            .await?;
    if let Some((old, revision)) = &previous
        && old == &version
    {
        return Ok(json!(revision));
    }
    let current = previous.map_or(0, |(_, n)| n);
    if p.p_expected_revision != current {
        return Err(STALE);
    }
    let next = current.checked_add(1).ok_or(STALE)?;
    let change = if current == 0 {
        sqlx::query("insert into private.filing_outlines(course_run_id,lecturer_id,version_id,revision) values($1::text::uuid,auth.uid(),$2::text::uuid,$3) on conflict do nothing")
 .bind(&run).bind(&version).bind(next).execute(&mut *db).await?
    } else {
        sqlx::query("update private.filing_outlines set version_id=$1::text::uuid,revision=$2,updated_at=$4::text::timestamptz where revision=$3")
 .bind(&version).bind(next).bind(current).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?
    };
    if change.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(
        db,
        "course.teaching_outline_saved",
        &run,
        json!({"version_id":version,"revision":next}),
    )
    .await?;
    Ok(json!(next))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Evidence {
    p_run_id: String,
    p_session_id: String,
    p_version_id: String,
}

async fn lock_course(db: &mut PgConnection) -> Result<bool> {
    let internal: bool = sqlx::query_scalar("select internal from private.filing_course")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !internal {
        require(db, crate::invoice_repository::row_dao::filing_identity()).await?;
        actor(db).await?;
        require(db, crate::invoice_repository::row_dao::filing_roles()).await?;
    }
    require(db, crate::invoice_repository::row_dao::filing_run()).await?;
    if internal {
        require(db, crate::invoice_repository::row_dao::filing_platform()).await?;
    }
    require(db, crate::invoice_repository::row_dao::filing_company()).await?;
    if internal {
        require(db, crate::invoice_repository::row_dao::filing_premium()).await?;
    } else {
        crate::invoice_repository::row_dao::filing_clients()
            .drain(&mut *db)
            .await?;
    }
    require(db, crate::invoice_repository::row_dao::filing_session()).await?;
    if internal {
        // The internal action publishes a share. Serialize against every
        // other document registry before taking the version lock.
        require(
            db,
            crate::invoice_repository::row_dao::filing_document_update(),
        )
        .await?;
        require(db, crate::invoice_repository::row_dao::filing_version()).await?;
    } else {
        file(db).await?;
    }
    require(db, crate::invoice_repository::row_dao::filing_evidence()).await?;
    Ok(internal)
}
async fn share(db: &mut PgConnection, run: &str, version: &str) -> Result<String> {
    let previous: Option<String> =
        sqlx::query_scalar("select id::text from private.filing_resources for update")
            .fetch_optional(&mut *db)
            .await?;
    crate::invoice_repository::course_ownership::sharing(db, run, version).await?;
    let key = if let Some(key) = previous {
        let changed = sqlx::query(
            "update private.filing_resources set removed_at=null where id=$1::text::uuid",
        )
        .bind(&key)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
        key
    } else {
        sqlx::query_scalar(crate::activity_facts_sql::FILE)
            .bind(run)
            .bind(version)
            .fetch_one(&mut *db)
            .await?
    };
    crate::invoice_repository::course_ownership::shared(db).await?;
    Ok(key)
}
pub(super) async fn attach(db: &mut PgConnection, p: Evidence) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let session = id(&p.p_session_id)?;
    let version = id(&p.p_version_id)?;
    target(db, &run, Some(&version), Some(&session)).await?;
    let internal = lock_course(db).await?;
    let resource = if internal {
        Some(share(db, &run, &version).await?)
    } else {
        None
    };
    let added: Option<String> = if let Some(key) = &resource {
        sqlx::query_scalar("insert into private.filing_attach_internal(session_id,resource_id,version_id,attached_by) values($1::text::uuid,$2::text::uuid,$3::text::uuid,auth.uid()) on conflict do nothing returning id::text")
 .bind(&session).bind(key).bind(&version).fetch_optional(&mut *db).await?
    } else {
        sqlx::query_scalar("insert into private.filing_attach_scan(session_id,version_id,attached_by,source) values($1::text::uuid,$2::text::uuid,auth.uid(),'academy_scan') on conflict do nothing returning id::text")
 .bind(&session).bind(&version).fetch_optional(&mut *db).await?
    };
    let evidence: String = if let Some(key) = added {
        audit(
            db,
            "course.attendance_evidence_attached",
            &session,
            json!({"evidence_id":key,"version_id":version}),
        )
        .await?;
        key
    } else {
        sqlx::query_scalar("select id::text from private.filing_attachments")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?
    };
    Ok(json!({"id":evidence,"resource_id":resource,"version_id":version}))
}
