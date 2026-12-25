//! Trusted relay only. Begin one transaction per call and SET LOCAL ROLE
//! service_role using the installation's dedicated mail worker login. Commit
//! the lease/claim before touching the network. Never log transport secrets.
use super::{ReadError, parse_uuid_bytes};
use serde_json::json;
use sqlx::{PgConnection, Postgres, Row, Transaction};
use zeroize::Zeroizing;
mod prepare;
mod transition_dao;
pub use transition_dao::{RelaySignatures, relay_signatures};
pub(super) mod recipient;
mod wire_read_dao;
pub use prepare::{
    authorize_academy_notification_email, prepare_notification_email, prepare_notification_push,
};
mod execute {
    //! Strict wire adapter for the authenticated mail Unix socket only.
    //! The caller owns commit/rollback. Never expose this adapter over HTTP.
    use super::super::{InvoiceRepository, arguments};
    use super::*;
    use serde::Deserialize;
    use serde_json::Value;

    macro_rules! params{
 ($name:ident{$($field:ident:$ty:ty),*})=>{
 #[derive(Deserialize)]
 #[serde(deny_unknown_fields)]
 struct $name{$($field:$ty),*}
 };
}
    params!(Empty {});
    params!(Claim { p_test_id: String });
    params!(Complete {
        p_test_id: String,
        p_success: bool,
        p_error_code: Value
    });
    params!(Activity { p_outcome: String });
    params!(Prepare {
        p_id: String,
        p_lease_token: String
    });
    params!(Authorize {
        p_id: String,
        p_lease_token: String,
        p_recipient: String,
        p_transport_version: i32
    });
    params!(Finish{p_id:String,p_lease_token:String,p_outcome:String,p_error_code:Option<String>});
    params!(PushFinish{p_id:String,p_lease_token:String,p_outcome:String,p_error_code:Option<String>,p_retry_after:Option<i32>});

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Batch {
        #[serde(default = "default_limit")]
        p_limit: i32,
    }
    fn default_limit() -> i32 {
        20
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Refresh {
        #[serde(default = "default_refresh")]
        p_limit: i32,
    }
    fn default_refresh() -> i32 {
        100
    }

    fn secret(t: Transport, protocol: Option<String>) -> Value {
        let mut value = json!({"host":t.host,"port":t.port,"security":t.security});
        if protocol.as_deref() != Some("imap") {
            value["sender_email"] = json!(t.sender_email)
        }
        if let Some(protocol) = protocol {
            value["protocol"] = json!(protocol);
            value["status"] = json!("running");
        } else {
            value["enabled"] = Value::Bool(true);
            value["version"] = json!(t.version);
            value["sender_name"] = json!(t.sender_name);
        }
        value["username"] = Value::String(t.username.as_str().to_owned());
        value["password"] = Value::String(t.password.as_str().to_owned());
        value
    }

    pub async fn execute(
        tx: &mut Tx<'_>,
        installation: &str,
        path: &str,
        body: &[u8],
        reader: &InvoiceRepository,
    ) -> Result<Value> {
        if body.len() > 8192 {
            return Err(BAD);
        }
        macro_rules! read {
            ($ty:ty) => {
                arguments::<$ty>(body).ok_or(BAD)?
            };
        }
        let name = path.strip_prefix("/rest/v1/rpc/").ok_or(DENIED)?;
        Ok(match name {
            "mail_worker_health" => {
                read!(Empty);
                scope(tx, installation, "health", None, None).await?;
                Value::Bool(true)
            }
            "get_mail_delivery_transport" => {
                read!(Empty);
                match get_mail_delivery_transport(tx, installation).await? {
                    DeliveryTransport::Disabled { version } => {
                        json!({"enabled":false,"version":version})
                    }
                    DeliveryTransport::Enabled(t) => secret(t, None),
                }
            }
            "claim_mail_connection_test" => {
                match claim_mail_connection_test(tx, installation, &read!(Claim).p_test_id).await? {
                    TestClaim::Failed { error_code } => {
                        json!({"status":"failed","error_code":error_code})
                    }
                    TestClaim::Running {
                        protocol,
                        transport,
                    } => secret(transport, Some(protocol)),
                }
            }
            "complete_mail_connection_test" => {
                let p = read!(Complete);
                let code = match &p.p_error_code {
                    Value::Null => None,
                    Value::String(s) => Some(s.as_str()),
                    _ => return Err(BAD),
                };
                Value::Bool(
                    complete_mail_connection_test(
                        tx,
                        installation,
                        &p.p_test_id,
                        p.p_success,
                        code,
                    )
                    .await?,
                )
            }
            "record_auth_mail_activity" => {
                record_auth_mail_activity(tx, installation, &read!(Activity).p_outcome).await?;
                Value::Null
            }
            "authorize_academy_notification_email" => {
                let p = read!(Authorize);
                Value::Bool(
                    authorize_academy_notification_email(
                        tx,
                        installation,
                        &p.p_id,
                        &p.p_lease_token,
                        &p.p_recipient,
                        p.p_transport_version,
                        reader,
                    )
                    .await?,
                )
            }
            "refresh_notification_reminders" | "refresh_push_reminders" => {
                json!(
                    reminders::refresh(
                        tx,
                        installation,
                        reader,
                        read!(Refresh).p_limit,
                        name == "refresh_push_reminders"
                    )
                    .await?
                )
            }
            "lease_notification_emails" | "lease_notification_push" => {
                let limit = read!(Batch).p_limit;
                let leases = if name == "lease_notification_push" {
                    lease_notification_push(tx, installation, limit).await?
                } else {
                    lease_notification_emails(tx, installation, limit).await?
                };
                Value::Array(
                    leases
                        .into_iter()
                        .map(|l| json!({"id":l.id,"lease_token":l.lease_token}))
                        .collect(),
                )
            }
            "prepare_notification_email" | "prepare_notification_push" => {
                let p = read!(Prepare);
                let item = if name == "prepare_notification_push" {
                    prepare_notification_push(tx, installation, &p.p_id, &p.p_lease_token, reader)
                        .await?
                } else {
                    prepare_notification_email(tx, installation, &p.p_id, &p.p_lease_token, reader)
                        .await?
                };
                item.unwrap_or(Value::Null)
            }
            "finish_notification_email" => {
                let p = read!(Finish);
                Value::Bool(
                    finish_notification_email(
                        tx,
                        installation,
                        &p.p_id,
                        &p.p_lease_token,
                        &p.p_outcome,
                        p.p_error_code.as_deref(),
                    )
                    .await?,
                )
            }
            "finish_notification_push" => {
                let p = read!(PushFinish);
                Value::Bool(
                    finish_notification_push(
                        tx,
                        installation,
                        &p.p_id,
                        &p.p_lease_token,
                        &p.p_outcome,
                        p.p_error_code.as_deref(),
                        p.p_retry_after,
                    )
                    .await?,
                )
            }
            _ => return Err(DENIED),
        })
    }
}
mod reminder_delivery;
pub use reminder_delivery::RelayChannel;
mod reminders;
pub use execute::execute;
pub use reminders::reminder_signature;
mod outbox;
pub use outbox::{
    Lease, disable_signature, finish_notification_email, finish_notification_push,
    lease_notification_emails, lease_notification_push,
};
type Tx<'a> = Transaction<'a, Postgres>;
type Result<T> = std::result::Result<T, ReadError>;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;

/// Internal installations predate per-account channel choices. Version
/// one is the only preference snapshot that can inherit a role default.
/// Academy delivery requires explicit opt-in and never uses this fallback.
pub(super) fn email_enabled(explicit: bool, version: Option<i32>, operational: bool) -> bool {
    explicit || (version == Some(1) && operational)
}

fn operational(roles: &[String]) -> bool {
    roles.iter().any(|role| {
        matches!(
            role.as_str(),
            "owner" | "admin" | "management" | "lecturer" | "senior_lecturer" | "client"
        )
    })
}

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
    worker_context!(&mut *db,
        "relay_installation" => id(installation)?,
        "relay_operation" => op,
        "relay_target" => target.map(id).transpose()?.unwrap_or_default(),
        "relay_token" => token.map(id).transpose()?.unwrap_or_default(),
    )
    .await?
    .ok_or(DENIED)?;
    let r = crate::invoice_repository::projection_dao::relay_scope()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let internal: bool = r.try_get("internal")?;
    if !internal {
        let period = if r.try_get::<Option<bool>, _>("matching")? == Some(true) {
            super::portal::licence_period(&r)?
        } else {
            "unlicensed"
        };
        // Only status, never credentials, crosses the worker boundary. Credential
        // access independently rechecks expiry and release on every statement.
        local_context!(db, "relay_period" => period).await?;
    }
    Ok(internal)
}

/// The scoped views still enforce credential access independently. The
/// worker decides whether an Academy delivery may enter the queue.
async fn academy_mail_enabled(db: &mut PgConnection) -> Result<bool> {
    let Some(row) = wire_read_dao::academy_config(db).await? else {
        return Ok(false);
    };
    Ok(row.try_get::<Option<&str>, _>("licence")? == Some("active")
        && row.try_get::<Option<&str>, _>("release_commit")?.is_some()
        && row.try_get::<Option<bool>, _>("smtp_enabled")? == Some(true)
        && row.try_get::<Option<bool>, _>("configured")? == Some(true))
}

// Only for a single target already scoped by message ID and lease token.
// Never use the batch leasing scope here.
struct DeliveryState {
    state: String,
    now: jiff::Timestamp,
    until: Option<jiff::Timestamp>,
    attempts: i32,
    last: Option<String>,
    release_bound: bool,
    authorized: bool,
}
impl DeliveryState {
    fn active(&self, expected: &str) -> bool {
        self.state == expected && self.until.is_some_and(|end| end > self.now)
    }
}

async fn lock_delivery(db: &mut PgConnection, push: bool) -> Result<Option<DeliveryState>> {
    let Some(row) = wire_read_dao::lock_delivery(db, push).await? else {
        return Ok(None);
    };
    Ok(Some(DeliveryState {
        state: row.try_get("state")?,
        now: jiff::Timestamp::now(),
        until: row
            .try_get::<Option<&str>, _>("lease_until")?
            .map(super::period::stamp)
            .transpose()?,
        attempts: row.try_get("attempts")?,
        last: row.try_get("last_outcome")?,
        release_bound: !push
            && row
                .try_get::<Option<&str>, _>("academy_release_commit")?
                .is_some(),
        authorized: !push
            && row
                .try_get::<Option<&str>, _>("academy_authorized_at")?
                .is_some(),
    }))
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
    let Some(r) = crate::invoice_repository::projection_dao::relay_credentials()
        .row_optional(db)
        .await?
    else {
        return Ok(None);
    };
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
    let version = crate::invoice_repository::projection_dao::relay_config()
        .scalar_one(tx)
        .await?;
    Ok(DeliveryTransport::Disabled { version })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClaimDisposition {
    Claim,
    FailTimeout,
    Unavailable,
}

fn classify_claim(status: &str, expired: bool) -> ClaimDisposition {
    match (status, expired) {
        ("pending", false) => ClaimDisposition::Claim,
        ("pending" | "running", true) => ClaimDisposition::FailTimeout,
        _ => ClaimDisposition::Unavailable,
    }
}

async fn failed(db: &mut PgConnection, error_code: &'static str) -> Result<TestClaim> {
    wire_read_dao::fail_test(db, error_code, jiff::Timestamp::now().to_string()).await?;
    Ok(TestClaim::Failed { error_code })
}
pub async fn claim_mail_connection_test(
    tx: &mut Tx<'_>,
    installation: &str,
    test_id: &str,
) -> Result<TestClaim> {
    let internal = scope(tx, installation, "claim", Some(test_id), None).await?;
    if !internal {
        crate::invoice_repository::row_dao::relay_installation()
            .optional(tx)
            .await?
            .ok_or(DENIED)?;
    }
    let candidate = crate::invoice_repository::projection_dao::relay_test()
        .row_optional(tx)
        .await?;
    let unavailable = || TestClaim::Failed {
        error_code: "configuration_changed",
    };
    let Some(row) = candidate else {
        return Ok(unavailable());
    };
    let expires = row
        .try_get::<Option<&str>, _>("expires_at")?
        .map(super::period::stamp)
        .transpose()?;
    let observed = jiff::Timestamp::now();
    let status = row.try_get::<&str, _>("status")?;
    let expired = expires.is_none_or(|end| end <= observed);
    match classify_claim(status, expired) {
        ClaimDisposition::Claim => {}
        ClaimDisposition::FailTimeout => return failed(tx, "timeout").await,
        ClaimDisposition::Unavailable => return Ok(unavailable()),
    }
    let protocol: String = row.try_get("protocol")?;
    let version: i32 = row.try_get("settings_version")?;
    if !internal {
        crate::invoice_repository::row_dao::relay_profile()
            .drain(tx)
            .await?;
        crate::invoice_repository::row_dao::relay_roles()
            .drain(tx)
            .await?;
        let licence = wire_read_dao::admin_licence(tx).await?.flatten();
        if protocol != "smtp" || licence.as_deref() != Some("active") {
            return failed(tx, "configuration_changed").await;
        }
    }
    let (current, smtp, imap): (i32, bool, bool) =
        crate::invoice_repository::projection_dao::relay_config_by_version()
            .record_one(tx)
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
    wire_read_dao::start_test(tx).await?;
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
    let Some(row) = wire_read_dao::test_status(tx).await? else {
        return Ok(false);
    };
    if row.try_get::<&str, _>("status")? != "running" {
        return Ok(false);
    }
    let actor: String = row.try_get("requested_by")?;
    let protocol: String = row.try_get("protocol")?;
    let version: i32 = row.try_get("settings_version")?;
    let current: i32 = row.try_get("version")?;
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
    crate::invoice_repository::mutation_dao::update_relay_test(
        tx,
        status,
        error,
        jiff::Timestamp::now().to_string(),
    )
    .await?;
    transition_dao::connection(
        tx,
        &actor,
        version,
        &protocol,
        json!({"status":status,"error_code":error}).to_string(),
    )
    .await?;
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
    crate::invoice_repository::insert_dao::relay_activity(
        tx,
        format!("mail.auth.{outcome}"),
        super::request_keys::fresh()?,
        jiff::Timestamp::now().to_string(),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_running_and_pending_connection_tests_fail_with_timeout() {
        assert_eq!(classify_claim("pending", false), ClaimDisposition::Claim);
        assert_eq!(
            classify_claim("pending", true),
            ClaimDisposition::FailTimeout
        );
        assert_eq!(
            classify_claim("running", false),
            ClaimDisposition::Unavailable
        );
        assert_eq!(
            classify_claim("running", true),
            ClaimDisposition::FailTimeout
        );
        assert_eq!(
            classify_claim("succeeded", true),
            ClaimDisposition::Unavailable
        );
        assert_eq!(
            classify_claim("failed", true),
            ClaimDisposition::Unavailable
        );
    }
}
