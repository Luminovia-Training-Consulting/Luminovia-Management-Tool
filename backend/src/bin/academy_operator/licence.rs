use super::*;

pub(super) async fn pin(db: &mut PgConnection, t: &Terms) -> Result<()> {
    session_dao::lock_installation(db).await?;
    require(!licence_dao::populated(db).await?)?;
    licence_dao::pin(db, t).await
}

pub(super) fn instant(value: &str) -> Result<OffsetDateTime> {
    let utc = value.strip_suffix("+00").ok_or("time")?;
    Ok(OffsetDateTime::parse(
        &format!("{}Z", utc.replace(' ', "T")),
        &Rfc3339,
    )?)
}
// Sample the operator clock after lock acquisition. Do not cache the time
// across awaits: admission must still be valid after a contended write.
pub(super) fn now() -> Result<OffsetDateTime> {
    Ok(OffsetDateTime::from_unix_timestamp_nanos(
        jiff::Timestamp::now().as_nanosecond(),
    )?)
}

pub(super) fn state(
    starts: OffsetDateTime,
    expires: OffsetDateTime,
    until: OffsetDateTime,
    observed: OffsetDateTime,
) -> Result<&'static str> {
    require(starts < expires && expires <= until)?;
    Ok(if observed < starts {
        "scheduled"
    } else if observed < expires {
        "active"
    } else if observed < until {
        "grace"
    } else {
        "expired"
    })
}

pub(super) fn signed_state(t: &Terms, observed: OffsetDateTime) -> Result<&'static str> {
    state(
        OffsetDateTime::parse(&t.starts_at, &Rfc3339)?,
        OffsetDateTime::parse(&t.expires_at, &Rfc3339)?,
        OffsetDateTime::parse(&t.grace_until, &Rfc3339)?,
        observed,
    )
}

pub(super) fn active(t: &Terms) -> Result<()> {
    require(signed_state(t, now()?)? == "active")
}

// Only the exact operator receipt can attest to the stored terms. A
// different signed envelope can name the same release after renewal.
// Check the persisted timestamps against the stored envelope's terms.
pub(super) fn stored_state(row: &sqlx::postgres::PgRow, stored: &Value) -> Result<&'static str> {
    let read = |key: &str| -> Result<OffsetDateTime> {
        let saved = instant(row.try_get(key)?)?;
        let expected = OffsetDateTime::parse(stored[key].as_str().ok_or("licence")?, &Rfc3339)?;
        require(saved == expected)?;
        Ok(saved)
    };
    state(
        read("starts_at")?,
        read("expires_at")?,
        read("grace_until")?,
        now()?,
    )
}

// A newly signed release cannot re-enable a different or expired stored
// release. This also covers a retained successor with the same commit.
pub(super) async fn stored_active(db: &mut PgConnection, t: &Terms) -> Result<()> {
    let r = licence_dao::stored(db, &t.installation_id).await?;
    let stored: Value = serde_json::from_str(r.try_get("terms")?)?;
    require(stored["release_commit"] == t.release_commit && stored_state(&r, &stored)? == "active")
}

pub(super) async fn apply(
    db: &mut PgConnection,
    t: &Terms,
    raw: &str,
    previous: Option<&str>,
    receipt_only: bool,
) -> Result<()> {
    let existing = licence_dao::predecessor(db, &t.installation_id).await?;
    let stored = if let Some(row) = &existing {
        let old: Value = serde_json::from_str(row.try_get("terms")?)?;
        if old == serde_json::from_str::<Value>(raw)? {
            return Ok(());
        }
        if let Some(expected) = previous {
            require(old == serde_json::from_str::<Value>(expected)?)?;
        }
        require(
            instant(row.try_get("issued_at")?)? < OffsetDateTime::parse(&t.issued_at, &Rfc3339)?,
        )?;
        Some(old)
    } else {
        require(previous.is_none())?;
        None
    };
    require(!receipt_only)?;
    active(t)?;
    // Only the local, signed installation operator with existing owner
    // privileges takes over this effect. Lesser roles retain the database hook.
    let mut downgrade = None;
    if let Some(row) = &existing
        && t.modules[0] == "lms-standard"
        && row.try_get::<bool, _>("owner")?
        && let Some(old) = &stored
        && old["modules"] == json!(["lms"])
        && let Some(release) = old["release_commit"].as_str()
    {
        licence_dao::downgrade(db, Some((&t.installation_id, release))).await?;
        downgrade = Some(release);
    }
    // The identity lock also serializes the first write. The update compares
    // the expected predecessor again, independently of the earlier read.
    licence_dao::write(db, t, raw, previous, existing.is_some()).await?;
    if let Some(release) = downgrade {
        licence_dao::downgrade(db, None).await?;
        licence_dao::cancel_pending(db, release).await?;
    }
    licence_dao::verify(db, &t.installation_id, raw).await?;
    stored_active(db, t).await
}

pub(super) async fn prepared(
    db: &mut PgConnection,
    t: &Terms,
    admin: Option<&str>,
) -> Result<Value> {
    stored_active(db, t).await?;
    let access = access_dao::release(db, t).await?;
    let mut receipt = json!({"installation_id":t.installation_id,"edition":t.edition,"licence_status":"active","customer_ready":false,
 "lms_available":false,"marketplace_available":false,"company_premium_switch_available":false});
    if t.modules[0] == "lms-standard" && access.as_deref() == Some(t.release_commit.as_str()) {
        receipt["academy_standard_only"] = Value::Bool(true);
    }
    if let Some(id) = admin {
        receipt["first_administrator"] = json!(id);
    }
    Ok(receipt)
}
