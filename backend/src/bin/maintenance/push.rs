//! One-shot replacement for configure_web_push. Only a public VAPID key
//! crosses this boundary. No HTTP, browser, worker key or service_role.
use super::{Connection, PgConnection, ROLE, Result, env, refused};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use std::io::{self, Read, Write};

const LOGIN: &str = "luminovia_push_operator";
const BATCH: i64 = 512;

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
set local lock_timeout='5s';
select (case when current_user=session_user and exists(select from pg_roles where rolname=session_user and rolsuper)
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 then '{LOGIN}' else '' end)::regrole;
create schema portal_push;
revoke all on schema portal_push from public,anon,authenticated,service_role;
grant usage on schema portal_push to {LOGIN};
create view portal_push.configuration with(security_barrier=true) as
 select singleton,public_key,enabled from private.push_configuration
 where singleton and session_user='{LOGIN}'::name and current_user=session_user
 and inet_server_addr() is null and exists(select from private.installation_identity i
 where i.singleton and i.edition='internal' and i.installation_id=nullif(current_setting('luminovia.push_installation',true),'')::uuid)
 with local check option;
create view portal_push.devices with(security_barrier=true) as
 select id,active,updated_at,consent_generation from private.push_subscriptions
 where exists(select from portal_push.configuration)
 with local check option;
revoke all on portal_push.configuration,portal_push.devices from public,anon,authenticated,service_role;
grant select,update(public_key,enabled) on portal_push.configuration to {LOGIN};
grant select(id,active,consent_generation),update(active,updated_at,consent_generation) on portal_push.devices to {LOGIN};
commit;"#
    )
}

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
    for command in [
        "set transaction isolation level read committed, read write",
        "set local search_path=pg_catalog",
        "set local lock_timeout='5s'",
        "set local statement_timeout='20s'",
        "set local idle_in_transaction_session_timeout='10s'",
    ] {
        sqlx::query(command).execute(&mut *db).await?;
    }
    if !sqlx::query_scalar::<_, bool>(ROLE)
        .bind(LOGIN)
        .fetch_one(&mut *db)
        .await?
    {
        return Err(refused());
    }
    sqlx::query("select set_config('luminovia.push_installation',$1,true),pg_advisory_xact_lock(hashtextextended('portal:push-key',0))")
        .bind(installation).execute(&mut *db).await?;
    let (key, enabled): (Option<String>, bool) =
        sqlx::query_as("select public_key,enabled from portal_push.configuration for update")
            .fetch_one(&mut *db)
            .await?;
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
            let devices=sqlx::query_as::<_,(String,i64)>(
                "select id::text,consent_generation from portal_push.devices where active order by id limit $1 for update")
                .bind(BATCH).fetch_all(&mut *db).await?;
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
            let updated = sqlx::query(luminovia_backend::PUSH_KEY_ROTATION)
                .bind(ids)
                .bind(old)
                .bind(next)
                .execute(&mut *db)
                .await?
                .rows_affected();
            if updated != n as u64 {
                return Err(refused());
            }
            count += updated;
            if n < BATCH as usize {
                break;
            }
        }
    }
    if sqlx::query("update portal_push.configuration set public_key=$1,enabled=$2 where singleton")
        .bind(change.p_public_key)
        .bind(change.p_enabled)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(refused());
    }
    tx.commit().await?;
    Ok(count)
}
