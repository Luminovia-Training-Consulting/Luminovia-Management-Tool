//! Session-bound LTI launch and registration grants. Signing, service
//! authorization, callbacks and token redemption stay on the service side.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    lti::{
        origin,
        setup::{https, jwk},
    },
    parse_uuid_bytes,
    period::{stamp, utc},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod consume;
mod prepare;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 LAUNCHES_ROUTES,LaunchesRequest,launches;
 Launch(prepare::Launch),"prepare_lti_launch",true,prepare::launch;
 Placement(prepare::Placement),"prepare_lti_placement",true,prepare::placement;
 Consume(consume::Authorization),"consume_lti_launch",true,consume::consume;
 Begin(prepare::Registration),"lti_begin_dynamic_registration",true,prepare::registration;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, key: &str) -> Result<&'a str> {
    Ok(r.try_get(key)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get(key)?)
}
fn optional<'a>(r: &'a PgRow, key: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(key)?)
}
fn secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| ReadError::Unavailable)?;
    let mut token = String::with_capacity(64);
    use std::fmt::Write;
    for b in bytes {
        write!(&mut token, "{b:02x}").map_err(|_| INVALID)?;
    }
    Ok(token)
}
fn hash(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}
async fn expires(db: &mut PgConnection, minutes: i64) -> Result<String> {
    let now: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(db)
        .await?;
    let end = stamp(&now)?
        .checked_add(jiff::SignedDuration::from_secs(minutes * 60))
        .map_err(|_| INVALID)?;
    Ok(utc(end))
}
fn provider(s: &str) -> Result<String> {
    origin(s).map(|host| format!("https://{host}")).ok_or(BAD)
}
async fn require(db: &mut PgConnection, sql: &'static str) -> Result<()> {
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn lock(db: &mut PgConnection, dynamic: bool) -> Result<()> {
    let internal: bool = sqlx::query_scalar("select edition='internal' from private.launch_scope")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !internal {
        require(
            db,
            "select singleton from private.launch_lock_identity for share",
        )
        .await?;
    }
    require(
        db,
        "select id from private.launch_lock_run for no key update",
    )
    .await?;
    if internal {
        require(
            db,
            "select singleton from private.launch_lock_platform for share",
        )
        .await?;
    }
    require(db, "select id from private.launch_lock_company for share").await?;
    if internal && dynamic {
        require(
            db,
            "select organisation_id from private.launch_lock_premium for share",
        )
        .await?;
    }
    if !dynamic {
        require(db, "select id from private.launch_lock_account for share").await?;
    }
    require(db, "select id from private.launch_lock_profile for share").await?;
    sqlx::query("select role from private.launch_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    if !dynamic {
        sqlx::query("select organisation_id from private.launch_lock_client for share")
            .fetch_all(&mut *db)
            .await?;
        require(db, "select id from private.launch_lock_tool for share").await?;
    }
    Ok(())
}

async fn tool(db: &mut PgConnection) -> Result<PgRow> {
    lock(db, false).await?;
    sqlx::query("select id::text,version::int,client_id,login_uri,target_uri,redirect_uri,context_id::text,deep_link_uri,pinned,ags_enabled,nrps_enabled,
 to_jsonb(registration_scopes)::text as scopes,premium,manager,teacher,learner,portal_origin,resource_link_id::text from private.launch_registration")
 .fetch_optional(db).await?.ok_or(DENIED)
}
struct Placement {
    role: &'static str,
    target: String,
    custom: Option<Value>,
}
async fn resolve(
    db: &mut PgConnection,
    tool: &PgRow,
    portal: Option<&str>,
    link: Option<&str>,
) -> Result<Placement> {
    if !flag(tool, "premium")? && (portal.is_some() || link.is_some()) {
        return Err(DENIED);
    }
    let teacher = flag(tool, "teacher")?;
    if portal.is_some() {
        if link.is_some() || !(teacher || flag(tool, "manager")?) || !flag(tool, "pinned")? {
            return Err(DENIED);
        }
        return Ok(Placement {
            role: "Instructor",
            target: optional(tool, "deep_link_uri")?.ok_or(DENIED)?.to_owned(),
            custom: None,
        });
    }
    let role = if teacher {
        "Instructor"
    } else if flag(tool, "learner")? {
        "Learner"
    } else {
        return Err(DENIED);
    };
    let target = text(tool, "target_uri")?;
    let Some(link) = link else {
        return Ok(Placement {
            role,
            target: target.to_owned(),
            custom: None,
        });
    };
    let row=sqlx::query("select target_uri,custom::text from private.launch_lock_link where id=$1::text::uuid for share")
 .bind(link).fetch_optional(db).await?.ok_or(DENIED)?;
    let uri = text(&row, "target_uri")?;
    if origin(uri).ok_or(DENIED)? != origin(target).ok_or(DENIED)? {
        return Err(DENIED);
    }
    let custom = optional(&row, "custom")?
        .map(serde_json::from_str::<Value>)
        .transpose()
        .map_err(|_| INVALID)?;
    Ok(Placement {
        role,
        target: uri.to_owned(),
        custom,
    })
}
