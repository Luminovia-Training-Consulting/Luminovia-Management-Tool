//! Installer-only permissions for the caller-bound deletion worker.
//! Keep the original trigger handlers for every non-native writer.
use luminovia_backend::invoice_repository::removal::fence;
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, worker: &str) -> io::Result<()> {
    if !fence::valid(worker) {
        return Err(io::Error::other("invalid cleanup executor"));
    }
    let complete = command(worker, "complete");
    writeln!(
        out,
        r#"
-- Neither the physical operations table nor the general operation view
-- accepts a scope rewrite. Only an applied, reviewed transition can clear it.
revoke update(status,completed_at,objects,scope) on private.removal_operations from "{worker}";
create or replace view private.removal_completion_guard with(security_barrier=true) as
 select o.id,o.actor_id,o.plan_id,o.kind,o.target_id,o.applied,o.status,o.completed_at,o.objects,o.scope
 from private.removal_operations o where o.applied and o.actor_id=auth.uid()
 and o.id::text=current_setting('private.deletion_operation',true) and ({complete})
 and exists(select from private.deletion_permits p
 where p.operation_id=o.id and p.actor_id=o.actor_id
 and p.id::text=current_setting('private.deletion_permit',true)
 and p.expires_at>clock_timestamp())
 and exists(select from private.deletion_plans plan where plan.id=o.plan_id
 and plan.actor_id=o.actor_id and plan.kind=o.kind and plan.target_id=o.target_id
 and plan.snapshot->'blockers'='[]'::jsonb
 and ((o.status in ('pending','failed') and o.scope=plan.snapshot->'scope')
 or (o.status='completed' and o.completed_at is not null
 and o.scope='[]'::jsonb and o.objects='[]'::jsonb)))
 with local check option;
create or replace view private.removal_completion with(security_barrier=true) as
 select * from private.removal_completion_guard where status in ('pending','failed');
create or replace view private.removal_plans with(security_barrier=true) as
 select p.id,p.actor_id,p.kind,p.target_id from private.deletion_plans p
 where ({complete}) and exists(
 select from private.removal_operations o join private.deletion_permits perm
 on perm.operation_id=o.id and perm.actor_id=o.actor_id and perm.expires_at>clock_timestamp()
 where o.id::text=current_setting('private.deletion_operation',true)
 and perm.id::text=current_setting('private.deletion_permit',true)
 and o.actor_id=auth.uid() and o.kind=p.kind and o.target_id=p.target_id
 and o.status='completed' and o.applied and o.scope='[]'::jsonb and o.objects='[]'::jsonb);
revoke all on private.removal_completion_guard,private.removal_completion,private.removal_plans
 from public,anon,authenticated,service_role,"{worker}";
grant select,update(status,completed_at,objects,scope) on private.removal_completion to "{worker}";
grant select,delete on private.removal_plans to "{worker}";
"#
    )?;
    let apply = command(worker, "apply");
    for (table, name, event, native, function_hash, trigger_hash) in [
        ("public.jobs", "clean_deleted_job_notifications", "after delete",
         format!("({apply}) and old.id::text=any(string_to_array(current_setting('luminovia.cleanup_jobs',true),','))"),
         "11441443dca45e3f14a0b4aa7947fb71ec437406ed79a42ef56b20cae43fe9a0",
         "2cb60134d2f1ee5988f25643c41c885bd8172f514a5aa5a1437348e3c8ff87b5"),
        ("private.customer_order_receipts", "clean_customer_order_receipt", "after delete",
         format!("({apply}) and old.notification_id::text=any(string_to_array(current_setting('luminovia.cleanup_receipts',true),','))"),
         "5a4f9a00e26ce41ac5c9d06560c35586dd6b95493e566977a95e3b28dafd468e",
         "4e8861744adda73171a23166d641bee67b6cb6c954dc243fed568a43199d6c94"),
        ("private.deletion_operations", "clear_completed_deletion_review", "before update of status",
         format!("({complete}) and new.id::text=current_setting('private.deletion_operation',true)
             and old.id=new.id and old.actor_id=new.actor_id and new.applied and new.scope='[]'::jsonb
             and new.objects='[]'::jsonb and new.completed_at is not null"),
         "e67d2f45386996c214cb6264024fea397c89a68b49d50f850d572a76c8b67acc",
         "6c1209cbc390cc9f7550df0eb4cba930005a3c91b1f7d7dafb749eda411c42d1"),
    ] {
        let transition=if table=="private.deletion_operations" {
            "new.status='completed' and old.status<>'completed' and "
        } else { "" };
        // Never use missing transaction settings as permission to skip a hook.
        writeln!(out,r#"
lock table {table} in share row exclusive mode;
select (case when exists(
 select from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 and t.tgfoid='private.{name}()'::regprocedure and t.tgenabled='O' and not t.tgisinternal
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{function_hash}'
 and ((obj_description(t.oid,'pg_trigger') is null
 and encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')='{trigger_hash}')
 or obj_description(t.oid,'pg_trigger')='native-cleanup-v1:{worker}:'||
 encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')))
 then '{worker}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ({transition}(({native}) is not true)) execute function private.{name}();
select format('comment on trigger {name} on {table} is %L',
 'native-cleanup-v1:{worker}:'||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex'))
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
\gexec
"#)?;
    }
    Ok(())
}

fn command(worker: &str, action: &str) -> String {
    format!(
        r#"session_user='{worker}'::name and current_setting('role')='none'
 and current_setting('request.path',true)='/rpc/deletion_execution'
 and nullif(current_setting('private.deletion_operation',true),'')=current_setting('luminovia.removal_operation',true)
 and nullif(current_setting('private.deletion_permit',true),'') is not null
 and current_setting('luminovia.removal_cleanup',true)='{action}:'||
 current_setting('private.deletion_operation',true)||':'||current_setting('private.deletion_permit',true)"#
    )
}
