use super::*;
use zeroize::Zeroizing;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_expected_version: i32,
    p_smtp: Value,
    p_imap: Value,
}

struct Transport {
    enabled: bool,
    host: Option<String>,
    port: Option<i32>,
    security: Option<String>,
    sender_email: Option<String>,
    sender_name: Option<String>,
    credentials: Option<Zeroizing<String>>,
}

fn host(s: &str) -> bool {
    if s.len() > 253
        || !s.contains('.')
        || !s.bytes().any(|b| b.is_ascii_lowercase())
        || matches!(
            s.rsplit('.').next(),
            Some("localhost" | "local" | "internal" | "test" | "invalid" | "onion")
        )
    {
        return false;
    }
    s.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}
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

// The role change lasts only for the single parameterized create call.
// Neither the old Vault ID nor the payload leaves this transaction.
async fn rotate(db: &mut PgConnection, smtp: bool, credentials: Zeroizing<String>) -> Result<()> {
    let description = if smtp {
        "Luminovia SMTP transport credentials"
    } else {
        "Luminovia IMAP transport credentials"
    };
    sqlx::query("set local role none").execute(&mut *db).await?;
    let id: String = sqlx::query_scalar(
        "select vault.create_secret($1::text,null::text,$2::text,null::uuid)::text",
    )
    .bind(credentials.as_str())
    .bind(description)
    .fetch_one(&mut *db)
    .await?;
    drop(credentials);
    sqlx::query("set local role authenticated")
        .execute(&mut *db)
        .await?;
    // A modifying CTE shares a snapshot. The delete view still selects only
    // the old reference and FK checks see the replacement at statement end.
    let replace = if smtp {
        "with changed as (update private.mail_save_smtp set smtp_secret_id=$1::text::uuid returning version),
 retired as (delete from private.mail_save_old_smtp where exists(select from changed))
 select version from changed"
    } else {
        "with changed as (update private.mail_save_imap set imap_secret_id=$1::text::uuid returning version),
 retired as (delete from private.mail_save_old_imap where exists(select from changed))
 select version from changed"
    };
    sqlx::query(replace)
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, p: Input) -> Result<Value> {
    let internal = admin(db).await?;
    if !internal && p.p_imap != json!({"enabled":false}) {
        return Err(DENIED);
    }
    if p.p_expected_version < 0 {
        return Err(BAD);
    }
    let version: i32 =
        sqlx::query_scalar("select version from private.mail_save_settings for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(CONFLICT)?;
    if version != p.p_expected_version {
        return Err(CONFLICT);
    }
    let next = version.checked_add(1).ok_or(CONFLICT)?;
    let old = oversight::configuration(db).await?;
    let smtp = Transport::parse(&p.p_smtp, &old["smtp"], true)?;
    let imap = Transport::parse(&p.p_imap, &old["imap"], false)?;
    if let Some(secret) = smtp.credentials {
        rotate(db, true, secret).await?
    }
    if let Some(secret) = imap.credentials {
        rotate(db, false, secret).await?
    }
    let changed=sqlx::query("update private.mail_save_settings set version=$1,
 smtp_enabled=$2,smtp_host=$3,smtp_port=$4,smtp_security=$5,smtp_sender_email=$6,smtp_sender_name=$7,
 imap_enabled=$8,imap_host=$9,imap_port=$10,imap_security=$11,updated_by=auth.uid(),updated_at=$13::text::timestamptz where version=$12")
 .bind(next).bind(smtp.enabled).bind(&smtp.host).bind(smtp.port).bind(smtp.security).bind(&smtp.sender_email).bind(smtp.sender_name)
 .bind(imap.enabled).bind(&imap.host).bind(imap.port).bind(imap.security).bind(version).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
    if changed.rows_affected() != 1 {
        return Err(CONFLICT);
    }
    let details = json!({"smtp_enabled":smtp.enabled,"smtp_host":smtp.host,"smtp_sender_email":smtp.sender_email,"imap_enabled":imap.enabled,"imap_host":imap.host});
    sqlx::query(crate::activity_facts_sql::SAVE_MAIL)
        .bind(next)
        .bind(details.to_string())
        .execute(&mut *db)
        .await?;
    oversight::configuration(db).await
}
