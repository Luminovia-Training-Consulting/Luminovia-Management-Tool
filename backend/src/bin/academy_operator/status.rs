use super::*;
use sha2::{Digest, Sha256};
#[path = "../common/storage_baseline.rs"]
mod storage_baseline;

// Preserve the private receipt spelling. The session uses ISO dates and UTC.
fn timestamp(value: &str) -> Result<String> {
    let raw = value.strip_suffix("+00").ok_or("timestamp")?;
    Ok(format!("{}+00:00", raw.replace(' ', "T")))
}

fn check_target(stored: &Value, release: &str, exact: Option<&str>) -> Result<()> {
    let expected = exact.map(serde_json::from_str::<Value>).transpose()?;
    if stored["release_commit"] != release || expected.as_ref().is_some_and(|terms| stored != terms)
    {
        return Err(StatusTargetMismatch.into());
    }
    Ok(())
}

pub(super) async fn read(
    db: &mut PgConnection,
    t: &Terms,
    exact: Option<&str>,
    inventory: bool,
) -> Result<Value> {
    require(!inventory || exact.is_some())?;
    let r = status_dao::licence(db, t)
        .await?
        .ok_or(StatusTargetMismatch)?;
    let stored: Value = serde_json::from_str(r.try_get("terms")?)?;
    check_target(&stored, &t.release_commit, exact)?;

    let state = licence::stored_state(&r, &stored)?;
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

// Ordinary status works with a version-only ledger. During a health check
// reduce each source to its fingerprint inside the operator. Never emit SQL.
async fn ledger(db: &mut PgConnection, inventory: bool) -> Result<(Value, Option<&'static str>)> {
    if !status_dao::ledger_present(db).await? {
        return Ok((Value::Null, inventory.then_some("missing_ledger")));
    }
    // Stream the ordered rows in one query. Cursor batches needed a separate
    // database exchange for every FETCH, which was especially costly for a
    // long migration ledger on ordinary status requests.
    let mut rows = if inventory {
        status_dao::inventory(db)
    } else {
        status_dao::versions(db)
    };
    let mut ledger = ledger::Ledger::default();
    let mut baseline = inventory.then(storage_baseline::Baseline::default);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let version: &str = row.try_get("version")?;
        let hash = if inventory {
            row.try_get::<Option<&str>, _>("source")?
                .map(|s| format!("{:x}", Sha256::digest(s.as_bytes())))
        } else {
            None
        };
        ledger.push(version, hash.as_deref()).ok_or("ledger")?;
        // The historical digest covers element one. A strict baseline must
        // also reject appended statements and shifted lower bounds.
        if baseline.is_some() && row.try_get::<Option<&str>, _>("dimensions")? != Some("[1:1]") {
            baseline = None;
        }
        if let Some(current) = &mut baseline
            && hash
                .as_deref()
                .is_none_or(|value| current.push(version, value).is_err())
        {
            baseline = None;
        }
    }
    let storage_baseline = if inventory {
        Some(if ledger.empty() {
            "missing_ledger"
        } else if baseline.is_some_and(|value| value.matches()) {
            "verified"
        } else {
            "ledger_mismatch"
        })
    } else {
        None
    };
    Ok((ledger.receipt(inventory), storage_baseline))
}

async fn storage(db: &mut PgConnection) -> Result<i64> {
    let mut sizes = status_dao::sizes(db);
    let mut bytes = 0i64;
    while let Some(size) = std::future::poll_fn(|cx| sizes.as_mut().poll_next(cx)).await {
        let size = size?;
        require(size >= 0)?;
        bytes = bytes.checked_add(size).ok_or("storage")?;
    }
    require(bytes <= 9_007_199_254_740_991)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mismatch_is_typed_and_does_not_expose_stored_terms() {
        let stored = json!({"release_commit":"release","installation_id":"private"});
        assert!(check_target(&stored, "release", None).is_ok());
        assert!(check_target(&stored, "release", Some(&stored.to_string())).is_ok());
        for err in [
            check_target(&stored, "different", None).unwrap_err(),
            check_target(&stored, "release", Some(r#"{"release_commit":"release"}"#)).unwrap_err(),
        ] {
            assert!(err.is::<StatusTargetMismatch>());
            assert_eq!(err.to_string(), "academy_status_target_mismatch");
        }
        let malformed = check_target(&stored, "release", Some("{")).unwrap_err();
        assert!(!malformed.is::<StatusTargetMismatch>());
    }
}
