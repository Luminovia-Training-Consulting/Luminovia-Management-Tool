use super::*;
use crate::invoice_repository::{period::stamp, records::instant};
use jiff::SignedDuration;
use sha2::{Digest, Sha256};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    p_user_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Grant {
    p_user_id: String,
    p_scopes: Vec<String>,
    p_expected_scopes: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Issue {
    p_user_id: String,
    p_scopes: Vec<String>,
    p_days: i32,
    p_label: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revoke {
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
        sqlx::query("select id from private.api_access_write_target for no key update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let row=sqlx::query("select active,verified,deleted_at,banned_until,pending,planner,admin,mode,scopes,enrolled from private.api_account").fetch_optional(db).await?.ok_or(DENIED)?;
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
    let r=sqlx::query("select id::text,label,scopes,created_at::text,expires_at::text,last_used_at::text,revoked_at::text from private.api_token_metadata where id=$1::text::uuid")
 .bind(token).fetch_optional(db).await?.ok_or(DENIED)?;
    metadata(&r)
}
pub(super) async fn read(db: &mut PgConnection, p: Target) -> Result<Value> {
    let access = load(db, &id(&p.p_user_id)?, false).await?;
    // Keep the database work indexable and bounded while taking both ranges
    // from one statement snapshot. Rust applies the active-first priority and
    // retains the historical created_at/id ordering for the public list.
    let now = Timestamp::from_microsecond(Timestamp::now().as_microsecond())
        .map_err(|_| ReadError::Invalid)?;
    let rows = sqlx::query(
        "with active as (
            select id::text,label,scopes,created_at::text,expires_at::text,last_used_at::text,revoked_at::text
            from private.api_token_metadata t
            where t.revoked_at is null and t.expires_at>$1::text::timestamptz
            order by t.created_at desc,t.id limit 100
         ), inactive as (
            select id::text,label,scopes,created_at::text,expires_at::text,last_used_at::text,revoked_at::text
            from private.api_token_metadata t
            where t.revoked_at is not null or t.expires_at<=$1::text::timestamptz
            order by t.created_at desc,t.id limit 100
         )
         select * from active union all select * from inactive",
    )
    .bind(utc(now))
    .fetch_all(&mut *db)
    .await?;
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
        let result = sqlx::query(
            "update private.api_access_write_scopes set scopes=$1 where user_id=$2::text::uuid",
        )
        .bind(&approved)
        .bind(&key)
        .execute(&mut *db)
        .await?;
        if result.rows_affected() == 0 {
            sqlx::query("insert into private.api_access_write_scopes(user_id,scopes) values($1::text::uuid,$2)").bind(&key).bind(&approved).execute(&mut *db).await?;
        }
        let tokens=sqlx::query_as::<_,(String,Vec<String>)>("select id::text,scopes from private.api_access_write_revoke where revoked_at is null for update").fetch_all(&mut *db).await?;
        let revoked = tokens
            .into_iter()
            .filter(|(_, requested)| requested.iter().any(|name| !approved.contains(name)))
            .map(|(k, _)| k)
            .collect::<Vec<_>>();
        if !revoked.is_empty() {
            sqlx::query("update private.api_access_write_revoke set revoked_at=$1::text::timestamptz where id=any($2::text[]::uuid[])").bind(utc(Timestamp::now())).bind(revoked).execute(&mut *db).await?;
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
    if sqlx::query("select id from private.api_token_metadata where revoked_at is null and expires_at>$1::text::timestamptz offset 9 limit 1")
 .bind(utc(now)).fetch_optional(&mut *db).await?.is_some(){return Err(BAD)}
    let expires = now
        .checked_add(SignedDuration::from_hours(i64::from(p.p_days) * 24))
        .map_err(|_| BAD)?;
    let secret = super::super::request_keys::secret()?;
    let token = sqlx::query_scalar::<_, String>(
        "insert into private.api_access_write_token(user_id,label,scopes,secret_hash,expires_at)
 values($1::text::uuid,$2,$3,$4,$5::text::timestamptz) returning id::text",
    )
    .bind(&key)
    .bind(label)
    .bind(&requested)
    .bind(Sha256::digest(secret.as_bytes()).to_vec())
    .bind(utc(expires))
    .fetch_one(&mut *db)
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
    let changed=sqlx::query("update private.api_access_write_revoke set revoked_at=$1::text::timestamptz where id=$2::text::uuid and revoked_at is null")
 .bind(utc(Timestamp::now())).bind(&token).execute(&mut *db).await?;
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
