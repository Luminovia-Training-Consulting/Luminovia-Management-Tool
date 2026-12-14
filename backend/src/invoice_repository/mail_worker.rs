//! Trusted relay only. Begin one transaction per call and SET LOCAL ROLE
//! service_role using the installation's dedicated mail worker login. Commit
//! the lease/claim before touching the network. Never log transport secrets.
use super::{ReadError, parse_uuid_bytes};
use serde_json::json;
use sqlx::{PgConnection, Postgres, Row, Transaction};
use zeroize::Zeroizing;
mod prepare;
pub(super) mod recipient;
pub use prepare::{
    authorize_academy_notification_email, prepare_notification_email, prepare_notification_push,
};
mod execute;
mod reminders;
pub use execute::execute;
mod outbox;
pub use outbox::{
    Lease, finish_notification_email, finish_notification_push, lease_notification_emails,
    lease_notification_push,
};
type Tx<'a> = Transaction<'a, Postgres>;
type Result<T> = std::result::Result<T, ReadError>;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;

fn after(now: jiff::Timestamp, seconds: i32) -> Result<String> {
    super::period::deadline(now, i64::from(seconds))
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
async fn scope(
    db: &mut PgConnection,
    installation: &str,
    op: &str,
    target: Option<&str>,
    token: Option<&str>,
) -> Result<bool> {
    sqlx::query("select set_config('luminovia.relay_installation',$1,true),set_config('luminovia.relay_operation',$2,true),
 set_config('luminovia.relay_target',$3,true),set_config('luminovia.relay_token',$4,true)
 where current_user='service_role' and current_setting('role',true)='service_role'")
 .bind(id(installation)?).bind(op).bind(target.map(id).transpose()?.unwrap_or_default()).bind(token.map(id).transpose()?.unwrap_or_default())
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let r=sqlx::query("select internal,starts_at::text,expires_at::text,grace_until::text,
 statement_timestamp()::text observed,coalesce(release_matches,false) matching from private.relay_scope")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let internal: bool = r.try_get("internal")?;
    if !internal {
        let period = if r.try_get::<bool, _>("matching")? {
            super::portal::licence_period(&r)?
        } else {
            "unlicensed"
        };
        // Only status, never credentials, crosses the worker boundary. Credential
        // access independently rechecks expiry and release on every statement.
        sqlx::query("select set_config('luminovia.relay_period',$1,true)")
            .bind(period)
            .execute(db)
            .await?;
    }
    Ok(internal)
}

// No Debug or Serialize for credential-bearing types.
pub struct Transport {
    pub version: i32,
    pub host: String,
    pub port: i32,
    pub security: String,
    pub sender_email: Option<String>,
    pub sender_name: Option<String>,
    pub username: Zeroizing<String>,
    pub password: Zeroizing<String>,
}
pub enum DeliveryTransport {
    Enabled(Transport),
    Disabled { version: i32 },
}
pub enum TestClaim {
    Running {
        protocol: String,
        transport: Transport,
    },
    Failed {
        error_code: &'static str,
    },
}

async fn credentials(db: &mut PgConnection) -> Result<Option<Transport>> {
    let Some(r)=sqlx::query("select version::int,host,port::int,security,sender_email,sender_name,username,password from private.relay_credentials")
 .fetch_optional(db).await? else{return Ok(None)};
    Ok(Some(Transport {
        version: r.try_get("version")?,
        host: r.try_get("host")?,
        port: r.try_get("port")?,
        security: r.try_get("security")?,
        sender_email: r.try_get("sender_email")?,
        sender_name: r.try_get("sender_name")?,
        username: Zeroizing::new(r.try_get("username")?),
        password: Zeroizing::new(r.try_get("password")?),
    }))
}
pub async fn get_mail_delivery_transport(
    tx: &mut Tx<'_>,
    installation: &str,
) -> Result<DeliveryTransport> {
    scope(tx, installation, "transport", None, None).await?;
    if let Some(t) = credentials(tx).await? {
        return Ok(DeliveryTransport::Enabled(t));
    }
    let version = sqlx::query_scalar("select version::int from private.relay_config")
        .fetch_one(&mut **tx)
        .await?;
    Ok(DeliveryTransport::Disabled { version })
}

async fn failed(db: &mut PgConnection, error_code: &'static str) -> Result<TestClaim> {
    sqlx::query("update private.relay_test set status='failed',error_code=$1,finished_at=now()")
        .bind(error_code)
        .execute(db)
        .await?;
    Ok(TestClaim::Failed { error_code })
}
pub async fn claim_mail_connection_test(
    tx: &mut Tx<'_>,
    installation: &str,
    test_id: &str,
) -> Result<TestClaim> {
    let internal = scope(tx, installation, "claim", Some(test_id), None).await?;
    if !internal {
        sqlx::query("select singleton from private.relay_installation for share")
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(DENIED)?;
    }
    let Some((protocol,version))=sqlx::query_as::<_,(String,i32)>("select protocol::text,settings_version::int from private.relay_test where status='pending' and expires_at>now() for update").fetch_optional(&mut **tx).await? else{return Ok(TestClaim::Failed{error_code:"configuration_changed"})};
    if !internal {
        sqlx::query("select id from private.relay_profile for share")
            .execute(&mut **tx)
            .await?;
        sqlx::query("select role from private.relay_roles order by role for share")
            .execute(&mut **tx)
            .await?;
        if protocol!="smtp"||sqlx::query("select id from private.relay_admin where exists(select from private.relay_scope where licence='active')").fetch_optional(&mut **tx).await?.is_none(){return failed(tx,"configuration_changed").await}
    }
    let (current, smtp, imap): (i32, bool, bool) =
        sqlx::query_as("select version::int,smtp_enabled,imap_enabled from private.relay_config")
            .fetch_one(&mut **tx)
            .await?;
    if version != current {
        return failed(tx, "configuration_changed").await;
    }
    if !match protocol.as_str() {
        "smtp" => smtp,
        "imap" => imap,
        _ => false,
    } {
        return failed(tx, "configuration_unavailable").await;
    }
    sqlx::query("update private.relay_test set status='running'")
        .execute(&mut **tx)
        .await?;
    let Some(transport) = credentials(tx).await? else {
        return failed(tx, "configuration_unavailable").await;
    };
    Ok(TestClaim::Running {
        protocol,
        transport,
    })
}

pub async fn complete_mail_connection_test(
    tx: &mut Tx<'_>,
    installation: &str,
    test_id: &str,
    success: bool,
    error: Option<&str>,
) -> Result<bool> {
    scope(tx, installation, "complete", Some(test_id), None).await?;
    if !matches!(
        (success, error),
        (true, None)
            | (
                false,
                Some(
                    "connect_failed"
                        | "tls_failed"
                        | "authentication_failed"
                        | "protocol_failed"
                        | "timeout"
                        | "configuration_changed"
                        | "configuration_unavailable"
                )
            )
    ) {
        return Err(BAD);
    }
    let Some((actor,version,protocol))=sqlx::query_as::<_,(String,i32,String)>("select requested_by::text,settings_version::int,protocol::text from private.relay_test where status='running' for update").fetch_optional(&mut **tx).await? else{return Ok(false)};
    let current: i32 = sqlx::query_scalar("select version::int from private.relay_config")
        .fetch_one(&mut **tx)
        .await?;
    let error = if version != current {
        Some("configuration_changed")
    } else {
        error
    };
    let status = if error.is_none() {
        "succeeded"
    } else {
        "failed"
    };
    sqlx::query("update private.relay_test set status=$1,error_code=$2,finished_at=now()")
        .bind(status)
        .bind(error)
        .execute(&mut **tx)
        .await?;
    sqlx::query("insert into private.relay_audit(actor_id,settings_version,action,details) values($1::text::uuid,$2,$3,$4::text::jsonb)")
 .bind(actor).bind(version).bind(format!("{protocol}_tested")).bind(json!({"status":status,"error_code":error}).to_string()).execute(&mut **tx).await?;
    Ok(error.is_none())
}

pub async fn record_auth_mail_activity(
    tx: &mut Tx<'_>,
    installation: &str,
    outcome: &str,
) -> Result<()> {
    scope(tx, installation, "activity", None, None).await?;
    if !matches!(outcome, "accepted" | "failed" | "uncertain") {
        return Err(BAD);
    }
    sqlx::query("insert into private.relay_activity(id,action,created_at) values(gen_random_uuid(),$1,clock_timestamp())")
 .bind(format!("mail.auth.{outcome}")).execute(&mut **tx).await?;
    Ok(())
}
