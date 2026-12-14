use super::super::super::{parse_uuid_bytes, period::stamp, records::instant};
use super::super::*;
use crate::invoice_repository::consent_effects;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Registration {
    p_subscription: Subscription,
    p_device_token: String,
    p_label: String,
}
#[derive(Deserialize)]
struct Subscription {
    endpoint: String,
    application_server_key: Option<String>,
    keys: Keys,
}
#[derive(Deserialize)]
struct Keys {
    p256dh: String,
    auth: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Removal {
    p_device_id: String,
}

fn endpoint(s: &str) -> bool {
    if !(20..=2048).contains(&s.len()) {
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
pub(in super::super) async fn list(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (enabled, public_key): (bool, Option<String>) =
        sqlx::query_as("select enabled,public_key from private.notice_push")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(ReadError::Unavailable)?;
    let rows=sqlx::query("select id::text,label,device_token::text,created_at::text,expires_at::text from private.notice_devices d
 where expires_at>$1::text::timestamptz order by d.created_at,d.id").bind(utc(Timestamp::now())).fetch_all(db).await?;
    let mut devices = vec![];
    for r in rows {
        devices.push(json!({"id":r.try_get::<&str,_>("id")?,"label":r.try_get::<&str,_>("label")?,
 "device_token":r.try_get::<&str,_>("device_token")?,"created_at":instant(r.try_get("created_at")?)?,"expires_at":instant(r.try_get("expires_at")?)?}));
    }
    Ok(json!({"enabled":enabled,"public_key":public_key,"devices":devices}))
}
pub(in super::super) async fn register(
    db: &mut PgConnection,
    input: Registration,
) -> Result<Value> {
    let Registration {
        p_subscription: subscription,
        p_device_token: token,
        p_label: label,
    } = input;
    let label = label.trim();
    let Keys { p256dh, auth } = subscription.keys;
    parse_uuid_bytes(&token).map_err(|_| BAD)?;
    let token = token.to_ascii_lowercase();
    if !(1..=80).contains(&label.chars().count())
        || !endpoint(&subscription.endpoint)
        || p256dh.len() != 87
        || auth.len() != 22
        || URL_SAFE_NO_PAD
            .decode(&p256dh)
            .ok()
            .is_none_or(|key| key.len() != 65 || key[0] != 4)
        || URL_SAFE_NO_PAD
            .decode(&auth)
            .ok()
            .is_none_or(|bytes| bytes.len() != 16)
    {
        return Err(BAD);
    }
    // A public-key rotation must never split registration and consent.
    sqlx::query("select pg_advisory_xact_lock_shared(hashtextextended('portal:push-key',0))")
        .execute(&mut *db)
        .await?;
    // Serialize the per-account device limit and the endpoint separately.
    // Key rotation takes the exclusive lock before reading any active devices.
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('push-devices:'||auth.uid()::text,0))",
    )
    .execute(&mut *db)
    .await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("push-subscription:{}", subscription.endpoint))
        .execute(&mut *db)
        .await?;
    let (enabled, key): (bool, Option<String>) =
        sqlx::query_as("select enabled,public_key from private.notice_push")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(ReadError::Unavailable)?;
    if !enabled || key.is_none() {
        return Err(ReadError::Unavailable);
    }
    if subscription.application_server_key.is_some() && subscription.application_server_key != key {
        return Err(STALE);
    }
    let clock: String = sqlx::query_scalar("select transaction_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    let now = stamp(&clock)?;
    let until = utc(now
        .checked_add(jiff::SignedDuration::from_hours(90 * 24))
        .map_err(|_| INVALID)?);
    let old=sqlx::query("select id::text,active,expires_at::text,device_token::text,consent_generation,
 p256dh=$2 and auth_secret=$3 as same_keys from private.channel_write_devices where endpoint=$1 for update")
 .bind(&subscription.endpoint).bind(&p256dh).bind(&auth).fetch_optional(&mut *db).await?;
    let live = if let Some(row) = &old {
        row.try_get::<bool, _>("active")? && stamp(row.try_get("expires_at")?)? > now
    } else {
        false
    };
    if !live {
        let existing=sqlx::query_scalar::<_,String>("select id::text from private.notice_devices where expires_at>$1::text::timestamptz limit 5")
 .bind(utc(now)).fetch_all(&mut *db).await?;
        if existing.len() >= 5 {
            return Err(STALE);
        }
    }
    let id: String = if let Some(row) = old {
        let same = live
            && row.try_get::<bool, _>("same_keys")?
            && row.try_get::<&str, _>("device_token")? == token;
        let generation = row
            .try_get::<i64, _>("consent_generation")?
            .checked_add(i64::from(!same))
            .ok_or(INVALID)?;
        consent_effects::device(db, row.try_get("id")?).await?;
        let saved=sqlx::query_scalar("update private.channel_write_devices set p256dh=$2,auth_secret=$3,device_token=$4::text::uuid,
 label=$5,active=true,expires_at=$6::text::timestamptz,updated_at=$7::text::timestamptz,consent_generation=$8
 where id=$1::text::uuid returning id::text")
 .bind(row.try_get::<&str,_>("id")?).bind(p256dh).bind(auth).bind(token).bind(label).bind(until).bind(utc(now)).bind(generation)
 .fetch_one(&mut *db).await?;
        consent_effects::device(db, "").await?;
        saved
    } else {
        // The unique endpoint index is the final ownership barrier. A collision
        // can never move a subscription between accounts.
        sqlx::query_scalar("insert into private.channel_write_devices(user_id,endpoint,p256dh,auth_secret,device_token,label,expires_at)
 values(auth.uid(),$1,$2,$3,$4::text::uuid,$5,$6::text::timestamptz) returning id::text")
 .bind(subscription.endpoint).bind(p256dh).bind(auth).bind(token).bind(label).bind(until).fetch_one(db).await
 .map_err(|e|if e.as_database_error().and_then(|e|e.code()).as_deref()==Some("23505"){ReadError::Denied}else{e.into()})?
    };
    Ok(json!(id))
}
pub(in super::super) async fn remove(db: &mut PgConnection, input: Removal) -> Result<Value> {
    parse_uuid_bytes(&input.p_device_id).map_err(|_| BAD)?;
    let Some((active,version))=sqlx::query_as::<_,(bool,i64)>("select active,consent_generation from private.channel_write_devices where id=$1::text::uuid for update")
 .bind(&input.p_device_id).fetch_optional(&mut *db).await? else{return Ok(json!(false))};
    if active {
        consent_effects::device(db, &input.p_device_id).await?;
        sqlx::query("update private.channel_write_devices set active=false,updated_at=$2::text::timestamptz,consent_generation=$3 where id=$1::text::uuid")
 .bind(input.p_device_id).bind(utc(Timestamp::now())).bind(version.checked_add(1).ok_or(INVALID)?).execute(&mut *db).await?;
        consent_effects::device(db, "").await?;
    }
    Ok(json!(true))
}
