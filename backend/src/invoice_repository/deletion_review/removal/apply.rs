use super::*;

// SQL three-valued predicates cannot be used as evidence that a referenced
// row is owned. Even a cascading FK must point into the exact reviewed set.
pub(super) async fn check_before_release(
    db: &mut PgConnection,
    c: &Catalog,
    s: &Scope,
    op: &Operation,
) -> Result<()> {
    let account = op.result.kind == "account";
    if account {
        let expected = op.expected.as_ref().ok_or(CHANGED)?;
        if expected["counts"]["public.profiles"].as_u64() != Some(1)
            || expected["counts"]["released_chat_ownership"]
                .as_u64()
                .is_none()
            || !expected["hashes"]["released_chat_ownership"].is_string()
        {
            return Err(CHANGED);
        }
    }
    check_references(db, c, s, account).await
}

async fn check_references(
    db: &mut PgConnection,
    c: &Catalog,
    s: &Scope,
    before_handover: bool,
) -> Result<()> {
    s.preserve_payments(c)?;
    for (parent, predicate) in &s.0 {
        catalog::table(parent)?;
        for fk in c.references(parent) {
            // Only the reviewed account's ownership edge can be released.
            // Every other room reference blocks, even during preflight.
            if before_handover && parent == "public.profiles" && fk.chat_owner() {
                continue;
            }
            catalog::table(&fk.child)?;
            let covered = s.selector(&fk.child).unwrap_or_else(|| "false".into());
            let sql = format!(
                "select 1 from {} x where ({covered}) is not true and exists(select from {parent} y where ({}) and {}) limit 1",
                fk.child,
                predicate.replace("x.", "y."),
                fk.join("y")
            );
            if sqlx::query(AssertSqlSafe(sql))
                .persistent(false)
                .fetch_optional(&mut *db)
                .await?
                .is_some()
            {
                return Err(CHANGED);
            }
        }
    }
    Ok(())
}

pub(super) async fn run(mut state: Verified, p: &Permit<'_>) -> Result<()> {
    let op = &state.operation;
    if op.applied {
        return Ok(());
    }
    if state.uploads > 0 {
        return Err(CHANGED);
    }
    let s = state.scope.as_ref().ok_or(CHANGED)?;
    let db = &mut *state.tx;
    manifest::storage_absent(db, op).await?;
    preflight::permit(db, p).await?;
    if manifest::uploads(db, s).await? != 0 {
        return Err(CHANGED);
    }
    // Never change role or trigger state. Only a separately approved fence may
    // recognise this transaction-local, permit-bound operation identity.
    sqlx::query("select set_config('private.deletion_operation',$1,true),set_config('private.deletion_permit',$2,true)")
        .bind(&op.result.operation_id)
        .bind(p.permit())
        .execute(&mut *db)
        .await?;
    let assignment = assignment::capture(db, op).await?;
    let dependents = dependents::capture(db, op).await?;
    // Freeze exact identities once. Parent links can disappear while processing
    // the reverse-order queue. Never rerun a stored or user-provided selector.
    let mut views = dao::access(db, op, &state.catalog, s).await?;
    let mut pending = Vec::new();
    let mut total = 0;
    for (table, predicate) in &s.0 {
        catalog::table(table)?;
        let expected = op.expected.as_ref().ok_or(CHANGED)?["counts"][table]
            .as_u64()
            .ok_or(CHANGED)?;
        if expected == 0 {
            continue;
        }
        let keys = state.catalog.primary_key(table)?;
        let select =
            format!("select row({keys})::text from {table} x where {predicate} limit 50001");
        let ids = checked(
            sqlx::query_scalar::<_, String>(AssertSqlSafe(select))
                .persistent(false)
                .fetch_all(&mut *db)
                .await?,
        )?;
        total += ids.len();
        if total > LIMIT {
            return Err(ReadError::TooLarge);
        }
        if expected != ids.len() as u64 {
            return Err(CHANGED);
        }
        if !ids.is_empty() {
            pending.push((table, keys, ids, views.remove(table).ok_or(DENIED)?))
        }
    }
    let target = root(&op.result.kind)?;
    if !pending.iter().any(|(t, _, _, _)| t.as_str() == target) {
        return Err(CHANGED);
    }
    for (table, keys, ids, relation) in &pending {
        if table.as_str() == "public.documents" {
            bind_keys(db, ids).await?;
            let sql = format!(
                "update {relation} x set current_version_id=null where row({keys})::text=any($1::text[]) and current_version_id is not null"
            );
            sqlx::query(AssertSqlSafe(sql))
                .persistent(false)
                .bind(ids)
                .execute(&mut *db)
                .await?;
        }
    }
    // A write trigger may have changed a reference when breaking a version
    // cycle. Recheck all dependencies before the first physical deletion.
    check_references(db, &state.catalog, s, false).await?;
    let cleanup = cleanup::Cleanup::begin(db, s, op, p).await?;
    let mut remaining: Vec<_> = pending.iter().collect();
    while !remaining.is_empty() {
        let n = remaining.len();
        let mut retry = Vec::new();
        for entry in remaining.into_iter().rev() {
            let (_, keys, ids, relation) = entry;
            bind_keys(db, ids).await?;
            let sql = format!("delete from {relation} x where row({keys})::text=any($1::text[])");
            sqlx::query("savepoint removal_relation")
                .execute(&mut *db)
                .await?;
            match sqlx::query(AssertSqlSafe(sql))
                .persistent(false)
                .bind(ids)
                .execute(&mut *db)
                .await
            {
                Ok(r) if r.rows_affected() <= ids.len() as u64 => {}
                Ok(_) => return Err(CHANGED),
                Err(e)
                    if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("23503") =>
                {
                    sqlx::query("rollback to savepoint removal_relation")
                        .execute(&mut *db)
                        .await?;
                    retry.push(entry);
                }
                Err(e) => return Err(e.into()),
            }
            sqlx::query("release savepoint removal_relation")
                .execute(&mut *db)
                .await?;
        }
        if retry.len() == n {
            return Err(CHANGED);
        }
        remaining = retry;
    }
    cleanup.finish(db).await?;
    for (table, keys, ids, _) in pending {
        let sql =
            format!("select 1 from {table} x where row({keys})::text=any($1::text[]) limit 1");
        if sqlx::query(AssertSqlSafe(sql))
            .persistent(false)
            .bind(ids)
            .fetch_optional(&mut *db)
            .await?
            .is_some()
        {
            return Err(CHANGED);
        }
    }
    manifest::target_absent(db, op).await?;
    if op.result.kind == "account" {
        account::check_auth_references(db, &op.result.id).await?;
    }
    if let Some(claim) = assignment {
        claim.reconcile(db, op).await?;
    }
    if let Some(retained) = dependents {
        retained.reconcile(db, op).await?;
    }
    manifest::storage_absent(db, op).await?;
    preflight::permit(db, p).await?;
    let result=sqlx::query("update private.removal_operations set applied=true where id=$1::text::uuid and actor_id=auth.uid() and not applied and status in ('pending','failed')")
 .bind(p.operation_id()).execute(db).await?;
    if result.rows_affected() != 1 {
        return Err(CHANGED);
    }
    state.tx.commit().await?;
    Ok(())
}
async fn bind_keys(db: &mut PgConnection, ids: &[String]) -> Result<()> {
    let encoded = serde_json::to_string(ids).map_err(|_| INVALID)?;
    if encoded.len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    sqlx::query("select set_config('private.removal_keys',$1,true)")
        .bind(encoded)
        .execute(db)
        .await?;
    Ok(())
}
