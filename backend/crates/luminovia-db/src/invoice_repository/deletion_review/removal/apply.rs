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
    scope_dao::check_references(db, c, s, account).await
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
    local_context!(&mut *db,
        "private.deletion_operation" => @fixed: &op.result.operation_id,
        "private.deletion_permit" => @fixed: p.permit(),
    )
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
        let ids = scope_dao::capture(db, &state.catalog, table, predicate).await?;
        total += ids.len();
        if total > LIMIT {
            return Err(ReadError::TooLarge);
        }
        if expected != ids.len() as u64 {
            return Err(CHANGED);
        }
        if !ids.is_empty() {
            pending.push((
                table,
                apply_dao::Target::new(
                    &state.catalog,
                    table,
                    views.remove(table).ok_or(DENIED)?,
                    ids,
                )?,
            ))
        }
    }
    let target = root(&op.result.kind)?;
    if !pending.iter().any(|(t, _)| t.as_str() == target) {
        return Err(CHANGED);
    }
    for (table, target) in &pending {
        if table.as_str() == "public.documents" {
            bind_keys(db, target.keys()).await?;
            target.unlink(db).await?;
        }
    }
    // A write trigger may have changed a reference when breaking a version
    // cycle. Recheck all dependencies before the first physical deletion.
    scope_dao::check_references(db, &state.catalog, s, false).await?;
    let cleanup = cleanup::Cleanup::begin(db, s, op, p).await?;
    let mut remaining: Vec<_> = pending.iter().collect();
    while !remaining.is_empty() {
        let n = remaining.len();
        let mut retry = Vec::new();
        for entry in remaining.into_iter().rev() {
            let (_, target) = entry;
            bind_keys(db, target.keys()).await?;
            if !target.remove(db).await? {
                retry.push(entry);
            }
        }
        if retry.len() == n {
            return Err(CHANGED);
        }
        remaining = retry;
    }
    cleanup.finish(db).await?;
    for (_, target) in pending {
        target.ensure_absent(db).await?;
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
    let result = dao::mark_applied(db, p.operation_id()).await?;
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
    local_context!(db,
        "private.removal_keys" => @fixed: encoded,
    )
    .await?;
    Ok(())
}
