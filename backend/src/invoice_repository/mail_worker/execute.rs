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
                complete_mail_connection_test(tx, installation, &p.p_test_id, p.p_success, code)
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
