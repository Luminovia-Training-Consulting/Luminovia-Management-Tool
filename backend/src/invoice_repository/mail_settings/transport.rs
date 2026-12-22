use super::*;
use zeroize::Zeroizing;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveMailConfigurationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    p_expected_version: i32,
    #[cfg_attr(
        feature = "ts-bindings",
        ts(type = "MailTransportInput | { [key: string]: JsonValue }")
    )]
    p_smtp: Value,
    #[cfg_attr(
        feature = "ts-bindings",
        ts(type = "MailTransportInput | { [key: string]: JsonValue }")
    )]
    p_imap: Value,
}

#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "MailTransportInput"))]
pub(crate) struct Transport {
    enabled: bool,
    host: Option<String>,
    port: Option<i32>,
    security: Option<String>,
    sender_email: Option<String>,
    sender_name: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(skip))]
    credentials: Option<Zeroizing<String>>,
}

use crate::mail_smtp_transport::valid_server_host as host;
fn address(s: &str) -> bool {
    let Some((user, domain)) = s.split_once('@') else {
        return false;
    };
    let Some((base, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    s.len() <= 254
        && !user.is_empty()
        && !base.is_empty()
        && (2..=63).contains(&tld.len())
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
        && base
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-'))
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    match &v[key] {
        Value::Null => Ok(""),
        Value::String(s) if !s.contains('\0') => Ok(s),
        _ => Err(BAD),
    }
}
fn credentials(v: &Value, smtp: bool, configured: bool) -> Result<Option<Zeroizing<String>>> {
    let user = text(v, "username")?.trim_matches(' ');
    let password = text(v, "password")?;
    if user.is_empty() && password.is_empty() && configured {
        return Ok(None);
    }
    if user.is_empty()
        || password.is_empty()
        || user.len() > 254
        || password.chars().count() > 1024
        || password.chars().any(char::is_control)
        || (smtp && !user.bytes().all(|b| (32..=126).contains(&b)))
        || (!smtp && !address(user))
    {
        return Err(BAD);
    }
    #[derive(serde::Serialize)]
    struct Credentials<'a> {
        username: &'a str,
        password: &'a str,
    }
    Ok(Some(Zeroizing::new(
        serde_json::to_string(&Credentials {
            username: user,
            password,
        })
        .map_err(|_| INVALID)?,
    )))
}
fn previous(v: &Value, k: &str) -> Option<String> {
    v[k].as_str().map(str::to_owned)
}
impl Transport {
    fn parse(v: &Value, old: &Value, smtp: bool) -> Result<Self> {
        let fields = v.as_object().ok_or(BAD)?;
        for key in fields.keys() {
            if !matches!(
                key.as_str(),
                "enabled" | "host" | "port" | "security" | "username" | "password"
            ) && !(smtp && matches!(key.as_str(), "sender_name" | "sender_email"))
            {
                return Err(BAD);
            }
        }
        let enabled = v["enabled"].as_bool().ok_or(BAD)?;
        if !enabled && v["port"].is_null() {
            return Ok(Self {
                enabled,
                host: previous(old, "host"),
                port: old["port"]
                    .as_i64()
                    .map(|n| i32::try_from(n).map_err(|_| INVALID))
                    .transpose()?,
                security: previous(old, "security"),
                sender_email: previous(old, "sender_email"),
                sender_name: previous(old, "sender_name"),
                credentials: None,
            });
        }
        let name = text(v, "host")?.trim_matches(' ').to_lowercase();
        let port = i32::try_from(v["port"].as_u64().ok_or(BAD)?).map_err(|_| BAD)?;
        let security = text(v, "security")?;
        let email = text(v, "sender_email")?.trim_matches(' ').to_lowercase();
        let sender = text(v, "sender_name")?.trim_matches(' ');
        let credentials = if enabled {
            if !host(&name) {
                return Err(BAD);
            }
            if smtp {
                if !(1..=65535).contains(&port)
                    || !matches!(security, "implicit_tls" | "starttls")
                    || !address(&email)
                    || !(1..=120).contains(&sender.chars().count())
                    || sender.chars().any(char::is_control)
                {
                    return Err(BAD);
                }
            } else if !matches!((port, security), (993, "implicit_tls") | (143, "starttls")) {
                return Err(BAD);
            }
            credentials(v, smtp, old["credentials_configured"] == true)?
        } else {
            None
        };
        Ok(Self {
            enabled,
            host: Some(name),
            port: Some(port),
            security: Some(security.to_owned()),
            sender_email: Some(email),
            sender_name: Some(sender.to_owned()),
            credentials,
        })
    }
}

pub(super) async fn save(db: &mut PgConnection, p: Input) -> Result<Value> {
    let internal = admin(db).await?;
    if !internal && p.p_imap != json!({"enabled":false}) {
        return Err(DENIED);
    }
    if p.p_expected_version < 0 {
        return Err(BAD);
    }
    let version: i32 = crate::invoice_repository::projection_dao::mail_save_settings()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(CONFLICT)?;
    if version != p.p_expected_version {
        return Err(CONFLICT);
    }
    let next = version.checked_add(1).ok_or(CONFLICT)?;
    let old = oversight::configuration(db).await?;
    let mut smtp = Transport::parse(&p.p_smtp, &old["smtp"], true)?;
    let mut imap = Transport::parse(&p.p_imap, &old["imap"], false)?;
    if let Some(secret) = smtp.credentials.take() {
        transport_dao::rotate(db, transport_dao::Transport::Smtp, secret).await?
    }
    if let Some(secret) = imap.credentials.take() {
        transport_dao::rotate(db, transport_dao::Transport::Imap, secret).await?
    }
    let changed = wire_read_dao::update(db, &smtp, &imap, version, next).await?;
    if changed != 1 {
        return Err(CONFLICT);
    }
    let details = json!({"smtp_enabled":smtp.enabled,"smtp_host":smtp.host,"smtp_sender_email":smtp.sender_email,"imap_enabled":imap.enabled,"imap_host":imap.host});
    transport_dao::audit(db, next, details.to_string()).await?;
    oversight::configuration(db).await
}
