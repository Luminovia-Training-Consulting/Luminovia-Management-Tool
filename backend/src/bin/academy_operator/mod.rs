use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::io::Read;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
mod access;
mod administrator;
mod first_profile;
pub(super) mod inventory;
mod licence;
mod status;
mod verify;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn require(ok: bool) -> Result<()> {
    if !ok {
        return Err("academy_operator_rejected".into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    action: String,
    installation_id: String,
    edition: String,
    release_commit: String,
    envelope: String,
    previous_envelope: Option<String>,
    first_administrator: Option<String>,
    first_profile: Option<String>,
    brand: Option<Brand>,
    enabled: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brand {
    name: String,
    short_name: String,
    theme_color: String,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Terms {
    installation_id: String,
    edition: String,
    release_commit: String,
    issued_at: String,
    starts_at: String,
    expires_at: String,
    grace_until: String,
    modules: [String; 1],
    limits: Limits,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    seat_count: i64,
    storage_bytes: i64,
    api_requests_per_minute: i64,
}

// Field order is part of the vendor's v1 signed JSON wire format.
pub(super) fn planned_terms(value: Value) -> Option<String> {
    let terms: Terms = serde_json::from_value(value).ok()?;
    verify::validate_terms(&terms).ok()?;
    serde_json::to_string(&terms).ok()
}

pub(super) fn quota_state(used: i64, limit: i64) -> &'static str {
    if used < limit {
        "available"
    } else if used == limit {
        "at_capacity"
    } else {
        "over_capacity"
    }
}

fn input() -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    std::io::stdin().take(65537).read_to_end(&mut buf)?;
    require(buf.len() <= 65536 && buf.iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'{'))?;
    Ok(buf)
}

/// Validate the exact JSON that the vendor will sign. No private key,
/// access to the registry or database connection is required.
pub(super) fn inspect_terms() -> Result<Value> {
    let bytes = input()?;
    require(bytes.len() <= 12222)?;
    let value: Value = serde_json::from_slice(&bytes)?;
    require(value["limits"].is_object())?;
    let terms: Terms = serde_json::from_slice(&bytes)?;
    let [starts, expires, grace] = verify::validate_terms(&terms)?;
    Ok(json!({"starts":starts,"expires":expires,"grace":grace}))
}

// Offline verification has no database connection or mutation path. The
// supplied observation time is never used for admission to a write.
pub(super) fn offline(renewal: bool) -> Result<Value> {
    offline_request(renewal, &input()?)
}

pub(super) fn offline_request(renewal: bool, bytes: &[u8]) -> Result<Value> {
    require(bytes.len() <= 65536)?;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        installation_id: String,
        edition: String,
        release_commit: String,
        envelope: String,
        previous_envelope: Option<String>,
        observed_ms: i64,
    }
    let req: Request = serde_json::from_slice(bytes)?;
    require(renewal == req.previous_envelope.is_some())?;
    let observed =
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(req.observed_ms) * 1_000_000)?;
    let (t, raw, previous) = verify::signed(&Command {
        action: if renewal { "renew_check" } else { "status" }.into(),
        installation_id: req.installation_id,
        edition: req.edition,
        release_commit: req.release_commit,
        envelope: req.envelope,
        previous_envelope: req.previous_envelope,
        first_administrator: None,
        first_profile: None,
        brand: None,
        enabled: None,
    })?;
    let state = match licence::signed_state(&t, observed)? {
        "scheduled" if renewal => return Err("academy_install_renewal_inactive".into()),
        "scheduled" => "not-yet-valid",
        other => other,
    };
    let terms: Value = serde_json::from_str(&raw)?;
    let mut result = json!({"state":state,"terms":terms});
    if let Some(old) = previous {
        result["previous"] = serde_json::from_str(&old)?;
    }
    Ok(result)
}

pub(super) async fn run() -> Result<Value> {
    require(std::env::args_os().len() == 1)?;
    let buf = input()?;
    let shape: Value = serde_json::from_slice(&buf)?;
    require(shape.get("brand").is_none_or(Value::is_object))?;
    let cmd: Command = serde_json::from_slice(&buf)?;
    if shape.get("first_profile").is_some() {
        require(
            cmd.action == "prepare"
                && cmd.first_administrator.is_some()
                && cmd.first_profile.is_some(),
        )?;
    }
    let (terms, raw, previous) = verify::signed(&cmd)?;
    let socket = std::env::var("PGHOST")?;
    let name = std::env::var("PGDATABASE")?;
    let user = std::env::var("PGUSER")?;
    require(
        socket.starts_with('/') && !socket.contains(',') && !name.is_empty() && !user.is_empty(),
    )?;
    for key in ["PGHOSTADDR", "PGOPTIONS", "PGSERVICE"] {
        require(std::env::var_os(key).is_none())?;
    }
    let port = match std::env::var("PGPORT") {
        Ok(value) => value.parse::<u16>()?,
        Err(std::env::VarError::NotPresent) => 5432,
        Err(e) => return Err(e.into()),
    };
    require(port > 0)?;
    let options = PgConnectOptions::new()
        .socket(socket)
        .port(port)
        .database(&name)
        .username(&user)
        .application_name("luminovia-academy");
    let mut connection = PgConnection::connect_with(&options).await?;
    let mut tx = connection.begin().await?;
    let read_only = matches!(cmd.action.as_str(), "status" | "exact_status" | "inventory");
    if read_only {
        sqlx::query("set transaction isolation level repeatable read, read only")
            .execute(&mut *tx)
            .await?;
    }
    for sql in [
        "set local search_path=''",
        "set local time zone 'UTC'",
        "set local datestyle='ISO, YMD'",
        "set local lock_timeout='5s'",
        "set local statement_timeout='15s'",
        "set local idle_in_transaction_session_timeout='15s'",
        "set local row_security=off",
    ] {
        sqlx::query(sql).execute(&mut *tx).await?;
    }
    let db = &mut *tx;
    sqlx::query("select 1 where current_database()=$1 and session_user::text=$2 and current_user=session_user and inet_server_addr() is null and current_setting('session_replication_role')='origin'")
 .bind(&name).bind(&user).fetch_optional(&mut *db).await?.ok_or("target")?;
    if read_only {
        let exact = (cmd.action != "status").then_some(raw.as_str());
        let receipt = status::read(db, &terms, exact, cmd.action == "inventory").await?;
        tx.commit().await?;
        return Ok(receipt);
    }
    let pin=sqlx::query("select installation_id::text,edition from private.installation_identity where singleton for update").fetch_one(&mut *db).await?;
    if pin.try_get::<&str, _>("edition")? == "internal" {
        require(cmd.action == "prepare")?;
        licence::pin(db, &terms).await?;
    } else {
        require(
            pin.try_get::<&str, _>("installation_id")? == terms.installation_id
                && pin.try_get::<&str, _>("edition")? == terms.edition,
        )?;
    }
    let out = match cmd.action.as_str() {
        "prepare" => {
            licence::active(&terms)?;
            licence::apply(db, &terms, &raw, None, false).await?;
            if let Some(brand) = cmd.brand.as_ref() {
                access::pin_brand(db, &terms, brand).await?;
            }
            if let Some(id) = cmd.first_administrator.as_deref() {
                administrator::bootstrap(db, &terms, id, cmd.first_profile.as_deref()).await?;
            }
            licence::prepared(db, &terms, cmd.first_administrator.as_deref()).await?
        }
        "renew" | "renew_check" => {
            licence::apply(
                db,
                &terms,
                &raw,
                Some(previous.as_deref().ok_or("previous")?),
                cmd.action == "renew_check",
            )
            .await?;
            json!({"installation_id":terms.installation_id,"edition":terms.edition,"release_commit":terms.release_commit,"renewed":true})
        }
        "access" => {
            access::configure(
                db,
                &terms,
                cmd.enabled.ok_or("enabled")?,
                cmd.brand.as_ref(),
            )
            .await?
        }
        _ => return Err("operation".into()),
    };
    // Leave deactivation and idempotent renewal receipts available after expiry.
    if cmd.action == "prepare" || (cmd.action == "access" && cmd.enabled == Some(true)) {
        licence::active(&terms)?;
    }
    tx.commit().await?;
    Ok(out)
}
