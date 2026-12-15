use super::*;
use sha2::{Digest, Sha256};
#[path = "../common/storage_baseline.rs"]
mod storage_baseline;

// Preserve the private receipt spelling. The session uses ISO dates and UTC.
fn timestamp(value: &str) -> Result<String> {
    let raw = value.strip_suffix("+00").ok_or("timestamp")?;
    Ok(format!("{}+00:00", raw.replace(' ', "T")))
}

pub(super) async fn read(
    db: &mut PgConnection,
    t: &Terms,
    exact: Option<&str>,
    inventory: bool,
) -> Result<Value> {
    require(!inventory || exact.is_some())?;
    let r=sqlx::query(
        "select statement_timestamp()::text as observed,l.starts_at::text,l.expires_at::text,
            l.grace_until::text,l.terms::text,a.release_commit access_release
        from private.installation_identity i join private.installation_verified_licence l using(installation_id)
        left join private.academy_course_access a using(installation_id)
        where i.singleton and i.installation_id=$1::text::uuid and i.edition=$2",
    )
    .bind(&t.installation_id).bind(&t.edition).fetch_one(&mut *db).await?;
    let stored: Value = serde_json::from_str(r.try_get("terms")?)?;
    require(stored["release_commit"] == t.release_commit)?;
    if let Some(raw) = exact {
        require(stored == serde_json::from_str::<Value>(raw)?)?;
    }

    let now = licence::instant(r.try_get("observed")?)?;
    let starts = licence::instant(r.try_get("starts_at")?)?;
    let expires = licence::instant(r.try_get("expires_at")?)?;
    let until = licence::instant(r.try_get("grace_until")?)?;
    require(starts < expires && expires <= until)?;
    let state = if now < starts {
        "scheduled"
    } else if now < expires {
        "active"
    } else if now < until {
        "grace"
    } else {
        "expired"
    };
    let access = (r.try_get::<Option<&str>, _>("access_release")?
        == Some(t.release_commit.as_str()))
    .then_some(state);
    let expiry = timestamp(r.try_get("expires_at")?)?;
    let grace = timestamp(r.try_get("grace_until")?)?;
    let (ledger, storage_baseline) = ledger(db, inventory).await?;
    let mut result = json!({
        "installation_id":t.installation_id,"edition":t.edition,"release_commit":t.release_commit,
        "licence_status":state,"licence_expires_at":expiry,"licence_grace_until":grace,
        "course_access_status":access,"migration_ledger":ledger
    });
    if inventory {
        let seats =
            luminovia_backend::invoice_repository::installation_occupancy(db, &t.installation_id)
                .await
                .map_err(|_| "capacity")?;
        let bytes = storage(db).await?;
        result["quota_usage"] = json!({"occupied_seats":seats,"used_storage_bytes":bytes});
        result["storage_baseline"] = json!(storage_baseline.ok_or("baseline")?);
        result["quota_states"] = json!({
            "seats":quota_state(seats, t.limits.seat_count),
            "storage":quota_state(bytes, t.limits.storage_bytes)
        });
    }
    Ok(result)
}

fn quota_state(used: i64, limit: i64) -> &'static str {
    if used < limit {
        "available"
    } else if used == limit {
        "at_capacity"
    } else {
        "over_capacity"
    }
}

// Ordinary status works with a version-only ledger. During a health check
// reduce each source to its fingerprint inside the operator. Never emit SQL.
async fn ledger(db: &mut PgConnection, inventory: bool) -> Result<(Value, Option<&'static str>)> {
    let present: Option<String> =
        sqlx::query_scalar("select to_regclass('supabase_migrations.schema_migrations')::text")
            .fetch_one(&mut *db)
            .await?;
    if present.is_none() {
        return Ok((Value::Null, inventory.then_some("missing_ledger")));
    }
    // Stream the ordered rows in one query. Cursor batches needed a separate
    // database exchange for every FETCH, which was especially costly for a
    // long migration ledger on ordinary status requests.
    let query = if inventory {
        "select version,statements[1] as source from supabase_migrations.schema_migrations order by version"
    } else {
        "select version from supabase_migrations.schema_migrations order by version"
    };
    let mut rows = sqlx::query(query).fetch(&mut *db);
    let mut count = 0usize;
    let mut last: Option<String> = None;
    let mut digest = Some(Sha256::new());
    let mut baseline = inventory.then(storage_baseline::Baseline::default);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let version: String = row.try_get("version")?;
        require(
            version.len() == 14
                && version.bytes().all(|c| c.is_ascii_digit())
                && last.as_ref().is_none_or(|v| v < &version),
        )?;
        if inventory {
            if let Some(source) = row.try_get::<Option<&str>, _>("source")? {
                let source_hash = format!("{:x}", Sha256::digest(source.as_bytes()));
                if let Some(hash) = &mut digest {
                    if count != 0 {
                        hash.update(b"\n");
                    }
                    hash.update(version.as_bytes());
                    hash.update(b":");
                    hash.update(&source_hash);
                }
                if let Some(current) = &mut baseline {
                    if current.push(&version, &source_hash).is_err() {
                        baseline = None;
                    }
                }
            } else {
                digest = None;
                baseline = None;
            }
        }
        count = count.checked_add(1).ok_or("count")?;
        last = Some(version);
    }
    let mut result = json!({"count":count,"last_version":last});
    if inventory {
        result["sha256"] = json!(digest.map(|value| format!("{:x}", value.finalize())));
    }
    let storage_baseline = if inventory {
        Some(if count == 0 {
            "missing_ledger"
        } else if baseline.is_some_and(|value| value.matches()) {
            "verified"
        } else {
            "ledger_mismatch"
        })
    } else {
        None
    };
    Ok((result, storage_baseline))
}

async fn storage(db: &mut PgConnection) -> Result<i64> {
    let mut sizes = sqlx::query_scalar::<_, i64>("select size_bytes from public.document_versions")
        .fetch(&mut *db);
    let mut bytes = 0i64;
    while let Some(size) = std::future::poll_fn(|cx| sizes.as_mut().poll_next(cx)).await {
        let size = size?;
        require(size >= 0)?;
        bytes = bytes.checked_add(size).ok_or("storage")?;
    }
    require(bytes <= 9_007_199_254_740_991)?;
    Ok(bytes)
}
