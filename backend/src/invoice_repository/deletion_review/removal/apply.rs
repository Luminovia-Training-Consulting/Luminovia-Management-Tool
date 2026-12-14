use super::*;

// SQL three-valued predicates cannot be used as evidence that a referenced
// row is owned. Even a cascading FK must point into the exact reviewed set.
pub(super) async fn check_references(db: &mut PgConnection, c: &Catalog, s: &Scope) -> Result<()> {
    for (parent, predicate) in &s.0 {
        catalog::table(parent)?;
        for fk in c.references(parent) {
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
    if let Some(pred) = s.selector("public.documents") {
        let sql = format!(
            "update public.documents x set current_version_id=null where ({pred}) and current_version_id is not null"
        );
        sqlx::query(AssertSqlSafe(sql))
            .persistent(false)
            .execute(&mut *db)
            .await?;
    }
    // Freeze exact identities once. Parent links can disappear while processing
    // the reverse-order queue. Never rerun a stored or user-provided selector.
    let mut pending = Vec::new();
    let mut total = 0;
    for (table, predicate) in &s.0 {
        catalog::table(table)?;
        let keys = primary_key(db, table).await?;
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
        let expected = &op.expected.as_ref().ok_or(CHANGED)?["counts"][table];
        if expected.as_u64() != Some(ids.len() as u64) {
            return Err(CHANGED);
        }
        if !ids.is_empty() {
            pending.push((table, keys, ids))
        }
    }
    if !pending
        .iter()
        .any(|(t, _, _)| matches!(t.as_str(), "public.course_runs" | "public.jobs"))
    {
        return Err(CHANGED);
    }
    // A write trigger may have changed a reference when breaking a version
    // cycle. Recheck all dependencies before the first physical deletion.
    check_references(db, &state.catalog, s).await?;
    let mut remaining: Vec<_> = pending.iter().collect();
    while !remaining.is_empty() {
        let n = remaining.len();
        let mut retry = Vec::new();
        for entry in remaining.into_iter().rev() {
            let (table, keys, ids) = entry;
            let sql = format!("delete from {table} x where row({keys})::text=any($1::text[])");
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
    for (table, keys, ids) in pending {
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
    manifest::storage_absent(db, op).await?;
    preflight::permit(db, p).await?;
    let result=sqlx::query("update private.deletion_operations set applied=true where id=$1::text::uuid and actor_id=auth.uid() and not applied and status in ('pending','failed')")
 .bind(p.operation_id()).execute(db).await?;
    if result.rows_affected() != 1 {
        return Err(CHANGED);
    }
    state.tx.commit().await?;
    Ok(())
}
async fn primary_key(db: &mut PgConnection, table: &str) -> Result<String> {
    let keys=sqlx::query_scalar::<_,String>("select a.attname::text from pg_catalog.pg_constraint c
 cross join lateral unnest(c.conkey) with ordinality k(att,n) join pg_catalog.pg_attribute a on a.attrelid=c.conrelid and a.attnum=k.att
 where c.contype='p' and c.conrelid=$1::text::regclass order by k.n")
 .bind(table).fetch_all(db).await?;
    if keys.is_empty()
        || keys.iter().any(|k| {
            k.is_empty()
                || !k
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
    {
        return Err(INVALID);
    }
    Ok(keys
        .iter()
        .map(|k| format!("x.{k}"))
        .collect::<Vec<_>>()
        .join(","))
}
