use super::*;
use crate::invoice_repository::write_limits::Capacity;
use crate::invoice_repository::{period::stamp, records::instant};
use jiff::SignedDuration;
use sha2::{Digest, Sha256};
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AccountApiAccessInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    p_user_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetAccountApiAccessInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Grant {
    p_user_id: String,
    p_scopes: Vec<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_expected_scopes: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "IssueAccountApiTokenInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Issue {
    p_user_id: String,
    p_scopes: Vec<String>,
    p_days: i32,
    p_label: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RevokeAccountApiTokenInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Revoke {
    p_user_id: String,
    p_token_id: String,
}
struct Access {
    eligible: bool,
    scopes: Vec<String>,
}
fn scopes(mut names: Vec<String>) -> Result<Vec<String>> {
    if names.len() > 2
        || names
            .iter()
            .any(|s| !matches!(s.as_str(), "planning.read" | "planning.write"))
    {
        return Err(BAD);
    }
    names.sort_unstable();
    if names.len() == 2 && names[0] == names[1] {
        return Err(BAD);
    }
    Ok(names)
}
async fn load(db: &mut PgConnection, key: &str, write: bool) -> Result<Access> {
    let a = actor(db, Some(key), write, write).await?;
    if !flag(&a, "admin")? || !flag(&a, "users")? {
        return Err(DENIED);
    }
    if write {
        crate::invoice_repository::row_dao::api_access_write_target()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let row = crate::invoice_repository::projection_dao::api_account()
        .row_optional(db)
        .await?
        .ok_or(DENIED)?;
    let banned = row
        .try_get::<Option<&str>, _>("banned_until")?
        .map(stamp)
        .transpose()?
        .is_some_and(|t| t > Timestamp::now());
    let mfa = flag(&row, "admin")?
        && match text(&row, "mode")? {
            "disabled" => false,
            "enrolment" => flag(&row, "enrolled")?,
            _ => true,
        };
    let eligible = flag(&row, "active")?
        && flag(&row, "verified")?
        && row.try_get::<Option<&str>, _>("deleted_at")?.is_none()
        && !banned
        && !flag(&row, "pending")?
        && flag(&row, "planner")?
        && !mfa;
    Ok(Access {
        eligible,
        scopes: row
            .try_get::<Option<Vec<String>>, _>("scopes")?
            .unwrap_or_default(),
    })
}
fn metadata(r: &PgRow) -> Result<Value> {
    let optional = |field: &str| {
        r.try_get::<Option<&str>, _>(field)?
            .map(instant)
            .transpose()
    };
    Ok(
        json!({"id":text(r,"id")?,"label":text(r,"label")?,"scopes":r.try_get::<Vec<String>,_>("scopes")?,
 "created_at":instant(text(r,"created_at")?)?,"expires_at":instant(text(r,"expires_at")?)?,
 "last_used_at":optional("last_used_at")?,"revoked_at":optional("revoked_at")?}),
    )
}
async fn one(db: &mut PgConnection, token: &str) -> Result<Value> {
    let r = crate::invoice_repository::projection_dao::api_token_metadata_for_id(token)
        .row_optional(db)
        .await?
        .ok_or(DENIED)?;
    metadata(&r)
}
pub(super) async fn read(db: &mut PgConnection, p: Target) -> Result<Value> {
    let access = load(db, &id(&p.p_user_id)?, false).await?;
    // Keep the database work indexable and bounded while taking both ranges
    // from one statement snapshot. Rust applies the active-first priority and
    // retains the historical created_at/id ordering for the public list.
    let now = Timestamp::from_microsecond(Timestamp::now().as_microsecond())
        .map_err(|_| ReadError::Invalid)?;
    let rows = operations_dao::tokens(db, utc(now)).await?;
    let tokens = crate::invoice_repository::period::priority_page(rows, 100, |row| {
        let active = row.try_get::<Option<&str>, _>("revoked_at")?.is_none()
            && stamp(text(row, "expires_at")?)? > now;
        Ok((active, stamp(text(row, "created_at")?)?))
    })?
    .iter()
    .map(metadata)
    .collect::<Result<Vec<_>>>()?;
    Ok(json!({"eligible":access.eligible,"scopes":access.scopes,"tokens":tokens}))
}
pub(super) async fn grant(db: &mut PgConnection, p: Grant) -> Result<Value> {
    let key = id(&p.p_user_id)?;
    let approved = scopes(p.p_scopes)?;
    let access = load(db, &key, true).await?;
    if !access.eligible && !approved.is_empty() {
        return Err(DENIED);
    }
    if p.p_expected_scopes
        .map(scopes)
        .transpose()?
        .is_some_and(|v| v != access.scopes)
    {
        return Err(STALE);
    }
    if approved != access.scopes {
        let result = crate::invoice_repository::mutation_dao::update_api_access_write_scopes(
            &mut *db, &approved, &key,
        )
        .await?;
        if result.rows_affected() == 0 {
            crate::invoice_repository::insert_dao::api_access_write_scopes(
                &mut *db, &key, &approved,
            )
            .await?;
        }
        let tokens = operations_dao::lock_tokens(db).await?;
        let revoked = tokens
            .into_iter()
            .filter(|(_, requested)| requested.iter().any(|name| !approved.contains(name)))
            .map(|(k, _)| k)
            .collect::<Vec<_>>();
        if !revoked.is_empty() {
            crate::invoice_repository::mutation_dao::revoke_access_batch(
                &mut *db,
                utc(Timestamp::now()),
                &revoked,
            )
            .await?;
        }
        audit(
            db,
            &key,
            "account.api_access_changed",
            json!({"scopes":approved}),
        )
        .await?;
    }
    read(db, Target { p_user_id: key }).await
}
pub(super) async fn issue(db: &mut PgConnection, p: Issue) -> Result<Value> {
    let key = id(&p.p_user_id)?;
    let requested = scopes(p.p_scopes)?;
    let label = p.p_label.trim();
    if requested.is_empty()
        || !(1..=90).contains(&p.p_days)
        || !(1..=120).contains(&label.chars().count())
        || p.p_label.chars().any(char::is_control)
    {
        return Err(BAD);
    }
    let access = load(db, &key, true).await?;
    if !access.eligible || requested.iter().any(|s| !access.scopes.contains(s)) {
        return Err(DENIED);
    }
    let now = Timestamp::now();
    if Capacity::ActiveTokens(now).full(db).await? {
        return Err(BAD);
    }
    let expires = now
        .checked_add(SignedDuration::from_hours(i64::from(p.p_days) * 24))
        .map_err(|_| BAD)?;
    let secret = super::super::request_keys::secret()?;
    let token = operations_dao::issue(
        db,
        &key,
        label,
        &requested,
        Sha256::digest(secret.as_bytes()).to_vec(),
        utc(expires),
    )
    .await?;
    audit(
        db,
        &token,
        "account.api_token_issued",
        json!({"user_id":key,"scopes":requested}),
    )
    .await?;
    Ok(json!({"token":one(db,&token).await?,"credential":format!("lvp_{token}_{secret}")}))
}
pub(super) async fn revoke(db: &mut PgConnection, p: Revoke) -> Result<Value> {
    let key = id(&p.p_user_id)?;
    let token = id(&p.p_token_id)?;
    load(db, &key, true).await?;
    let changed = crate::invoice_repository::mutation_dao::revoke_active_access(
        &mut *db,
        utc(Timestamp::now()),
        &token,
    )
    .await?;
    if changed.rows_affected() == 1 {
        audit(
            db,
            &token,
            "account.api_token_revoked",
            json!({"user_id":key}),
        )
        .await?
    }
    one(db, &token).await
}
