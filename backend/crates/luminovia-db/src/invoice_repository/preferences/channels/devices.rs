mod wire_read_dao;
mod write_dao;
use super::super::super::{parse_uuid_bytes, period::stamp, records::instant};
use super::super::*;
use crate::invoice_repository::consent_effects;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RegisterPushDeviceInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Registration {
    p_subscription: Subscription,
    p_device_token: String,
    p_label: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PushSubscriptionPayload"))]
pub(crate) struct Subscription {
    endpoint: String,
    application_server_key: Option<String>,
    keys: Keys,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PushSubscriptionKeys"))]
pub(crate) struct Keys {
    p256dh: String,
    auth: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RemovePushDeviceInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Removal {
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
    let (enabled, public_key) = wire_read_dao::push_config(&mut *db)
        .await?
        .ok_or(ReadError::Unavailable)?;
    let rows = wire_read_dao::devices(db, utc(Timestamp::now())).await?;
    let mut devices = vec![];
    for r in rows {
        devices.push(json!({
            "id": r.id,
            "label": r.label,
            "device_token": r.device_token,
            "created_at": instant(&r.created_at)?,
            "expires_at": instant(&r.expires_at)?
        }));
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
    crate::invoice_repository::context_dao::Lock::key("portal:push-key")
        .shared(db)
        .await?;
    // Serialize the per-account device limit and the endpoint separately.
    // Key rotation takes the exclusive lock before reading any active devices.
    crate::invoice_repository::context_dao::Lock::actor("push-devices:", "")
        .acquire(&mut *db)
        .await?;
    crate::invoice_repository::context_dao::Lock::key(format!(
        "push-subscription:{}",
        subscription.endpoint
    ))
    .acquire(&mut *db)
    .await?;
    let (enabled, key) = wire_read_dao::push_config(&mut *db)
        .await?
        .ok_or(ReadError::Unavailable)?;
    if !enabled || key.is_none() {
        return Err(ReadError::Unavailable);
    }
    if subscription.application_server_key.is_some() && subscription.application_server_key != key {
        return Err(STALE);
    }
    let now = Timestamp::now();
    let until = utc(now
        .checked_add(jiff::SignedDuration::from_hours(90 * 24))
        .map_err(|_| INVALID)?);
    let device = write_dao::Device {
        endpoint: &subscription.endpoint,
        key: &p256dh,
        secret: &auth,
        token: &token,
        label,
        until,
    };
    let old = device.current(db).await?;
    let live = if let Some(row) = &old {
        row.try_get::<bool, _>("active")? && stamp(row.try_get("expires_at")?)? > now
    } else {
        false
    };
    if !live {
        let existing = wire_read_dao::active_ids(&mut *db, utc(now)).await?;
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
        let saved = device
            .update(db, row.try_get("id")?, generation, utc(now))
            .await?;
        consent_effects::device(db, "").await?;
        saved
    } else {
        // The unique endpoint index is the final ownership barrier. A collision
        // can never move a subscription between accounts.
        device.insert(db).await.map_err(|e| {
            if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("23505") {
                ReadError::Denied
            } else {
                e.into()
            }
        })?
    };
    Ok(json!(id))
}
pub(in super::super) async fn remove(db: &mut PgConnection, input: Removal) -> Result<Value> {
    parse_uuid_bytes(&input.p_device_id).map_err(|_| BAD)?;
    let Some((active, version)) =
        crate::invoice_repository::projection_dao::channel_write_devices_for_id(&input.p_device_id)
            .record_optional::<(bool, i64)>(&mut *db)
            .await?
    else {
        return Ok(json!(false));
    };
    if active {
        consent_effects::device(db, &input.p_device_id).await?;
        crate::invoice_repository::mutation_dao::update_channel_write_devices(
            &mut *db,
            input.p_device_id,
            utc(Timestamp::now()),
            version.checked_add(1).ok_or(INVALID)?,
        )
        .await?;
        consent_effects::device(db, "").await?;
    }
    Ok(json!(true))
}
