//! Trusted LTI worker only. The caller verifies signed tool assertions and
//! deep-link JWTs against the exact registration and version first. Never pass
//! browser RPC traffic here. Set local role service_role in a fresh transaction,
//! pass the worker's configured installation and commit only on success.
use super::{
    ReadError, arguments,
    canonical::canonical,
    lti::{origin, setup::https},
    period::{stamp, utc},
};
use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Postgres, Row, Transaction, postgres::PgRow};
mod ags;
mod assertion;
mod protocol;
pub use protocol::{project_protocol, project_protocol_value};
mod roster;
mod roster_input;
pub use roster_input::{parse_roster_query, roster_input};
mod staging;
pub use ags::{AgsRequest, execute_ags, lti_ags_service};
pub use roster::{
    ResourceMemberships, lti_course_memberships, lti_resource_memberships,
    lti_resource_memberships_typed,
};
pub use staging::{
    Receive, Register, lti_complete_dynamic_registration, receive, receive_lti_deep_link, register,
};

#[derive(Debug)]
pub enum WorkerError {
    Missing,
    Request(ReadError),
}
impl WorkerError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Missing => "PT404",
            Self::Request(ReadError::BadRequest) => "22023",
            Self::Request(ReadError::Denied) => "42501",
            Self::Request(ReadError::Conflict) => "40001",
            _ => "XX000",
        }
    }
}
impl From<sqlx::Error> for WorkerError {
    fn from(e: sqlx::Error) -> Self {
        Self::Request(e.into())
    }
}
impl From<ReadError> for WorkerError {
    fn from(e: ReadError) -> Self {
        Self::Request(e)
    }
}
type Result<T> = std::result::Result<T, WorkerError>;
const BAD: WorkerError = WorkerError::Request(ReadError::BadRequest);
const DENIED: WorkerError = WorkerError::Request(ReadError::Denied);
const INVALID: WorkerError = WorkerError::Request(ReadError::Invalid);
const ROSTER: &str = "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
const AGS: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/";
fn allowed(scope: &str, roster: bool, grades: bool) -> bool {
    (roster && scope == ROSTER) || (grades && crate::lti_ags::AGS_SCOPES.contains(&scope))
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn proof(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn valid_title(s: &str, n: usize) -> bool {
    (1..=n).contains(&s.trim_matches(' ').chars().count()) && !s.chars().any(char::is_control)
}
fn date(s: &str) -> Result<jiff::Timestamp> {
    s.parse().map_err(|_| BAD)
}
async fn scope(
    db: &mut PgConnection,
    installation: &str,
    operation: &str,
    deployment: Option<&str>,
    token: Option<&str>,
    client: Option<&str>,
) -> Result<jiff::Timestamp> {
    if token.is_some_and(|s| !proof(s)) {
        return Err(DENIED);
    }
    sqlx::query("select set_config('luminovia.lti_installation',$1,true),set_config('luminovia.lti_operation',$2,true),
        set_config('luminovia.lti_deployment',$3,true),set_config('luminovia.lti_proof',$4,true),
        set_config('luminovia.lti_client',$5,true),set_config('luminovia.lti_item','',true),set_config('luminovia.lti_subject','',true),set_config('TimeZone','UTC',true)")
        .bind(id(installation)?).bind(operation).bind(deployment.map(id).transpose()?.unwrap_or_default())
        .bind(token.map(hash).unwrap_or_default()).bind(client.unwrap_or_default()).execute(&mut *db).await?;
    sqlx::query("select 1 from private.lw_identity for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(jiff::Timestamp::now())
}
async fn tool(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query("select id::text,version,context_id::text,target_uri,ags_enabled,nrps_enabled,deep_link_uri is not null picker from private.lw_tool for share")
    .fetch_optional(db).await?.ok_or(DENIED)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(untagged)]
pub enum Registration {
    Verify {
        p_assertion: String,
        p_audience: String,
    },
    Lookup {
        p_client_id: String,
        p_deployment: Option<String>,
    },
}
pub async fn lti_service_registration(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    registration(tx, installation, arguments(body).ok_or(BAD)?).await
}
pub async fn registration(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    request: Registration,
) -> Result<Value> {
    match request {
        Registration::Verify {
            p_assertion,
            p_audience,
        } => assertion::verify(tx, installation, &p_assertion, &p_audience).await,
        Registration::Lookup {
            p_client_id,
            p_deployment,
        } => lookup(tx, installation, &p_client_id, p_deployment.as_deref()).await,
    }
}

async fn lookup(
    db: &mut PgConnection,
    installation: &str,
    client: &str,
    deployment: Option<&str>,
) -> Result<Value> {
    scope(db, installation, "lookup", deployment, None, Some(client)).await?;
    let rows =
        sqlx::query("select id::text,version,tool_public_key::text from private.lw_tool limit 2")
            .fetch_all(db)
            .await?;
    let [r] = rows.as_slice() else {
        return Ok(Value::Null);
    };
    Ok(
        json!({"id":text(r,"id")?,"version":r.try_get::<i32,_>("version")?,"key":parse(text(r,"tool_public_key")?)?}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub p_deployment: String,
    pub p_version: i32,
    pub p_assertion_id: String,
    pub p_assertion_expiry: String,
    pub p_scopes: Vec<String>,
    #[serde(default)]
    pub p_token_response: bool,
}
pub async fn lti_issue_service_token(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    issue(tx, installation, arguments(body).ok_or(BAD)?).await
}
pub async fn issue(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    s: Issue,
) -> Result<Value> {
    let db = &mut **tx;
    let now = scope(db, installation, "issue", Some(&s.p_deployment), None, None).await?;
    let expiry = date(&s.p_assertion_expiry)?;
    if !(1..=255).contains(&s.p_assertion_id.chars().count())
        || expiry <= now
        || expiry.as_microsecond() - now.as_microsecond() > 360_000_000
        || !(1..=5).contains(&s.p_scopes.len())
        || s.p_scopes.iter().any(|a| !allowed(a, true, true))
    {
        return Err(BAD);
    }
    let t=sqlx::query("select id::text,version,nrps_enabled,ags_enabled,registration_scopes from private.lw_tool for update")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let roster = t.try_get("nrps_enabled")?;
    let grades = t.try_get("ags_enabled")?;
    let granted: Option<Vec<String>> = t.try_get("registration_scopes")?;
    if t.try_get::<i32, _>("version")? != s.p_version
        || s.p_scopes.iter().any(|a| {
            !allowed(a, roster, grades) || granted.as_ref().is_some_and(|g| !g.contains(a))
        })
    {
        return Err(DENIED);
    }
    let registration = text(&t, "id")?;
    sqlx::query("delete from private.lw_assertions where expires_at<=$1::text::timestamptz")
        .bind(utc(now))
        .execute(&mut *db)
        .await?;
    sqlx::query("delete from private.lw_tokens where expires_at<=$1::text::timestamptz or registration_version<>$2").bind(utc(now)).bind(s.p_version).execute(&mut *db).await?;
    if sqlx::query("insert into private.lw_assertions select $1::text::uuid,$2,$3::text::timestamptz where $3::text::timestamptz>clock_timestamp() on conflict do nothing")
        .bind(registration).bind(s.p_assertion_id).bind(utc(expiry)).execute(&mut *db).await?.rows_affected()!=1{return Err(DENIED)}
    let mut entropy = [0u8; 32];
    getrandom::fill(&mut entropy).map_err(|_| INVALID)?;
    let token = format!("{:x}", Sha256::digest(entropy));
    const TOKEN_SECONDS: i64 = 300;
    let end = now
        .checked_add(jiff::SignedDuration::from_secs(TOKEN_SECONDS))
        .map_err(|_| INVALID)?;
    sqlx::query("insert into private.lw_tokens(token_hash,registration_id,registration_version,scopes,expires_at)
        values($1,$2::text::uuid,$3,$4,$5::text::timestamptz)")
        .bind(Sha256::digest(token.as_bytes()).to_vec()).bind(registration).bind(s.p_version).bind(&s.p_scopes).bind(utc(end)).execute(db).await?;
    if s.p_token_response {
        let elapsed = jiff::Timestamp::now().as_microsecond() - now.as_microsecond();
        let remaining = TOKEN_SECONDS - elapsed.max(0) / 1_000_000;
        if remaining <= 0 {
            return Err(DENIED);
        }
        return Ok(json!({
            "access_token": token,
            "token_type": "Bearer",
            "expires_in": remaining,
            "scope": s.p_scopes.join(" "),
        }));
    }
    Ok(Value::String(token))
}
