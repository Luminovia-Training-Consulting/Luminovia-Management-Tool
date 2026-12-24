//! Shared by the offline schema owner installer and the isolated worker.
//! The policy digest includes the exact role, trigger bodies and writable views.
use super::*;
use sha2::{Digest, Sha256};
pub const ORIGINAL: &str = "worker boolean := current_setting('role', true) = 'service_role';";
pub const BASE: &str = "6acefc4e49c140bb806e27352bade313e86de7700e7178f7cc9f202722239820";

pub fn valid(login: &str) -> bool {
    !login.starts_with("pg_")
        && !login.starts_with("supabase_")
        && !matches!(
            login,
            "postgres"
                | "anon"
                | "authenticated"
                | "authenticator"
                | "service_role"
                | "luminovia_removal_auth"
                | "luminovia_removal_storage"
        )
        && login.len() <= 63
        && login.starts_with(|c: char| c.is_ascii_lowercase())
        && login
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}
pub fn condition(login: &str) -> Option<String> {
    valid(login).then(|| {
        format!(
            "worker boolean := current_setting('role', true) = 'service_role' OR
    (session_user = '{login}'::name and current_setting('role',true)='none'
     and current_setting('request.path',true)='/rpc/deletion_execution'
     and current_setting('luminovia.removal_operation',true)=approved_operation
     and exists(select from private.deletion_permits p join private.deletion_operations op
        on p.operation_id=op.id and p.actor_id=op.actor_id
        where p.actor_id=auth.uid() and p.id::text=current_setting('private.deletion_permit',true)
        and op.id::text=approved_operation and op.status in('pending','failed')
        and not op.applied and p.expires_at>clock_timestamp()));"
        )
    })
}
fn add(h: &mut Sha256, field: &str) {
    h.update((field.len() as u64).to_be_bytes());
    h.update(field.as_bytes());
}
pub async fn fingerprint(db: &mut PgConnection, login: &str) -> Result<String> {
    let new = condition(login).ok_or(DENIED)?;
    let policy = policy_dao::policy_body(db).await?;
    if policy.matches(&new).count() != 1
        || luminovia_domain::hex::encode_lower(&Sha256::digest(policy.replace(&new, ORIGINAL)))
            != BASE
    {
        return Err(DENIED);
    }
    let mut hash = Sha256::new();
    add(&mut hash, "luminovia-removal-v1");
    add(&mut hash, login);
    add(&mut hash, &policy);
    use policy_dao::Definition::*;
    for part in [Triggers, Functions, Views, Policies] {
        let rows = part.read(db).await?;
        if rows.is_empty() {
            return Err(DENIED);
        }
        hash.update((rows.len() as u64).to_be_bytes());
        for (id, body) in rows {
            add(&mut hash, &id);
            add(&mut hash, &body);
        }
    }
    Ok(luminovia_domain::hex::encode_lower(&hash.finalize()))
}

pub async fn inspect(db: &mut PgConnection, login: &str) -> Result<String> {
    policy_dao::inspect(db, login).await
}
