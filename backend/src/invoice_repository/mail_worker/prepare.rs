use super::super::InvoiceRepository;
use super::*;
use jiff::civil::Time;
use serde_json::Value;

async fn facts(db: &mut PgConnection) -> Result<Option<Value>> {
    let raw: Option<String> =
        sqlx::query_scalar("select row_to_json(n)::text from private.relay_recipient n")
            .fetch_optional(db)
            .await?;
    raw.map(|s| serde_json::from_str(&s).map_err(|_| INVALID))
        .transpose()
}

async fn quiet(db: &mut PgConnection, n: &Value) -> Result<Option<String>> {
    let (Some(zone), Some(start), Some(end)) = (
        n["time_zone"].as_str(),
        n["quiet_start"].as_str(),
        n["quiet_end"].as_str(),
    ) else {
        return Ok(None);
    };
    let begin = start.parse::<Time>().map_err(|_| INVALID)?;
    let until = end.parse::<Time>().map_err(|_| INVALID)?;
    let now: String = sqlx::query_scalar("select (now() at time zone $1::text)::time::text")
        .bind(zone)
        .fetch_one(&mut *db)
        .await?;
    let local = now.parse::<Time>().map_err(|_| INVALID)?;
    let days = if begin < until {
        if local < begin || local >= until {
            return Ok(None);
        }
        0
    } else if local >= begin {
        1
    } else if local < until {
        0
    } else {
        return Ok(None);
    };
    Ok(Some(sqlx::query_scalar("select greatest((((now() at time zone $1::text)::date+$2::int)+$3::text::time) at time zone $1::text,now()+interval '1 minute')::text").bind(zone).bind(days).bind(end).fetch_one(db).await?))
}
fn endpoint(s: &str) -> bool {
    if !(20..=2048).contains(&s.chars().count()) {
        return false;
    }
    let Some((host, path)) = s.strip_prefix("https://").and_then(|v| v.split_once('/')) else {
        return false;
    };
    matches!(
        host,
        "fcm.googleapis.com" | "updates.push.services.mozilla.com" | "web.push.apple.com"
    ) && !path.is_empty()
        && !path
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '\\'))
}
async fn device(db: &mut PgConnection, out: &mut Value) -> Result<bool> {
    let Some(row) = sqlx::query(
        "select device_token::text,endpoint,p256dh,auth_secret from private.relay_device",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(false);
    };
    let url: &str = row.try_get("endpoint")?;
    if !endpoint(url) {
        return Ok(false);
    }
    out["device_token"] = json!(row.try_get::<&str, _>("device_token")?);
    out["subscription"] = json!({"endpoint":url,"keys":{"p256dh":row.try_get::<&str,_>("p256dh")?,"auth":row.try_get::<&str,_>("auth_secret")?}});
    Ok(true)
}
async fn heading(db: &mut PgConnection, n: &Value, out: &mut Value) -> Result<()> {
    if let Some((title, job)) = sqlx::query_as::<_, (String, Option<String>)>(
        "select title,job_id::text from private.relay_heading",
    )
    .fetch_optional(db)
    .await?
    {
        out["course_heading"] = json!(
            title
                .trim_matches(' ')
                .chars()
                .take(200)
                .collect::<String>()
        );
        if let Some(key) = job {
            out["course_job_id"] = json!(key)
        }
        if n["kind"] == "assignment_change" {
            out["assignment_change"] =
                json!({"id":n["resource_id"],"state":n["assignment_change_state"]})
        }
    }
    Ok(())
}

pub async fn prepare_notification_email(
    tx: &mut Tx<'_>,
    installation: &str,
    key: &str,
    token: &str,
    reader: &InvoiceRepository,
) -> Result<Option<Value>> {
    prepare(tx, installation, key, token, reader, false).await
}
pub async fn prepare_notification_push(
    tx: &mut Tx<'_>,
    installation: &str,
    key: &str,
    token: &str,
    reader: &InvoiceRepository,
) -> Result<Option<Value>> {
    prepare(tx, installation, key, token, reader, true).await
}

async fn prepare(
    db: &mut PgConnection,
    installation: &str,
    key: &str,
    token: &str,
    reader: &InvoiceRepository,
    push: bool,
) -> Result<Option<Value>> {
    let internal = scope(
        db,
        installation,
        if push {
            "prepare_push"
        } else {
            "prepare_email"
        },
        Some(key),
        Some(token),
    )
    .await?;
    if !internal&&(push||sqlx::query("select release_commit from private.relay_scope cross join private.relay_config where licence='active' and release_commit is not null and smtp_enabled and configured").fetch_optional(&mut *db).await?.is_none()){return Err(DENIED)}
    let lock = if push {
        "select id from private.relay_push where state='leased' and lease_until>now() for update"
    } else {
        "select id from private.relay_email where state='leased' and lease_until>now() for update"
    };
    if sqlx::query(lock).fetch_optional(&mut *db).await?.is_none() {
        return Ok(None);
    }
    let n = facts(db).await?.unwrap_or(Value::Null);
    let mut out = json!({"id":id(key)?,"lease_token":id(token)?});
    if !recipient::allowed(&n, internal, push)
        || !recipient::target(db, reader, &n, &mut out, push).await?
        || push && !device(db, &mut out).await?
    {
        let suppress = if push {
            "update private.relay_push set state='suppressed',finished_at=now(),lease_until=null"
        } else {
            "update private.relay_email set state='suppressed',finished_at=now(),lease_until=null,error_code='recipient_or_preferences_changed'"
        };
        sqlx::query(suppress).execute(db).await?;
        return Ok(None);
    }
    if let Some(until) = quiet(db, &n).await? {
        let defer = if push {
            "update private.relay_push set state='pending',available_at=$1::text::timestamptz,lease_until=null,attempts=greatest(0,attempts-1)"
        } else {
            "update private.relay_email set state='pending',available_at=$1::text::timestamptz,lease_until=null,attempts=greatest(0,attempts-1),error_code='quiet_hours'"
        };
        sqlx::query(defer).bind(until).execute(db).await?;
        return Ok(None);
    }
    out["locale"] = json!(n["locale"].as_str().ok_or(INVALID)?.split('-').next());
    if !push {
        out["kind"] = n["kind"].clone();
        out["recipient"] = n["email"].clone();
        out["message_id"] = json!(format!(
            "<luminovia-notification.{}@luminovia.org>",
            id(key)?
        ));
        heading(db, &n, &mut out).await?;
    }
    let send = if push {
        "update private.relay_push set state='sending',lease_until=now()+interval '5 minutes' where state='leased'"
    } else {
        "update private.relay_email set state='sending',lease_until=now()+interval '5 minutes',error_code=null where state='leased'"
    };
    if sqlx::query(send).execute(db).await?.rows_affected() != 1 {
        return Err(INVALID);
    }
    Ok(Some(out))
}

pub async fn authorize_academy_notification_email(
    tx: &mut Tx<'_>,
    installation: &str,
    key: &str,
    token: &str,
    recipient: &str,
    transport_version: i32,
    reader: &InvoiceRepository,
) -> Result<bool> {
    if scope(tx, installation, "authorize_email", Some(key), Some(token)).await? {
        return Ok(false);
    }
    if sqlx::query("select id from private.relay_email where state='sending' and lease_until>now() and academy_authorized_at is null and academy_release_commit is not null for update").fetch_optional(&mut **tx).await?.is_none(){return Ok(false)}
    if sqlx::query(
        "select version from private.relay_config where version=$1 and smtp_enabled and configured",
    )
    .bind(transport_version)
    .fetch_optional(&mut **tx)
    .await?
    .is_none()
    {
        return Ok(false);
    }
    let Some(n) = facts(tx).await? else {
        return Ok(false);
    };
    let mut out = json!({});
    if n["email"] != recipient
        || !recipient::allowed(&n, false, false)
        || quiet(tx, &n).await?.is_some()
        || !recipient::target(tx, reader, &n, &mut out, false).await?
    {
        return Ok(false);
    }
    Ok(sqlx::query("update private.relay_email set academy_authorized_at=now() where academy_authorized_at is null").execute(&mut **tx).await?.rows_affected()==1)
}
