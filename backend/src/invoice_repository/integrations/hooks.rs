use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Course {
    p_organisation: String,
    p_integration: String,
    p_destination: String,
    #[serde(default)]
    p_premium_events: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Accounting {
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
#[serde(deny_unknown_fields)]
pub(super) struct Cancel {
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
    let key=sqlx::query_scalar("insert into private.integration_academy_create(organisation_id,label,secret_hash,issued_by,expires_at,purpose)
        values($1::text::uuid,$2,$3,auth.uid(),$4::text::timestamptz,'academy-webhook') returning id::text")
        .bind(&s.company).bind(alias).bind(digest).bind(until).fetch_one(db).await?;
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
    sqlx::query("select id from private.integration_subscribe_key for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let candidate=sqlx::query("select version,purpose,issuer_authorized,revoked,expires_at::text from private.integration_candidates")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if flag(&candidate, "revoked")? || !s.eligible(&candidate)? {
        return Err(DENIED);
    }
    let version: i32 = candidate.try_get("version")?;
    let rows=bounded(sqlx::query("select same_key,same_alias,integration_version,revoked,accounting_events,accounting_authorized,purpose,version,
        expires_at::text,issuer_authorized,key_revoked from private.integration_capacity where not revoked and ($1 or same_key or same_alias) limit $2")
        .bind(!s.internal).bind(LIMIT).fetch_all(&mut *db).await?)?;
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
    let subscription:String=sqlx::query_scalar("insert into private.integration_subscribe_hook(integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer)
        values($1::text::uuid,$2,$3,$4,$5,$6::text::uuid) returning id::text")
        .bind(key).bind(version).bind(alias).bind(premium).bind(&signing).bind(accounting_issuer).fetch_one(&mut *db).await?;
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
        let key:String=sqlx::query_scalar("select integration_id::text from private.integration_hooks where id=$1::text::uuid and purpose='academy-webhook'")
            .bind(&subscription).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        setting(db, "key", &key).await?;
    }
    let action_at = jiff::Timestamp::now().to_string();
    let revoked=sqlx::query("update private.integration_cancel_hook set revoked_at=$1::text::timestamptz where revoked_at is null").bind(&action_at).execute(&mut *db).await?;
    if revoked.rows_affected() != 1 {
        return Err(DENIED);
    }
    sqlx::query("update private.integration_cancel_deliveries set state='cancelled',lease_token=null where state='pending'").execute(&mut *db).await?;
    audit(
        db,
        "integration.webhook_revoked",
        &subscription,
        json!({"organisation_id":s.company}),
    )
    .await?;
    if academy {
        let version: i32 =
            sqlx::query_scalar("select version from private.integration_academy_revoke for update")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        let changed=sqlx::query("update private.integration_academy_revoke set revoked_at=$1::text::timestamptz,version=$2 where version=$3")
            .bind(action_at).bind(version.checked_add(1).ok_or(STALE)?).bind(version).execute(db).await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
    }
    Ok(Value::Null)
}
