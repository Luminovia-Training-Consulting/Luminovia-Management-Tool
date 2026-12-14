use super::*;
use sha2::{Digest, Sha256};

// No current deployment qualifies. The installed fence only recognises the
// service role. Pin a reviewed restricted-worker fence AND its trigger roster
// together in a future release. Never infer compatibility from a role grant.
struct Approval {
    login: &'static str,
    policy: [u8; 32],
}
const APPROVED: Option<Approval> = None;
pub(super) fn enabled() -> Result<()> {
    APPROVED.as_ref().map(|_| ()).ok_or(ReadError::Unavailable)
}
pub(super) async fn check(db: &mut PgConnection, session: &InvoiceSession) -> Result<()> {
    let approval = APPROVED.as_ref().ok_or(ReadError::Unavailable)?;
    for statement in [
        "set transaction isolation level read committed, read write",
        "set local search_path=''",
        "set local row_security=off",
        "set local timezone='UTC'",
        "set local datestyle='ISO, YMD'",
        "set local lock_timeout='2s'",
        "set local statement_timeout='5s'",
        "set local idle_in_transaction_session_timeout='15s'",
        "set local jit=off",
        "set constraints all immediate",
    ] {
        sqlx::query(statement).execute(&mut *db).await?;
    }
    let role=sqlx::query("select r.oid from pg_catalog.pg_roles r
 where r.rolname=session_user and current_user=session_user and r.rolname=$1
 and current_setting('role')='none' and current_setting('session_replication_role')='origin'
 and r.rolname not in ('authenticated','anon','authenticator','service_role','postgres')
 and r.rolcanlogin and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_catalog.pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and not exists(select from pg_catalog.pg_class c where c.relowner=r.oid and c.relnamespace in ('public'::regnamespace,'private'::regnamespace,'auth'::regnamespace))
 and not has_schema_privilege(current_user,'private','CREATE')
 and not has_schema_privilege(current_user,'public','CREATE')
 and not has_table_privilege(current_user,'auth.users','DELETE')
 and to_regclass('storage.objects') is not null").bind(approval.login).fetch_optional(&mut *db).await?;
    if role.is_none() {
        return Err(DENIED);
    }
    let policy=sqlx::query_scalar::<_,String>("select pg_catalog.pg_get_functiondef('private.deletion_row_fenced(text,jsonb)'::regprocedure)").fetch_one(&mut *db).await?;
    let roster=checked(sqlx::query_as::<_,(String,String,String)>("select t.tgenabled::text,pg_catalog.pg_get_triggerdef(t.oid),pg_catalog.pg_get_functiondef(t.tgfoid)
 from pg_catalog.pg_trigger t join pg_catalog.pg_class c on c.oid=t.tgrelid
 where not t.tgisinternal and c.relnamespace in ('public'::regnamespace,'private'::regnamespace)
 order by c.oid::regclass::text collate \"C\",t.tgname collate \"C\" limit 50001").fetch_all(&mut *db).await?)?;
    if roster.is_empty() {
        return Err(DENIED);
    }
    let bytes = serde_json::to_vec(&(policy, roster)).map_err(|_| INVALID)?;
    if Sha256::digest(bytes)[..] != approval.policy {
        return Err(DENIED);
    }
    let actor = session.actor.to_string();
    let claims = json!({"sub":actor,"role":"authenticated","aal":session.assurance,"session_id":session.session_id});
    sqlx::query(super::super::super::REQUEST)
        .bind(claims.to_string())
        .bind("/rpc/deletion_execution")
        .execute(&mut *db)
        .await?;
    confirm::lock_actor(db).await?;
    sqlx::query("select p.id from public.profiles p where p.id=auth.uid() and p.id=$1::text::uuid and p.active
 and exists(select from private.installation_identity where edition='internal')
 and not exists(select from private.account_password_setup w where w.user_id=p.id)
 and exists(select from public.user_roles where user_id=p.id and role in ('owner','admin','management','lecturer','senior_lecturer','client'))")
 .bind(actor).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn permit(db: &mut PgConnection, p: &Permit<'_>) -> Result<()> {
    sqlx::query("select id from private.deletion_permits where id=$1::text::uuid
 and operation_id=$2::text::uuid and actor_id=auth.uid() and expires_at>clock_timestamp() for share")
 .bind(p.permit()).bind(p.operation_id()).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
