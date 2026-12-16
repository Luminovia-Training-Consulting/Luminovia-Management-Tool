//! Native accounts carry an opaque Auth identity digest in the private plan.
//! No old preview, username, email address or session-supplied target is usable.
use super::*;
use sha2::{Digest, Sha256};

pub(in crate::invoice_repository::deletion_review) async fn precheck() -> Result<()> {
    if !supports("account") {
        return Err(DENIED);
    }
    auth::check().await
}

pub(super) async fn bind(db: &mut PgConnection, id: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.removal_account',$1,true)")
        .bind(uuid(id)?)
        .execute(db)
        .await?;
    Ok(())
}

/// Caller must bind the target first. The view checks the signed-in actor and
/// operation, and only returns a row for this specific ID. Zero rows is denial.
pub(super) async fn creation_digest(db: &mut PgConnection, id: &str) -> Result<Option<String>> {
    let target = uuid(id)?;
    let observed = sqlx::query_scalar::<_, Option<String>>(
        "select identity_created_at::text from private.removal_account_identity
         where current_setting('luminovia.removal_account',true)=$1",
    )
    .bind(&target)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    observed
        .map(|raw| {
            let at = crate::invoice_repository::period::stamp(&raw)?;
            Ok(crate::removal_identity::fingerprint(
                &target,
                at.as_microsecond(),
            ))
        })
        .transpose()
}

pub(in crate::invoice_repository::deletion_review) async fn extend(
    db: &mut PgConnection,
    id: &str,
    cat: &Catalog,
    scope: &Scope,
    snapshot: &mut Value,
) -> Result<()> {
    if !supports("account") {
        return Err(DENIED);
    }
    sqlx::query("select 1 from private.removal_account_mode where enabled")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    bind(db, id).await?;
    // The catalogue omits this one edge because PostgreSQL preserves audit
    // events and only clears attribution. Reject a missing or changed FK.
    sqlx::query(
        "select 1 from pg_constraint k
        join pg_attribute a on a.attrelid=k.conrelid and a.attnum=k.conkey[1]
        join pg_attribute b on b.attrelid=k.confrelid and b.attnum=k.confkey[1]
        where k.conname='audit_events_actor_id_fkey' and k.contype='f' and k.convalidated
        and k.conrelid='public.audit_events'::regclass and k.confrelid='public.profiles'::regclass
        and cardinality(k.conkey)=1 and a.attname='actor_id' and not a.attnotnull
        and b.attname='id' and k.confdeltype='n'",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(CHANGED)?;
    let fingerprint = creation_digest(db, id).await?.ok_or(DENIED)?;
    snapshot["hashes"]["auth.users"] = json!(fingerprint);
    // Do not disable an account if the reviewed nonempty graph includes any
    // unguarded relation. The worker repeats its own privilege checks.
    let mut required = BTreeSet::new();
    for entry in snapshot["scope"].as_array().ok_or(INVALID)? {
        let table = entry["table"].as_str().ok_or(INVALID)?;
        catalog::table(table)?;
        if snapshot["counts"][table].as_u64().ok_or(INVALID)? > 0 {
            required.insert(table.to_owned());
        }
    }
    let installed = checked(
        sqlx::query_scalar::<_, String>(
            "select relation from private.removal_account_inventory limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?
    .into_iter()
    .collect::<BTreeSet<_>>();
    let uncovered = uncovered_auth_references(db, id, Some((cat, scope))).await?;
    if uncovered > 0 {
        snapshot["blockers"].as_array_mut().ok_or(INVALID)?.push(
            json!({"code":"referenced","kind":"protected_auth_references","count":uncovered}),
        );
    }
    let unsupported = required.difference(&installed).count();
    if unsupported != 0 {
        snapshot["blockers"].as_array_mut().ok_or(INVALID)?.push(
            json!({"code":"referenced","kind":"unsupported_account_dependencies","count":unsupported}),
        );
    }
    if snapshot.to_string().len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    Ok(())
}

fn valid(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub(super) fn reviewed(snapshot: &Value) -> Result<()> {
    if !snapshot["hashes"]["auth.users"].as_str().is_some_and(valid) {
        return Err(CHANGED);
    }
    Ok(())
}

// Confirmation can only turn active off. Accept a pre-existing inactive
// profile as-is, otherwise restore that one bit for the digest comparison.
// Even a single other changed field must still invalidate the whole plan.
pub(super) async fn reconcile(
    db: &mut PgConnection,
    id: &str,
    now: &mut Value,
    expected: &Value,
) -> Result<()> {
    use super::super::snapshot::digest;
    let original = sqlx::query_scalar::<_, String>(
        "select to_jsonb(p)::text
         from public.profiles p where p.id=$1::text::uuid and p.id<>auth.uid() and not p.active",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(CHANGED)?;
    if now["hashes"]["public.profiles"] != expected["hashes"]["public.profiles"] {
        now["hashes"]["public.profiles"] =
            json!(digest(markers::original_profile(&original)?.as_bytes()));
    }
    Ok(())
}

// Only compare primary keys of rows from the freshly recomputed scope.
// Reading a constraint's relation never gives it membership in the scope.
async fn uncovered_auth_references(
    db: &mut PgConnection,
    id: &str,
    review: Option<(&Catalog, &Scope)>,
) -> Result<usize> {
    let mut constraints = checked(
        sqlx::query_as::<_, (i64, String)>(
            "select k.oid::bigint,k.conrelid::regclass::text from pg_constraint k
         where k.contype='f' and k.confrelid='auth.users'::regclass
         and k.connamespace in ('public'::regnamespace,'private'::regnamespace) limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?
    .into_iter()
    .collect::<BTreeMap<_, _>>();
    if !constraints.values().any(|t| t == "public.profiles") {
        return Err(CHANGED);
    }
    let rows = checked(
        sqlx::query_as::<_, (i64, Option<String>)>(
            "select constraint_id,key_hash from private.removal_account_references
         where target=$1::text::uuid limit 50001",
        )
        .bind(id)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let mut observed = BTreeMap::<i64, Vec<String>>::new();
    for (constraint, hash) in rows {
        let seen = observed.entry(constraint).or_default();
        if let Some(hash) = hash {
            seen.push(hash);
        }
    }
    let mut unresolved = 0;
    for (constraint, hashes) in observed {
        let table = constraints.remove(&constraint).ok_or(CHANGED)?;
        if hashes.is_empty() {
            continue;
        }
        let Some((cat, predicate)) =
            review.and_then(|(cat, s)| s.selector(&table).map(|p| (cat, p)))
        else {
            unresolved += hashes.len();
            continue;
        };
        catalog::table(&table)?;
        let keys = cat.primary_key(&table)?;
        let sql = format!(
            "select row({keys})::text
             from {table} x where {predicate} limit 50001"
        );
        let reviewed = checked(
            sqlx::query_scalar::<_, String>(AssertSqlSafe(sql))
                .persistent(false)
                .fetch_all(&mut *db)
                .await?,
        )?
        .into_iter()
        .map(|key| format!("{:x}", Sha256::digest(key.as_bytes())))
        .collect::<BTreeSet<_>>();
        unresolved += hashes.iter().filter(|key| !reviewed.contains(*key)).count();
    }
    if !constraints.is_empty() {
        return Err(CHANGED);
    }
    Ok(unresolved)
}

pub(super) async fn check_auth_references(db: &mut PgConnection, id: &str) -> Result<()> {
    if uncovered_auth_references(db, id, None).await? != 0 {
        return Err(CHANGED);
    }
    Ok(())
}
