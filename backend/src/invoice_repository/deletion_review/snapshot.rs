use super::*;
use md5::{Digest, Md5};
use sea_query::{Expr, ExprTrait, Func, Order, Query};

pub(super) fn digest(data: &[u8]) -> String {
    super::super::request_keys::fingerprint(data)
}

// Existing plans fingerprint the concatenation of the hexadecimal row
// fingerprints. Feed those bytes directly, without allocating a second copy.
pub(super) fn digest_list(rows: &[String]) -> String {
    let mut hash = Md5::new();
    for row in rows {
        hash.update(row.as_bytes());
    }
    super::super::request_keys::hex(hash.finalize().as_slice())
}

/// Only use for sources that already have a stable canonical order.
async fn ordered(db: &mut PgConnection, owner: Option<&str>) -> Result<(usize, String)> {
    let mut select = Query::select();
    if let Some(id) = owner {
        select
            .expr(
                Func::cust("pg_catalog.to_jsonb")
                    .arg(Expr::col("r"))
                    .cast_as("text"),
            )
            .from_as(("public", "chat_rooms"), "r")
            .and_where(Expr::col(("r", "owner_id")).eq(super::super::builder::uuid(id)))
            .order_by(("r", "id"), Order::Asc);
    } else {
        select
            .column("review_hash")
            .from(("private", "deletion_account_audit"))
            .order_by("review_hash", Order::Asc);
    }
    select.limit(50001);
    let (sql, args) = super::super::builder::statement(&select);
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    let mut count = 0;
    let mut hash = Md5::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        if count >= LIMIT {
            return Err(ReadError::TooLarge);
        }
        let value: &str = row.try_get(0)?;
        if owner.is_some() {
            hash.update(digest(value.as_bytes()).as_bytes());
        } else {
            hash.update(value.as_bytes());
        }
        count += 1;
    }
    Ok((
        count,
        super::super::request_keys::hex(hash.finalize().as_slice()),
    ))
}

pub(super) async fn audit(db: &mut PgConnection) -> Result<(usize, String)> {
    ordered(db, None).await
}
pub(super) async fn owned_rooms(db: &mut PgConnection, owner: &str) -> Result<(usize, String)> {
    ordered(db, Some(owner)).await
}

/// Restrict each reference check independently. Labels stay in Rust, and
/// each matching row returns only the index of its check, never row contents.
async fn references(
    db: &mut PgConnection,
    checks: &mut Vec<(String, String)>,
    blockers: &mut Vec<Value>,
) -> Result<()> {
    if checks.is_empty() {
        return Ok(());
    }
    let mut counts = vec![0usize; checks.len()];
    let mut sql = String::new();
    for (index, (_, query)) in checks.iter().enumerate() {
        if index != 0 {
            sql.push_str(" union all ");
        }
        sql.push_str(&format!("select {index}::integer from ({query}) as hits"));
    }
    let mut stream = sqlx::query_scalar::<_, i32>(AssertSqlSafe(sql))
        .persistent(false)
        .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        let n = counts.get_mut(row? as usize).ok_or(INVALID)?;
        *n += 1;
        if *n > LIMIT {
            return Err(ReadError::TooLarge);
        }
    }
    for ((kind, _), count) in checks.drain(..).zip(counts) {
        if count > 0 {
            blockers.push(json!({"code":"referenced","kind":kind,"count":count}));
        }
    }
    Ok(())
}

pub(super) async fn review(db: &mut PgConnection, cat: &Catalog, s: &Scope) -> Result<Value> {
    review_with(db, cat, s, false, false).await
}
pub(super) async fn review_other(db: &mut PgConnection, cat: &Catalog, s: &Scope) -> Result<Value> {
    review_with(db, cat, s, true, false).await
}
pub(super) async fn review_remaining(
    db: &mut PgConnection,
    cat: &Catalog,
    s: &Scope,
) -> Result<Value> {
    review_with(db, cat, s, false, true).await
}
async fn review_with(
    db: &mut PgConnection,
    cat: &Catalog,
    s: &Scope,
    other: bool,
    extra: bool,
) -> Result<Value> {
    let mut counts = json!({});
    let mut hashes = json!({});
    let mut blockers = Vec::new();
    let mut total = 0usize;
    let mut deliveries = 0;
    // Resolve privileges in a single statement, keeping the scope's order.
    let names = s.0.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>();
    for name in &names {
        catalog::table(name)?;
    }
    let privileges=sqlx::query_as::<_,(i64,bool)>(
        "select name::regclass::oid::bigint,has_table_privilege(current_user,name::regclass,'SELECT')
         from unnest($1::text[]) with ordinality as input(name,pos) order by pos"
    ).bind(&names).fetch_all(&mut *db).await?;
    if privileges.len() != names.len() {
        return Err(INVALID);
    }
    for ((t, p), (oid, raw)) in s.0.iter().zip(privileges) {
        let outbox = matches!(
            t.as_str(),
            "private.notification_email_outbox" | "private.notification_push_outbox"
        );
        let state = if outbox {
            "x.state::text"
        } else {
            "null::text"
        };
        let mut digests = Vec::new();
        // Stream long text one row at a time. PostgreSQL's
        // canonical jsonb text preserves numeric scale and original timestamp types.
        // Extra platform relations grant only identifiers and a row digest.
        // Never fetch integration secrets or other protected row contents.
        let keys = extra && remaining::projection(t).is_some();
        let raw = raw && !keys;
        let select = if keys {
            remaining::query(format!("select x.review_hash,{state} from {t} x where {p}"))
        } else if raw {
            format!("select to_jsonb(x)::text,{state} from {t} x where {p}")
        } else if other {
            format!(
                "select x.review_hash,{state} from private.deletion_other_digest_{oid} x where {p}"
            )
        } else {
            format!("select x.review_hash,{state} from private.deletion_digest_{oid} x where {p}")
        };
        {
            let select = format!("{select} limit {}", LIMIT - total + 1);
            let mut rows = sqlx::query(AssertSqlSafe(select))
                .persistent(false)
                .fetch(&mut *db);
            while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
                let row = row?;
                total += 1;
                if total > LIMIT {
                    return Err(ReadError::TooLarge);
                }
                let state: Option<&str> = row.try_get(1)?;
                if matches!(state, Some("leased" | "sending" | "uncertain")) {
                    deliveries += 1;
                }
                let canonical: &str = row.try_get(0)?;
                digests.push(if raw {
                    digest(canonical.as_bytes())
                } else {
                    canonical.to_owned()
                });
            }
        }
        digests.sort_unstable();
        counts[t] = json!(digests.len());
        hashes[t] = json!(digest_list(&digests));
        if digests.is_empty() {
            continue;
        }
        // A retained binding protects the whole version history, even
        // when an older version has no inbound reference of its own.
        let mut checks = Vec::new();
        let retained = match t.as_str() {
            "private.organisation_contract_files" => Some("x.retained_at is not null"),
            "public.document_versions" => Some(
                "exists(select from private.organisation_contract_files f
                 where f.document_id=x.document_id and f.retained_at is not null)",
            ),
            _ => None,
        };
        if let Some(condition) = retained {
            let sql = format!("select 1::int from {t} x where ({p}) and {condition} limit 50001");
            let sql = if extra { remaining::query(sql) } else { sql };
            checks.push(("retained_contract".to_owned(), sql));
        }
        for fk in cat.references(t) {
            catalog::table(&fk.child)?;
            // Only the exact room ownership FK is released by the worker.
            if other && t == "public.profiles" && fk.chat_owner() {
                continue;
            }
            let excluded = s
                .selector(&fk.child)
                .map(|p| {
                    if extra || other {
                        format!(" and ({p}) is not true")
                    } else {
                        format!(" and not ({p})")
                    }
                })
                .unwrap_or_default();
            let sql = format!(
                "select 1::int from {} x where exists(select 1 from {t} y where ({}) and {}){excluded} limit 50001",
                fk.child,
                p.replace("x.", "y."),
                fk.join("y")
            );
            let sql = if extra { remaining::query(sql) } else { sql };
            // Do not multiply a large selector across many foreign keys.
            checks.push((fk.child.clone(), sql));
            if checks.len() >= 12
                || checks.iter().map(|(_, q)| q.len()).sum::<usize>() >= 128 * 1024
            {
                references(db, &mut checks, &mut blockers).await?;
            }
        }
        references(db, &mut checks, &mut blockers).await?;
    }
    if deliveries > 0 {
        blockers.push(
            json!({"code":"referenced","kind":"pending_external_deliveries","count":deliveries}),
        );
    }
    let entries: Vec<_> =
        s.0.iter()
            .map(|(table, predicate)| json!({"table":table,"predicate":predicate}))
            .collect();
    let value = json!({"scope":entries,"counts":counts,"hashes":hashes,"blockers":blockers});
    if value.to_string().len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    Ok(value)
}
