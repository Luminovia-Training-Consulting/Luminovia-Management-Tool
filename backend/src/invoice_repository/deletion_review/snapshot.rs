use super::*;

pub(super) fn digest(data: &[u8]) -> String {
    super::super::request_keys::fingerprint(data)
}

/// Plan and execution must hash exactly the same ordered, persisted room bytes.
pub(super) async fn owned_rooms(db: &mut PgConnection, owner: &str) -> Result<Vec<String>> {
    let rooms=checked(sqlx::query_scalar::<_,String>(
        "select to_jsonb(r)::text from public.chat_rooms r where r.owner_id=$1::text::uuid order by r.id limit 50001")
        .bind(owner).fetch_all(db).await?)?;
    Ok(rooms.into_iter().map(|r| digest(r.as_bytes())).collect())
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
    for (t, p) in &s.0 {
        catalog::table(t)?;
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
        // Cursor bounds memory even when many rows contain long text. PostgreSQL's
        // canonical jsonb text preserves numeric scale and original timestamp types.
        // Extra platform relations grant only identifiers and a row digest.
        // Never fetch integration secrets or other protected row contents.
        let (oid,raw):(i64,bool)=sqlx::query_as("select $1::text::regclass::oid::bigint,has_table_privilege(current_user,$1::text::regclass,'SELECT')").bind(t).fetch_one(&mut *db).await?;
        let keys = extra && remaining::projection(t).is_some();
        let raw = raw && !keys;
        let select = if keys {
            remaining::query(format!(
                "declare deletion_rows no scroll cursor for select x.review_hash,{state} from {t} x where {p}"
            ))
        } else if raw {
            format!(
                "declare deletion_rows no scroll cursor for select to_jsonb(x)::text,{state} from {t} x where {p}"
            )
        } else if other {
            format!(
                "declare deletion_rows no scroll cursor for select x.review_hash,{state} from private.deletion_other_digest_{oid} x where {p}"
            )
        } else {
            format!(
                "declare deletion_rows no scroll cursor for select x.review_hash,{state} from private.deletion_digest_{oid} x where {p}"
            )
        };
        sqlx::query(AssertSqlSafe(select))
            .persistent(false)
            .execute(&mut *db)
            .await?;
        loop {
            let rows = sqlx::query_as::<_, (String, Option<String>)>(
                "fetch forward 64 from deletion_rows",
            )
            .persistent(false)
            .fetch_all(&mut *db)
            .await?;
            let last = rows.len() < 64;
            total += rows.len();
            if total > LIMIT {
                return Err(ReadError::TooLarge);
            }
            for (canonical, state) in rows {
                if matches!(state.as_deref(), Some("leased" | "sending" | "uncertain")) {
                    deliveries += 1;
                }
                digests.push(if raw {
                    digest(canonical.as_bytes())
                } else {
                    canonical
                });
            }
            if last {
                break;
            }
        }
        sqlx::query("close deletion_rows")
            .persistent(false)
            .execute(&mut *db)
            .await?;
        digests.sort_unstable();
        counts[t] = json!(digests.len());
        hashes[t] = json!(digest(digests.concat().as_bytes()));
        if digests.is_empty() {
            continue;
        }
        // A retained binding protects the whole version history, even
        // when an older version has no inbound reference of its own.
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
            let n = checked(
                sqlx::query_scalar::<_, i32>(AssertSqlSafe(sql))
                    .persistent(false)
                    .fetch_all(&mut *db)
                    .await?,
            )?
            .len();
            if n > 0 {
                blockers.push(json!({"code":"referenced","kind":"retained_contract","count":n}));
            }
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
            let n = checked(
                sqlx::query_scalar::<_, i32>(AssertSqlSafe(sql))
                    .persistent(false)
                    .fetch_all(&mut *db)
                    .await?,
            )?
            .len();
            if n > 0 {
                blockers.push(json!({"code":"referenced","kind":fk.child,"count":n}));
            }
        }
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
