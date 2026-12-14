//! Account reservations stop at the durable request. Only the accounts
//! service may create identities, complete reservations or send invitations.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod academy;
mod company;
mod internal;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 INVITATIONS_ADMIN_ROUTES,InvitationsAdminRequest,invitations_admin;
 Invite(Invitation),"reserve_account_invitation",true,internal::invite;
 Create(Creation),"reserve_account_creation",true,internal::create;
 Participant(Participant),"reserve_participant_account_creation",true,internal::participant;
 Class(Participant),"reserve_class_participant_invitation",true,company::class;
 Company(Company),"reserve_company_participant_invitation",true,company::company;
 Retry(Retry),"reserve_invitation_delivery_retry",true,internal::retry;
 Academy(Academy),"reserve_academy_account",true,academy::create;
 AcademyRetry(Retry),"academy_reserve_invitation_delivery_retry",true,academy::retry;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invitation {
    p_email: String,
    p_display_name: String,
    p_role: String,
    p_organisation_id: Option<String>,
    p_idempotency_key: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Creation {
    p_email: String,
    p_display_name: String,
    p_role: String,
    p_organisation_id: Option<String>,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Participant {
    p_email: String,
    p_display_name: String,
    p_organisation_id: String,
    p_request_id: String,
    p_class_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Company {
    p_email: String,
    p_display_name: String,
    p_organisation_id: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Retry {
    p_email: String,
    p_invitation_id: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Academy {
    p_email: String,
    p_display_name: String,
    p_role: String,
    p_organisation_id: Option<String>,
    p_request_id: String,
    p_mode: String,
}

fn uuid(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn optional(s: Option<String>) -> Result<Option<String>> {
    s.as_deref().map(uuid).transpose()
}
struct Request {
    email: String,
    key: String,
    source: Option<String>,
}
impl Request {
    async fn new(
        db: &mut PgConnection,
        email: String,
        key: String,
        source: Option<String>,
    ) -> Result<Self> {
        let email = email.trim_matches(' ').to_lowercase();
        let (local, domain) = email.split_once('@').ok_or(BAD)?;
        if local.is_empty()
            || domain.contains('@')
            || !domain
                .match_indices('.')
                .any(|(i, _)| i > 0 && i + 1 < domain.len())
            || email.chars().count() > 254
            || email
                .chars()
                .any(|c| c.is_whitespace() || c == '\0' || source.is_some() && "<>;,".contains(c))
        {
            return Err(BAD);
        }
        let key = uuid(&key)?;
        let source = optional(source)?;
        sqlx::query(
            "select
      set_config('luminovia.invite_key',$1,true),
      set_config('luminovia.invite_source',$2,true),
      set_config('luminovia.invite_address',$3,true),
      set_config('luminovia.invite_org','',true)",
        )
        .bind(&key)
        .bind(source.as_deref().unwrap_or_default())
        .bind(&email)
        .execute(db)
        .await?;
        Ok(Self { email, key, source })
    }
}
struct Target {
    name: String,
    role: String,
    org: Option<String>,
}
impl Target {
    fn new(name: String, role: String, org: Option<String>, empty: bool) -> Result<Self> {
        let name = name.trim_matches(' ').to_owned();
        if (!empty && name.is_empty()) || name.chars().count() > 120 || name.contains('\0') {
            return Err(BAD);
        }
        Ok(Self {
            name,
            role,
            org: optional(org)?,
        })
    }
    fn matches(&self, r: &PgRow, ignore_empty: bool) -> Result<bool> {
        Ok(r.try_get::<&str, _>("requested_role")? == self.role
            && r.try_get::<Option<&str>, _>("organisation_id")? == self.org.as_deref()
            && (ignore_empty && self.name.is_empty()
                || r.try_get::<&str, _>("display_name")? == self.name))
    }
    fn receipt(&self, email: &str) -> Value {
        json!({"email":email,"display_name":self.name,"role":self.role,"organisation_id":self.org})
    }
}
async fn actor(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select id from private.invite_lock_actor for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.invite_lock_roles order by role for share")
        .fetch_all(db)
        .await?;
    Ok(())
}
async fn lock(db: &mut PgConnection, prefix: &str) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1||auth.uid()::text,0))")
        .bind(prefix)
        .execute(db)
        .await?;
    Ok(())
}
async fn scope(db: &mut PgConnection, org: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.invite_org',$1,true)")
        .bind(org)
        .execute(db)
        .await?;
    Ok(())
}
async fn organisation(db: &mut PgConnection, org: &str) -> Result<()> {
    scope(db, org).await?;
    sqlx::query("select id from private.invite_lock_company for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn taken(db: &mut PgConnection) -> Result<bool> {
    Ok(
        sqlx::query("select taken from private.invite_address_taken limit 1")
            .fetch_optional(db)
            .await?
            .is_some(),
    )
}
