use super::*;
use std::sync::OnceLock;
struct Approval {
    login: String,
    policy: String,
}
static APPROVED: OnceLock<Approval> = OnceLock::new();
pub fn approve(login: &str, hash: &str) -> Result<()> {
    if !fence::valid(login)
        || hash.len() != 64
        || !hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(DENIED);
    }
    APPROVED
        .set(Approval {
            login: login.to_owned(),
            policy: hash.to_owned(),
        })
        .map_err(|_| DENIED)
}
pub(super) fn enabled() -> Result<()> {
    APPROVED.get().map(|_| ()).ok_or(ReadError::Unavailable)
}
pub async fn verify(db: &mut PgConnection) -> Result<()> {
    use sqlx::Connection;
    let mut tx = db.begin().await?;
    check_policy(&mut tx).await?;
    tx.rollback().await?;
    Ok(())
}
async fn check_policy(db: &mut PgConnection) -> Result<()> {
    let approval = APPROVED.get().ok_or(ReadError::Unavailable)?;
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
    use sha2::{Digest, Sha256};
    // Keep privilege checks and trigger metadata in one catalog snapshot.
    // The installer's stamp binds the exact login and UTF-8 definition.
    let hooks=sqlx::query_as::<_, (Option<String>, String)>(
        "select obj_description(t.oid,'pg_trigger'),pg_get_triggerdef(t.oid)
 from pg_catalog.pg_roles r cross join pg_catalog.pg_trigger t
 where r.rolname=session_user and current_user=session_user and r.rolname=$1
 and current_setting('role')='none' and current_setting('session_replication_role')='origin'
 and r.rolname not in ('authenticated','anon','authenticator','service_role','postgres')
 and r.rolcanlogin and r.rolbypassrls and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_catalog.pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and not exists(select from pg_catalog.pg_class c where c.relowner=r.oid and c.relnamespace in ('public'::regnamespace,'private'::regnamespace,'auth'::regnamespace))
 and not has_schema_privilege(current_user,'private','CREATE')
 and not has_schema_privilege(current_user,'public','CREATE')
 and not has_table_privilege(current_user,'auth.users','DELETE')
 and not has_database_privilege(current_user,current_database(),'CREATE')
 and not exists(select from pg_class c where c.relkind in ('r','p','f') and c.relnamespace in
 ('public'::regnamespace,'private'::regnamespace,'auth'::regnamespace,'storage'::regnamespace)
 and has_table_privilege(r.oid,c.oid,'DELETE,TRUNCATE'))
 and not exists(select from pg_namespace n where n.nspname in ('private','auth','storage','public') and has_schema_privilege(r.oid,n.oid,'CREATE'))
 and has_table_privilege(r.oid,'private.removal_permits','DELETE')
 and has_table_privilege(r.oid,'private.removal_plans','DELETE')
 and has_column_privilege(r.oid,'private.removal_operations','applied','UPDATE')
 and not has_column_privilege(r.oid,'private.removal_operations','scope','UPDATE')
 and not has_column_privilege(r.oid,'private.removal_operations','status','UPDATE')
 and not has_any_column_privilege(r.oid,'private.deletion_operations','UPDATE')
 and not has_any_column_privilege(r.oid,'private.removal_completion_guard','UPDATE')
 and has_column_privilege(r.oid,'private.removal_completion','scope','UPDATE')
 and has_column_privilege(r.oid,'private.removal_completion','status','UPDATE')
 and has_column_privilege(r.oid,'private.removal_completion','completed_at','UPDATE')
 and has_column_privilege(r.oid,'private.removal_completion','objects','UPDATE')
 and (t.tgrelid,t.tgname) in (('public.jobs'::regclass,'clean_deleted_job_notifications'),
 ('private.customer_order_receipts'::regclass,'clean_customer_order_receipt'),
 ('private.deletion_operations'::regclass,'clear_completed_deletion_review'))
 and t.tgenabled='O' and not t.tgisinternal
 and has_column_privilege(r.oid,'storage.objects','name','SELECT') limit 4")
        .bind(&approval.login)
        .fetch_all(&mut *db)
        .await?;
    if hooks.len() != 3 {
        return Err(DENIED);
    }
    for (stamp, definition) in hooks {
        let expected = format!(
            "native-cleanup-v1:{}:{:x}",
            approval.login,
            Sha256::digest(definition.as_bytes())
        );
        if stamp.as_deref() != Some(expected.as_str()) {
            return Err(DENIED);
        }
    }
    if fence::fingerprint(db, &approval.login).await? != approval.policy {
        return Err(DENIED);
    }
    Ok(())
}
pub(super) async fn check(db: &mut PgConnection, session: &InvoiceSession) -> Result<()> {
    check_policy(db).await?;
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
