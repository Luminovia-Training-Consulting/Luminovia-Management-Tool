//! One-shot replacement for configure_web_push. Only a public VAPID key
//! crosses this boundary. No HTTP, browser, worker key or service_role.
use super::{Connection, PgConnection, Result, env, refused};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use std::io::{self, Read};

const LOGIN: &str = "luminovia_push_operator";
const BATCH: i64 = 512;

mod dao;
mod provision;
pub(crate) use provision::emit;

// Distinguish an explicit unconfigured baseline from an omitted precondition.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    expected_public_key: String,
    expected_enabled: bool,
    p_public_key: String,
    p_enabled: bool,
}

fn valid_key(key: &str) -> bool {
    if key.len() != 87 {
        return false;
    }
    URL_SAFE_NO_PAD.decode(key).is_ok_and(|bytes| {
        bytes.len() == 65 && bytes[0] == 4 && p256::PublicKey::from_sec1_bytes(&bytes).is_ok()
    })
}

pub(crate) async fn configure() -> std::result::Result<(), &'static str> {
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
    installation
        .parse::<luminovia_backend::identifiers::UserId>()
        .map_err(|_| "invalid installation")?;
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(2049)
        .read_to_end(&mut input)
        .map_err(|_| "invalid push configuration")?;
    if input.len() > 2048 {
        return Err("push configuration too large");
    }
    let change: Change =
        serde_json::from_slice(&input).map_err(|_| "invalid push configuration")?;
    if !valid_key(&change.p_public_key)
        || (change.expected_public_key != "unconfigured" && !valid_key(&change.expected_public_key))
    {
        return Err("invalid VAPID public key");
    }
    let options = crate::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            Some(LOGIN.into()),
            env::var_os("LUMINOVIA_PUSH_OPERATOR_DB_PASSWORD_FILE"),
        ],
        "invalid push operator database settings",
    )?;
    let mut db = PgConnection::connect_with(&options)
        .await
        .map_err(|_| "push operator unavailable")?;
    let count = apply(&mut db, &installation, change)
        .await
        .map_err(|_| "push update not confirmed, check installation and prior state")?;
    println!("{{\"updated\":true,\"deactivated\":{count}}}");
    Ok(())
}

async fn apply(conn: &mut PgConnection, installation: &str, change: Change) -> Result<u64> {
    let mut tx = conn.begin().await?;
    let db = &mut *tx;
    super::TransactionProfile::Push.prepare(db, LOGIN).await?;
    let (key, enabled) = dao::configuration(db, installation).await?;
    let changed = key.as_deref() != Some(&change.p_public_key);
    if !changed && enabled == change.p_enabled {
        tx.commit().await?;
        return Ok(0);
    }
    if key.as_deref().unwrap_or("unconfigured") != change.expected_public_key
        || enabled != change.expected_enabled
    {
        return Err(refused());
    }
    let mut count = 0;
    if changed {
        loop {
            let devices = dao::devices(db).await?;
            if devices.is_empty() {
                break;
            }
            let n = devices.len();
            let mut ids = Vec::with_capacity(n);
            let mut old = Vec::with_capacity(n);
            let mut next = Vec::with_capacity(n);
            for (id, generation) in devices {
                ids.push(id);
                old.push(generation);
                next.push(generation.checked_add(1).ok_or_else(refused)?);
            }
            let updated = dao::rotate(db, ids, old, next).await?;
            if updated != n as u64 {
                return Err(refused());
            }
            count += updated;
            if n < BATCH as usize {
                break;
            }
        }
    }
    if dao::save(db, change.p_public_key, change.p_enabled).await? != 1 {
        return Err(refused());
    }
    tx.commit().await?;
    Ok(count)
}
