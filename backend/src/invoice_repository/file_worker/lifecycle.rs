use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    p_document_id: String,
    p_version_id: String,
}

#[derive(Deserialize)]
pub(super) struct LeaseTarget {
    p_document_id: String,
    p_version_id: String,
    p_lease_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lease {
    p_lease_id: String,
}

#[derive(Clone, Copy)]
pub(super) enum Scan<'a> {
    Start,
    Clean(&'a str, &'a str),
    Error,
    Rejected(&'a str, &'a str),
}

async fn target(
    db: &mut PgConnection,
    document: &str,
    version: &str,
    scan: Option<(&str, &str)>,
) -> Result<()> {
    let (lease, verdict) = match scan {
        Some((lease, verdict)) => (id(lease)?, verdict),
        None => (String::new(), ""),
    };
    sqlx::query(
        "select set_config('luminovia.file_worker_document',$1,true),
                set_config('luminovia.file_worker_version',$2,true),
                set_config('luminovia.file_worker_lease',$3,true),
                set_config('luminovia.file_worker_verdict',$4,true)",
    )
    .bind(id(document)?)
    .bind(id(version)?)
    .bind(lease)
    .bind(verdict)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn begin(db: &mut PgConnection, input: Target) -> Result<Value> {
    target(db, &input.p_document_id, &input.p_version_id, None).await?;
    sqlx::query("select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
        .bind(DELETION_LOCK)
        .execute(&mut *db)
        .await?;
    let document: Option<String> =
        sqlx::query_scalar("select id::text from private.file_worker_begin_document for share")
            .fetch_optional(&mut *db)
            .await?;
    let document = document.ok_or(STATE)?;
    // The global deletion lock and the document lock were acquired in
    // earlier statements. Observe both guards together after those locks.
    let guards: Option<(bool, bool, Option<String>)> = sqlx::query_as(
        "select f.operation_fence,f.storage_fence,l.id::text
         from private.file_worker_fence_facts f
         left join private.file_worker_lease l on l.document_id=f.document_id
         where f.document_id=$1::text::uuid limit 1",
    )
    .bind(&document)
    .fetch_optional(&mut *db)
    .await?;
    if !matches!(guards, Some((false, false, None))) {
        return Err(STATE);
    }
    let lease: String = sqlx::query_scalar(
        "insert into private.file_worker_lease(document_id,version_id)
        values($1::text::uuid,$2::text::uuid) returning id::text",
    )
    .bind(document)
    .bind(id(&input.p_version_id)?)
    .fetch_one(db)
    .await?;
    Ok(json!(lease))
}

pub(super) async fn end(db: &mut PgConnection, input: Lease) -> Result<Value> {
    context(db, "luminovia.file_worker_lease", &id(&input.p_lease_id)?).await?;
    sqlx::query("delete from private.file_worker_lease")
        .execute(db)
        .await?;
    Ok(Value::Null)
}

pub(super) async fn scan(
    db: &mut PgConnection,
    input: LeaseTarget,
    operation: Scan<'_>,
    edition: &str,
    licensed_active: bool,
) -> Result<Value> {
    let (state, hash, scanner, audit) = match operation {
        Scan::Start => ("scanning", None, None, None),
        Scan::Error => ("scan_error", None, None, None),
        Scan::Rejected(hash, scanner) | Scan::Clean(hash, scanner) => {
            let (state, verdict) = match operation {
                Scan::Clean(..) => ("clean", Verdict::Clean),
                _ => ("rejected", Verdict::Rejected),
            };
            if !digest(hash) {
                return Err(BAD);
            }
            let action = verdict.audit(scanner, edition).ok_or(BAD)?;
            (state, Some(hash), Some(scanner), Some(action))
        }
    };
    target(
        db,
        &input.p_document_id,
        &input.p_version_id,
        Some((&input.p_lease_id, state)),
    )
    .await?;
    let origin=sqlx::query("select document_id::text,uploader_id::text,kind,academy_intake,course_submission,
        portfolio_sha,scorm_sha,h5p_sha,expense_sha,package_withdrawn from private.file_worker_origin")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let document: &str = origin.try_get("document_id")?;
    let kind: &str = origin.try_get("kind")?;
    if let Scan::Clean(hash, _) = operation {
        let portfolio: Option<&str> = origin.try_get("portfolio_sha")?;
        let scorm: Option<&str> = origin.try_get("scorm_sha")?;
        let h5p: Option<&str> = origin.try_get("h5p_sha")?;
        let expense: Option<&str> = origin.try_get("expense_sha")?;
        if [portfolio, scorm, h5p, expense]
            .into_iter()
            .flatten()
            .any(|expected| expected != hash)
            || origin.try_get::<bool, _>("package_withdrawn")?
        {
            return Err(BAD);
        }
        if edition != "internal"
            && [portfolio, scorm, h5p]
                .into_iter()
                .any(|item| item.is_some())
        {
            present(
                db,
                "select singleton from private.file_worker_lock_installation for share",
            )
            .await?;
            let current = licence::load(db).await?;
            if !licensed_active || !current.active || current.edition != edition {
                return Err(DENIED);
            }
        }
        if kind == "organisation_contract" {
            contract(db, hash, edition).await?;
        }
    }
    present(db, "select id from private.file_worker_profile for share").await?;
    present(db, "select id from private.file_worker_lease for share").await?;
    let document_state: Option<String> =
        sqlx::query_scalar("select status from private.file_worker_scan_document for update")
            .fetch_optional(&mut *db)
            .await?;
    let document_state = document_state.ok_or(STALE)?;
    if fenced(db, document).await? {
        return Err(STALE);
    }
    if origin.try_get::<bool, _>("academy_intake")?
        || origin.try_get::<bool, _>("course_submission")?
        || (kind == "invoice" && matches!(operation, Scan::Clean(..)))
    {
        return Err(DENIED);
    }
    let version = sqlx::query(
        "select status,sha256,scanner_version from private.file_worker_scan_version for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let version_state: &str = version.try_get("status")?;
    let prior_hash: Option<&str> = version.try_get("sha256")?;
    let prior_scanner: Option<&str> = version.try_get("scanner_version")?;
    let valid = match operation {
        Scan::Start => [document_state.as_str(), version_state]
            .into_iter()
            .all(|old| matches!(old, "quarantined" | "scanning" | "scan_error")),
        Scan::Clean(..)
            if document_state == "clean"
                && version_state == "clean"
                && prior_hash == hash
                && prior_scanner.is_some() =>
        {
            return Ok(Value::Null);
        }
        Scan::Error | Scan::Rejected(..)
            if document_state == state
                && version_state == state
                && prior_hash == hash
                && prior_scanner == scanner =>
        {
            return Ok(Value::Null);
        }
        _ => document_state == "scanning" && version_state == "scanning",
    };
    if !valid {
        return Err(STATE);
    }
    // Exact scan retries returned above. An organisation contract protects
    // the entire history. Commercial records freeze only the linked version
    // and permit a retry that leaves every field unchanged.
    let (retained, linked): (bool, bool) =
        sqlx::query_as("select retained,linked from private.file_worker_version_guards")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if retained {
        return Err(STALE);
    }
    let changed = version_state != state
        || (!matches!(operation, Scan::Start) && (prior_hash != hash || prior_scanner != scanner));
    if linked && changed {
        return Err(BAD);
    }
    let updated = if matches!(operation, Scan::Start) {
        sqlx::query("update private.file_worker_scan_version set status=$1")
            .bind(state)
            .execute(&mut *db)
            .await?
    } else {
        sqlx::query(crate::admin_activity::FILE)
            .bind(state)
            .bind(hash)
            .bind(scanner)
            .execute(&mut *db)
            .await?
    };
    if updated.rows_affected() != 1 {
        return Err(STATE);
    }
    let updated = sqlx::query("update private.file_worker_scan_document set status=$1")
        .bind(state)
        .execute(&mut *db)
        .await?;
    if updated.rows_affected() != 1 {
        return Err(STATE);
    }
    if matches!(operation, Scan::Clean(..)) && kind == "organisation_contract" {
        let result=sqlx::query("update private.file_worker_contract set retained_at=$1::text::timestamptz where retained_at is null")
            .bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
        if result.rows_affected() != 1 {
            return Err(STATE);
        }
    }
    if let Some(action) = audit {
        let user: &str = origin.try_get("uploader_id")?;
        sqlx::query(crate::admin_activity::FILE_SCAN)
            .bind(user)
            .bind(action)
            .bind(document)
            .execute(db)
            .await?;
    }
    Ok(Value::Null)
}

async fn contract(db: &mut PgConnection, hash: &str, edition: &str) -> Result<()> {
    sqlx::query(
        "select pg_catalog.pg_advisory_xact_lock_shared(pg_catalog.hashtextextended($1,0))",
    )
    .bind(DELETION_LOCK)
    .execute(&mut *db)
    .await?;
    let binding = sqlx::query(
        "select expected_sha256,retained_at::text,shared_with_company
        from private.file_worker_contract",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(STALE)?;
    if binding.try_get::<&str, _>("expected_sha256")? != hash {
        return Err(STALE);
    }
    if binding.try_get::<Option<&str>, _>("retained_at")?.is_some() {
        return Ok(());
    }
    present(db, "select id from private.file_worker_profile for share").await?;
    if edition != "internal" {
        return Err(DENIED);
    }
    let roles: Vec<String> = sqlx::query_scalar(
        "select role from private.file_worker_contract_roles order by role for share",
    )
    .fetch_all(&mut *db)
    .await?;
    let client = roles.iter().any(|role| role == "client");
    if binding.try_get::<bool, _>("shared_with_company")? {
        if !client {
            return Err(DENIED);
        }
        present(
            db,
            "select user_id from private.file_worker_contract_membership for share",
        )
        .await?;
    } else {
        if client
            || !roles.iter().any(|role| {
                matches!(
                    role.as_str(),
                    "owner" | "admin" | "management" | "lecturer" | "senior_lecturer"
                )
            })
        {
            return Err(DENIED);
        }
        let permissions: Vec<String> = sqlx::query_scalar(
            "select permission from private.file_worker_contract_permissions
            order by role,permission for share",
        )
        .fetch_all(&mut *db)
        .await?;
        if !["organisations.manage", "contracts.manage"]
            .into_iter()
            .all(|required| permissions.iter().any(|granted| granted == required))
        {
            return Err(DENIED);
        }
    }
    present(
        db,
        "select id from private.file_worker_contract_company for share",
    )
    .await
}
