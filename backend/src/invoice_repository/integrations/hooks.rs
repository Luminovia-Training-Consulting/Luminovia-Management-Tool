mod wire_read_dao;
use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CompanyCourseWebhookSubscribeInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Course {
    p_organisation: String,
    p_integration: String,
    p_destination: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_premium_events: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CompanyAccountingWebhookSubscribeInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Accounting {
    p_organisation: String,
    p_integration: String,
    p_destination: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Academy {
    p_organisation: String,
    p_destination: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CompanyCourseWebhookRevokeInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cancel {
    p_organisation: String,
    p_subscription: String,
}

pub(super) async fn course(db: &mut PgConnection, p: Course) -> Result<Value> {
    subscribe(
        db,
        &p.p_organisation,
        Some(&p.p_integration),
        &p.p_destination,
        p.p_premium_events,
        false,
    )
    .await
}
pub(super) async fn accounting(db: &mut PgConnection, p: Accounting) -> Result<Value> {
    subscribe(
        db,
        &p.p_organisation,
        Some(&p.p_integration),
        &p.p_destination,
        false,
        true,
    )
    .await
}
pub(super) async fn academy(db: &mut PgConnection, p: Academy) -> Result<Value> {
    subscribe(db, &p.p_organisation, None, &p.p_destination, true, false).await
}
fn destination(alias: &str) -> bool {
    (1..=40).contains(&alias.len())
        && alias.as_bytes()[0].is_ascii_lowercase()
        && alias
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
async fn grant(db: &mut PgConnection, s: &CompanyScope, alias: &str) -> Result<String> {
    // Academy grants authorize only the outgoing webhook. No API token is
    // issued and the random input to the stored digest is discarded.
    let digest = Sha256::digest(secret()?.as_bytes()).to_vec();
    let until = utc(s.now.checked_add(TERM).map_err(|_| INVALID)?);
    let key = wire_read_dao::grant(db, &s.company, alias, digest, &until).await?;
    Ok(key)
}
async fn subscribe(
    db: &mut PgConnection,
    company: &str,
    key: Option<&str>,
    alias: &str,
    premium: bool,
    accounting: bool,
) -> Result<Value> {
    let s = CompanyScope::load(db, company, true, true).await?;
    if s.archived
        || s.internal != key.is_some()
        || (accounting && !s.accounting)
        || (s.internal && premium && !(s.premium_admin && s.premium))
    {
        return Err(DENIED);
    }
    if !destination(alias) {
        return Err(BAD);
    }
    setting(db, "alias", alias).await?;
    let key = match key {
        Some(value) => id(value)?,
        None => grant(db, &s, alias).await?,
    };
    setting(db, "key", &key).await?;
    crate::invoice_repository::row_dao::integration_subscribe_key()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let candidate = crate::invoice_repository::projection_dao::integration_candidates()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if flag(&candidate, "revoked")? || !s.eligible(&candidate)? {
        return Err(DENIED);
    }
    let version: i32 = candidate.try_get("version")?;
    let rows = bounded(wire_read_dao::capacity(db, !s.internal, LIMIT).await?)?;
    let mut total = 0;
    let mut current = 0;
    let mut duplicate = false;
    for r in rows {
        if flag(&r, "same_key")? && r.try_get::<i32, _>("integration_version")? == version {
            current += 1;
        }
        if s.active(&r)? {
            total += 1;
            duplicate |= flag(&r, "same_alias")?;
        }
    }
    if !s.internal && total >= 20 {
        return Err(ReadError::TooLarge);
    }
    if current >= 5 {
        return Err(if accounting {
            ReadError::RateLimited
        } else {
            ReadError::TooLarge
        });
    }
    if duplicate {
        return Err(STALE);
    }
    // The delivery worker needs the existing signing-secret column. The
    // administration view grants INSERT on it and SELECT only on the ID.
    let signing = secret()?;
    let accounting_issuer = accounting.then_some(s.actor.as_str());
    let subscription = wire_read_dao::subscribe(
        db,
        &key,
        version,
        alias,
        premium,
        &signing,
        accounting_issuer,
    )
    .await?;
    audit(
        db,
        "integration.webhook_created",
        &subscription,
        json!({"organisation_id":s.company}),
    )
    .await?;
    Ok(json!({"id":subscription,"signing_secret":signing}))
}
pub(super) async fn cancel(db: &mut PgConnection, p: Cancel) -> Result<Value> {
    revoke(db, p, false).await
}
pub(super) async fn end(db: &mut PgConnection, p: Cancel) -> Result<Value> {
    revoke(db, p, true).await
}
async fn revoke(db: &mut PgConnection, p: Cancel, academy: bool) -> Result<Value> {
    let s = CompanyScope::load(db, &p.p_organisation, true, true).await?;
    if s.internal == academy {
        return Err(DENIED);
    }
    let subscription = id(&p.p_subscription)?;
    setting(db, "subscription", &subscription).await?;
    if academy {
        let key = wire_read_dao::academy_key(db, &subscription)
            .await?
            .ok_or(DENIED)?;
        setting(db, "key", &key).await?;
    }
    let action_at = jiff::Timestamp::now().to_string();
    let revoked = wire_read_dao::revoke(db, &action_at).await?;
    if revoked.rows_affected() != 1 {
        return Err(DENIED);
    }
    wire_read_dao::cancel_deliveries(db).await?;
    audit(
        db,
        "integration.webhook_revoked",
        &subscription,
        json!({"organisation_id":s.company}),
    )
    .await?;
    if academy {
        let version: i32 = crate::invoice_repository::projection_dao::integration_academy_revoke()
            .scalar_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let changed = wire_read_dao::revoke_academy(
            db,
            &action_at,
            version.checked_add(1).ok_or(STALE)?,
            version,
        )
        .await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
    }
    Ok(Value::Null)
}
