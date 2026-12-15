use super::*;

pub(super) async fn pin(db: &mut PgConnection, t: &Terms) -> Result<()> {
    sqlx::query("lock table auth.users,public.profiles,public.organisations,public.course_runs,public.jobs,public.contracts,public.invoices,public.documents,public.messages in share row exclusive mode").execute(&mut *db).await?;
    // The locks above make this one emptiness check stable until pinning.
    let populated = sqlx::query(
        "select 1 from auth.users union all select 1 from public.profiles
         union all select 1 from public.organisations union all select 1 from public.course_runs
         union all select 1 from public.jobs union all select 1 from public.contracts
         union all select 1 from public.invoices union all select 1 from public.documents
         union all select 1 from public.messages limit 1",
    )
    .fetch_optional(&mut *db)
    .await?;
    require(populated.is_none())?;
    require(sqlx::query("update private.installation_identity set installation_id=$1::text::uuid,edition=$2,pinned_at=$3::text::timestamptz where singleton and edition='internal'")
 .bind(&t.installation_id).bind(&t.edition).bind(jiff::Timestamp::now().to_string()).execute(db).await?.rows_affected()==1)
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
    let r = sqlx::query(
        "select terms::text,starts_at::text,expires_at::text,grace_until::text
 from private.installation_verified_licence where installation_id=$1::text::uuid for share",
    )
    .bind(&t.installation_id)
    .fetch_one(db)
    .await?;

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
    let existing = sqlx::query(
        "select issued_at::text,terms::text,
    session_user=current_user and current_user=pg_get_userbyid((select relowner from pg_class where oid='private.installation_verified_licence'::regclass))
    and has_table_privilege('private.company_course_webhook_deliveries','UPDATE')
    and has_table_privilege('private.company_course_webhook_deliveries','SELECT')
    and not row_security_active('private.company_course_webhook_deliveries'::regclass) as owner
 from private.installation_verified_licence where installation_id=$1::text::uuid for update",
    )
    .bind(&t.installation_id)
    .fetch_optional(&mut *db)
    .await?;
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
        sqlx::query(
            "select set_config('luminovia.academy_downgrade',$1::text::uuid::text,true),
             set_config('luminovia.academy_previous_release',$2,true)",
        )
        .bind(&t.installation_id)
        .bind(release)
        .execute(&mut *db)
        .await?;
        downgrade = Some(release);
    }
    // The identity lock also serializes the first write. The update compares
    // the expected predecessor again, independently of the earlier read.
    let sql = if existing.is_some() {
        "update private.installation_verified_licence set terms=$2::text::jsonb,issued_at=$3::text::timestamptz,starts_at=$4::text::timestamptz,expires_at=$5::text::timestamptz,grace_until=$6::text::timestamptz
 where installation_id=$1::text::uuid and issued_at<$3::text::timestamptz and ($7::text is null or terms=$7::text::jsonb)"
    } else {
        "insert into private.installation_verified_licence(installation_id,terms,issued_at,starts_at,expires_at,grace_until)
 select $1::text::uuid,$2::text::jsonb,$3::text::timestamptz,$4::text::timestamptz,$5::text::timestamptz,$6::text::timestamptz where $7::text is null"
    };
    require(
        sqlx::query(sql)
            .bind(&t.installation_id)
            .bind(raw)
            .bind(&t.issued_at)
            .bind(&t.starts_at)
            .bind(&t.expires_at)
            .bind(&t.grace_until)
            .bind(previous)
            .execute(&mut *db)
            .await?
            .rows_affected()
            == 1,
    )?;
    if let Some(release) = downgrade {
        sqlx::query(
            "select set_config('luminovia.academy_downgrade','',true),
             set_config('luminovia.academy_previous_release','',true)",
        )
        .execute(&mut *db)
        .await?;
        sqlx::query("update private.company_course_webhook_deliveries set state='cancelled',lease_token=null
            where state='pending' and academy_release_commit=$1 and event_type in ('course.exam_published','course.completion_changed')")
            .bind(release).execute(&mut *db).await?;
    }
    sqlx::query("select installation_id from private.installation_verified_licence where installation_id=$1::text::uuid and terms=$2::text::jsonb")
 .bind(&t.installation_id).bind(raw).fetch_one(&mut *db).await?;
    stored_active(db, t).await
}

pub(super) async fn prepared(
    db: &mut PgConnection,
    t: &Terms,
    admin: Option<&str>,
) -> Result<Value> {
    stored_active(db, t).await?;
    let access:Option<String>=sqlx::query_scalar("select release_commit from private.academy_course_access where installation_id=$1::text::uuid")
 .bind(&t.installation_id).fetch_optional(db).await?;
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
