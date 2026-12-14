//! Private identity handoff. No Auth admin credential enters this process.
use super::*;
use crate::invoice_repository::period as clock;
use std::{sync::OnceLock, time::Duration};
use tokio::time::timeout;

#[cfg(unix)]
use hmac::{Hmac, Mac};
#[cfg(unix)]
use sha2::Sha256;
#[cfg(unix)]
use std::{
    env, fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
#[cfg(unix)]
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};
#[cfg(unix)]
use zeroize::Zeroizing;

const DOWN: ReadError = ReadError::Unavailable;
#[cfg(unix)]
const SOCKET: &str = "/run/luminovia-removal-auth/auth.sock";
const HEALTH: u8 = 1;
const ABSENT: u8 = 2;
const PRESENT: u8 = 3;

struct Client {
    #[cfg(unix)]
    key: Zeroizing<Vec<u8>>,
    installation: String,
}
static CLIENT: OnceLock<Client> = OnceLock::new();

// Only Unix workers can serve the private peer-credential transport.
#[cfg(not(unix))]
pub async fn configure(_: &mut PgConnection) -> Result<()> {
    Err(DENIED)
}
#[cfg(not(unix))]
async fn exchange(_: &Client, _: &[u8]) -> Result<u8> {
    Err(DENIED)
}

/// Called once during worker startup, after verifying the pinned executor policy.
/// The dedicated GoTrue admin role must never resolve to a PostgreSQL login.
#[cfg(unix)]
pub async fn configure(db: &mut PgConnection) -> Result<()> {
    if env::var("LUMINOVIA_REMOVAL_ACCOUNT_ENABLED").as_deref() != Ok("1") {
        return Err(DENIED);
    }
    let installation = uuid(&env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| DENIED)?)?;
    sqlx::query("select 1 from private.installation_identity where singleton and edition='internal'
     and installation_id=$1::text::uuid and has_table_privilege(session_user,'private.removal_account_identity','SELECT')
     and not exists(select from pg_catalog.pg_roles where rolname='luminovia_removal_auth')
     and not has_any_column_privilege(session_user,'auth.users','SELECT,INSERT,UPDATE')
     and not has_table_privilege(session_user,'auth.users','DELETE,TRUNCATE')")
        .bind(&installation).fetch_optional(db).await?.ok_or(DENIED)?;
    let value = env::var_os("LUMINOVIA_REMOVAL_AUTH_KEY_FILE").ok_or(DENIED)?;
    let path = Path::new(&value);
    let meta = fs::symlink_metadata(path).map_err(|_| DOWN)?;
    if !path.is_absolute()
        || !meta.is_file()
        || meta.nlink() != 1
        || meta.permissions().mode() & 0o077 != 0
        || !(64..=65).contains(&meta.len())
    {
        return Err(DENIED);
    }
    let mut key = Zeroizing::new(fs::read(path).map_err(|_| DOWN)?);
    if key.last() == Some(&b'\n') {
        key.pop();
    }
    if key.len() != 64 || !key.iter().all(u8::is_ascii_hexdigit) {
        return Err(DENIED);
    }
    CLIENT.set(Client { key, installation }).map_err(|_| DENIED)
}

pub(super) fn ready() -> bool {
    CLIENT.get().is_some()
}

// Request and reply MACs use separate domains. The reply authenticates the
// exact request proof as well as the one-byte response on this connection.
#[cfg(unix)]
fn tag(client: &Client, domain: u8, challenge: &[u8], message: &[u8]) -> Result<Hmac<Sha256>> {
    let mut h = Hmac::<Sha256>::new_from_slice(&client.key).map_err(|_| DOWN)?;
    h.update(&[domain]);
    h.update(b"removal-auth-v1");
    h.update(challenge);
    h.update(message);
    Ok(h)
}

#[cfg(unix)]
async fn exchange(client: &Client, request: &[u8]) -> Result<u8> {
    let mut stream = UnixStream::connect(SOCKET).await.map_err(|_| DOWN)?;
    if stream.peer_cred().map_err(|_| DOWN)?.uid() != 10002 {
        return Err(DENIED);
    }
    let mut challenge = [0u8; 32];
    stream.read_exact(&mut challenge).await.map_err(|_| DOWN)?;
    let proof = tag(client, 1, &challenge, request)?.finalize().into_bytes();
    stream
        .write_u32(request.len().try_into().map_err(|_| BAD)?)
        .await
        .map_err(|_| DOWN)?;
    stream.write_all(&proof).await.map_err(|_| DOWN)?;
    stream.write_all(request).await.map_err(|_| DOWN)?;
    let mut reply = [0u8; 33];
    stream.read_exact(&mut reply).await.map_err(|_| DOWN)?;
    let mut response = tag(client, 2, &challenge, &proof)?;
    response.update(&reply[..1]);
    response.verify_slice(&reply[1..]).map_err(|_| DENIED)?;
    Ok(reply[0])
}

async fn call(fields: Value) -> Result<u8> {
    let c = CLIENT.get().ok_or(DENIED)?;
    let request = serde_json::to_vec(&json!([c.installation, fields])).map_err(|_| BAD)?;
    timeout(Duration::from_secs(8), exchange(c, &request))
        .await
        .map_err(|_| DOWN)?
}

pub(super) async fn check() -> Result<()> {
    if call(json!(["health"])).await? != HEALTH {
        return Err(DOWN);
    }
    Ok(())
}

async fn identity(db: &mut PgConnection, target: &str) -> Result<Option<String>> {
    account::bind(db, target).await?;
    sqlx::query_scalar::<_, Option<String>>(
        "select fingerprint from private.removal_account_identity",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)
}

// Absence requires an authorized row returning SQL NULL. An invisible or
// invalid target yields zero rows and fails the operation instead.
pub(super) async fn absent(db: &mut PgConnection, target: &str) -> Result<bool> {
    Ok(identity(db, target).await?.is_none())
}

/// Accept only the worker's reverified, already applied account operation.
/// A retry can inspect a missing identity. It must never delete a replacement.
pub(super) async fn invoke(
    mut state: Verified,
    p: &Permit<'_>,
    user_id: &str,
    delete: bool,
) -> Result<bool> {
    let op = &state.operation;
    let actor = p.caller().actor.to_string();
    if op.result.kind != "account"
        || op.result.operation_id != p.operation_id()
        || !op.applied
        || state.uploads != 0
        || op.result.status == DeletionStatus::Completed
        || user_id != op.result.id
        || user_id == actor
        || uuid(user_id)? != user_id
    {
        return Err(DENIED);
    }
    let expected = op.expected.as_ref().ok_or(CHANGED)?["hashes"]["auth.users"]
        .as_str()
        .ok_or(CHANGED)?;
    if expected.len() != 64 || !expected.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(CHANGED);
    }
    let db = &mut *state.tx;
    manifest::target_absent(db, op).await?;
    manifest::storage_absent(db, op).await?;
    let current = identity(db, user_id).await?;
    if current.as_deref().is_some_and(|s| s != expected) {
        return Err(CHANGED);
    }
    if current.is_some() {
        account::check_auth_references(db, user_id).await?;
    }
    preflight::permit(db, p).await?;
    // Hold the verified operation and permit through the bounded exchange.
    // The handoff expires even if the original permit lasts much longer.
    let installation = &CLIENT.get().ok_or(DENIED)?.installation;
    let (observed, expires): (String, String) = sqlx::query_as(
        "select clock_timestamp()::text,p.expires_at::text
         from private.deletion_permits p
         join private.removal_operations o on o.id=p.operation_id and o.actor_id=p.actor_id
         join private.deletion_plans d on d.id=o.plan_id and d.actor_id=o.actor_id
              and d.kind=o.kind and d.target_id=o.target_id and d.snapshot->'scope'=o.scope
         where p.id=$1::text::uuid and p.actor_id=auth.uid() and p.operation_id=$2::text::uuid
         and o.kind='account' and o.applied and o.status in ('pending','failed')
         and o.target_id=$3::text::uuid and o.target_id<>auth.uid() and o.authority='admin'
         and d.snapshot->'hashes'->>'auth.users'=$4 and d.snapshot->'blockers'='[]'::jsonb
         and not exists(select from pg_catalog.pg_roles where rolname='luminovia_removal_auth')
         and exists(select from private.installation_identity where singleton
              and edition='internal' and installation_id=$5::text::uuid)",
    )
    .bind(p.permit())
    .bind(p.operation_id())
    .bind(user_id)
    .bind(expected)
    .bind(installation)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let at = clock::stamp(&observed)?;
    if clock::stamp(&expires)? <= clock::shift(at, 11)? {
        return Err(DENIED);
    }
    let expiry = clock::shift(at, 10)?.as_second();
    let verb = if delete && current.is_some() {
        "remove"
    } else {
        "inspect"
    };
    let result = call(json!([
        verb,
        actor,
        p.caller().session_id,
        p.operation_id(),
        p.permit(),
        user_id,
        expected,
        expiry
    ]))
    .await?;
    let observed = identity(db, user_id).await?;
    let missing = observed.is_none();
    let status = if missing { ABSENT } else { PRESENT };
    if result != status
        || (delete && !missing)
        || observed.as_deref().is_some_and(|s| s != expected)
    {
        return Err(CHANGED);
    }
    preflight::permit(db, p).await?;
    state.tx.commit().await?;
    Ok(missing)
}
