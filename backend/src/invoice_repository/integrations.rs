//! Signed-in key and webhook administration. Service-role verification and
//! delivery are separate surfaces. Secret material never enters list queries.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::{bounded, stamp, utc},
    records::instant,
};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod hooks;
mod keys;
mod listing;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const BAD: ReadError = ReadError::BadRequest;
const STALE: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
const TERM: SignedDuration = SignedDuration::from_hours(180 * 24);
super::api_routes::api_routes! {
 INTEGRATIONS_ROUTES,IntegrationsRequest,integrations;
 Keys(keys::Company),"company_integration_keys",false,keys::list;
 Issue(keys::Issue),"issue_company_integration_key",true,keys::issue;
 Scoped(keys::Scoped),"issue_scoped_company_integration_key",true,keys::scoped;
 Revoke(keys::Revoke),"revoke_company_integration_key",true,keys::revoke;
 Hooks(listing::Company),"company_course_webhook_list",false,listing::list;
 Subscribe(hooks::Course),"company_course_webhook_subscribe",true,hooks::course;
 Accounting(hooks::Accounting),"company_accounting_webhook_subscribe",true,hooks::accounting;
 Cancel(hooks::Cancel),"company_course_webhook_revoke",true,hooks::cancel;
 Academy(hooks::Academy),"academy_subscribe_course_webhook",true,hooks::academy;
 End(hooks::Cancel),"academy_revoke_course_webhook",true,hooks::end;
}

fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, k: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(k)? == Some(true))
}
fn expiry(value: &str, at: Timestamp) -> Result<bool> {
    match value {
        "infinity" => Ok(true),
        "-infinity" => Ok(false),
        _ => Ok(stamp(value)? > at),
    }
}
fn secret() -> Result<String> {
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|_| ReadError::Unavailable)?;
    let mut encoded = String::with_capacity(64);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for b in random {
        encoded.push(HEX[(b >> 4) as usize] as char);
        encoded.push(HEX[(b & 15) as usize] as char);
    }
    Ok(encoded)
}
async fn setting(db: &mut PgConnection, k: &str, value: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(format!("luminovia.integration_{k}"))
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.integration_lock_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
        .bind(action).bind(key).bind(details.to_string()).execute(db).await?;
    Ok(())
}
struct CompanyScope {
    company: String,
    admin: bool,
    internal: bool,
    accounting: bool,
    archived: bool,
    premium: bool,
    premium_admin: bool,
    epoch: Option<i32>,
    release: Option<String>,
    now: Timestamp,
}
impl CompanyScope {
    async fn load(
        db: &mut PgConnection,
        company: &str,
        webhook: bool,
        write: bool,
    ) -> Result<Self> {
        let company = id(company)?;
        setting(db, "company", &company).await?;
        let (admin, internal): (bool, bool) =
            sqlx::query_as("select administrator,internal from private.integration_company")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        if webhook && !admin {
            return Err(DENIED);
        }
        if write {
            if !internal {
                sqlx::query("select singleton from private.integration_lock_academy for share")
                    .fetch_optional(&mut *db)
                    .await?
                    .ok_or(DENIED)?;
            }
            sqlx::query("select id from private.integration_lock_actor for share")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            sqlx::query("select role from private.integration_lock_roles order by role for share")
                .fetch_all(&mut *db)
                .await?;
            sqlx::query("select id from private.integration_lock_company for update")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
        let row=sqlx::query("select administrator,accounting,premium_admin,archived_at is not null archived,platform,enabled,activation,
            webhook_access_epoch::int,version::int,installed_release,statement_timestamp()::text observed from private.integration_company")
            .fetch_optional(db).await?.ok_or(DENIED)?;
        if webhook && !flag(&row, "administrator")? {
            return Err(DENIED);
        }
        Ok(Self {
            company,
            internal,
            admin,
            accounting: flag(&row, "accounting")?,
            archived: flag(&row, "archived")?,
            premium: flag(&row, "platform")? && flag(&row, "enabled")? && flag(&row, "activation")?,
            premium_admin: flag(&row, "premium_admin")?,
            epoch: row
                .try_get::<Option<i32>, _>("webhook_access_epoch")?
                .or(row.try_get("version")?),
            release: row.try_get("installed_release")?,
            now: stamp(text(&row, "observed")?)?,
        })
    }
    fn eligible(&self, r: &PgRow) -> Result<bool> {
        Ok(!self.archived
            && flag(r, "issuer_authorized")?
            && expiry(text(r, "expires_at")?, self.now)?
            && text(r, "purpose")?
                == if self.internal {
                    "course-index"
                } else {
                    "academy-webhook"
                })
    }
    fn active(&self, r: &PgRow) -> Result<bool> {
        Ok(!flag(r, "revoked")?
            && !flag(r, "key_revoked")?
            && self.eligible(r)?
            && r.try_get::<i32, _>("integration_version")? == r.try_get::<i32, _>("version")?
            && (!flag(r, "accounting_events")?
                || (self.internal && flag(r, "accounting_authorized")?)))
    }
}
