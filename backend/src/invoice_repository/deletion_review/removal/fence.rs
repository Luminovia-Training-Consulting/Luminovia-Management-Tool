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
    let policy=sqlx::query_scalar::<_,String>("select pg_catalog.pg_get_functiondef('private.deletion_row_fenced(text,jsonb)'::regprocedure)").fetch_one(&mut *db).await?;
    if policy.matches(&new).count() != 1
        || format!("{:x}", Sha256::digest(policy.replace(&new, ORIGINAL))) != BASE
    {
        return Err(DENIED);
    }
    let mut hash = Sha256::new();
    add(&mut hash, "luminovia-removal-v1");
    add(&mut hash, login);
    add(&mut hash, &policy);
    for sql in [
      "select t.tgenabled::text,pg_catalog.pg_get_triggerdef(t.oid)
 from pg_catalog.pg_trigger t join pg_catalog.pg_class c on c.oid=t.tgrelid
 where not t.tgisinternal and c.relnamespace in ('public'::regnamespace,'private'::regnamespace)
 order by c.oid::regclass::text collate \"C\",t.tgname collate \"C\" limit 50001",
      "select p.oid::regprocedure::text,pg_get_functiondef(p.oid) from pg_proc p
 where p.oid in (select t.tgfoid from pg_trigger t join pg_class c on c.oid=t.tgrelid where not t.tgisinternal
 and c.relnamespace in ('public'::regnamespace,'private'::regnamespace))
 order by 1 limit 50001",
      "select c.relname::text,pg_get_viewdef(c.oid,false) from pg_class c where c.relnamespace='private'::regnamespace
 and c.relkind='v' and (starts_with(c.relname,'removal_') or starts_with(c.relname,'deletion_'))
 order by c.relname collate \"C\" limit 50001",
      "select p.polname::text,json_build_array(p.polcmd::text,p.polpermissive,p.polroles,
      pg_get_expr(p.polqual,p.polrelid),pg_get_expr(p.polwithcheck,p.polrelid))::text
 from pg_policy p where p.polrelid='storage.objects'::regclass
 and starts_with(p.polname,'native_removal_') order by p.polname collate \"C\" limit 50001"
    ] {
        let rows=checked(sqlx::query_as::<_,(String,String)>(sql).fetch_all(&mut *db).await?)?;
        if rows.is_empty(){return Err(DENIED)}
        hash.update((rows.len() as u64).to_be_bytes());
        for (id,body) in rows{add(&mut hash,&id);add(&mut hash,&body);}
    }
    Ok(format!("{:x}", hash.finalize()))
}
