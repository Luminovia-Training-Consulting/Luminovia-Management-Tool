use super::*;
use sha2::{Digest, Sha256};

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
    let ledger = ledger(db, inventory).await?;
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
    }
    Ok(result)
}

// Ordinary status works with a version-only ledger. During a health check
// reduce each source to its fingerprint inside the operator. Never emit SQL.
async fn ledger(db: &mut PgConnection, inventory: bool) -> Result<Value> {
    let present: Option<String> =
        sqlx::query_scalar("select to_regclass('supabase_migrations.schema_migrations')::text")
            .fetch_one(&mut *db)
            .await?;
    if present.is_none() {
        return Ok(Value::Null);
    }
    let (declare, fetch) = if inventory {
        (
            "declare academy_ledger no scroll cursor for select version,statements[1] as source from supabase_migrations.schema_migrations order by version",
            "fetch forward 16 from academy_ledger",
        )
    } else {
        (
            "declare academy_ledger no scroll cursor for select version from supabase_migrations.schema_migrations order by version",
            "fetch forward 1024 from academy_ledger",
        )
    };
    sqlx::query(declare)
        .persistent(false)
        .execute(&mut *db)
        .await?;
    let mut count = 0usize;
    let mut last: Option<String> = None;
    let mut digest = Some(Sha256::new());
    loop {
        let rows = sqlx::query(fetch)
            .persistent(false)
            .fetch_all(&mut *db)
            .await?;
        if rows.is_empty() {
            break;
        }
        for row in rows {
            let version: String = row.try_get("version")?;
            require(
                version.len() == 14
                    && version.bytes().all(|c| c.is_ascii_digit())
                    && last.as_ref().is_none_or(|v| v < &version),
            )?;
            if inventory {
                if let Some(source) = row.try_get::<Option<&str>, _>("source")? {
                    if let Some(hash) = &mut digest {
                        if count != 0 {
                            hash.update(b"\n");
                        }
                        hash.update(version.as_bytes());
                        hash.update(b":");
                        hash.update(format!("{:x}", Sha256::digest(source.as_bytes())));
                    }
                } else {
                    digest = None;
                }
            }
            count = count.checked_add(1).ok_or("count")?;
            last = Some(version);
        }
    }
    sqlx::query("close academy_ledger")
        .persistent(false)
        .execute(db)
        .await?;
    let mut result = json!({"count":count,"last_version":last});
    if inventory {
        result["sha256"] = json!(digest.map(|value| format!("{:x}", value.finalize())));
    }
    Ok(result)
}

async fn storage(db: &mut PgConnection) -> Result<i64> {
    sqlx::query("declare academy_sizes no scroll cursor for select size_bytes from public.document_versions")
        .persistent(false).execute(&mut *db).await?;
    let mut bytes = 0i64;
    loop {
        let sizes = sqlx::query_scalar::<_, i64>("fetch forward 1024 from academy_sizes")
            .persistent(false)
            .fetch_all(&mut *db)
            .await?;
        let last = sizes.len() < 1024;
        for size in sizes {
            require(size >= 0)?;
            bytes = bytes.checked_add(size).ok_or("storage")?;
        }
        if last {
            break;
        }
    }
    sqlx::query("close academy_sizes")
        .persistent(false)
        .execute(db)
        .await?;
    require(bytes <= 9_007_199_254_740_991)?;
    Ok(bytes)
}
