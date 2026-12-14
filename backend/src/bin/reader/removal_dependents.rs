//! Separate operator installation for the confirmed dependent worker only.
//! The caller owns the installer transaction and the restricted removal login.
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login == "public" || !luminovia_backend::invoice_repository::removal::fence::valid(login) {
        return Err(io::Error::other("invalid dependent removal login"));
    }
    writeln!(
        out,
        r#"
select (case when exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin and r.rolbypassrls
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and not has_schema_privilege(r.oid,'private','CREATE')
 and has_table_privilege(r.oid,'public.job_claims','SELECT')
 and has_table_privilege(r.oid,'private.removal_permits','DELETE')
 and has_column_privilege(r.oid,'private.removal_operations','applied','UPDATE')
 and not has_column_privilege(r.oid,'public.jobs','status','UPDATE')
 and not has_column_privilege(r.oid,'public.chat_rooms','owner_id','UPDATE')
 and not has_column_privilege(r.oid,'public.chat_members','removed_at','UPDATE'))
 then '{login}' else '' end)::regrole;

-- No foreign key to the disappearing profile or claims. The transaction identifier and
-- permit bind this proof across the physical delete. Never trust a job supplied
-- via a mutable connection setting.
create table if not exists private.removal_dependent_links(
 tx xid8 not null default pg_current_xact_id(),
 operation_id uuid not null,job_id uuid not null,primary key(tx,job_id),
 permit_id uuid not null default nullif(current_setting('private.deletion_permit',true),'')::uuid
);
select (case when exists(select from pg_class where oid='private.removal_dependent_links'::regclass
 and relkind='r' and relowner=current_user::regrole)
 then '{login}' else '' end)::regrole;
revoke all on private.removal_dependent_links from public,anon,authenticated,service_role,"{login}";
"#
    )?;
    let gate = format!(
        r#"select o.id,o.target_id,p.id permit_id from private.deletion_operations o
 join private.deletion_permits p on p.operation_id=o.id and p.actor_id=o.actor_id
 where session_user='{login}'::name and current_user=session_user
 and current_setting('role')='none' and current_setting('session_replication_role')='origin'
 and current_setting('request.path',true)='/rpc/deletion_execution'
 and p.id=nullif(current_setting('private.deletion_permit',true),'')::uuid
 and p.expires_at>clock_timestamp() and o.actor_id=auth.uid()
 and o.id=nullif(current_setting('private.deletion_operation',true),'')::uuid
 and o.id=nullif(current_setting('luminovia.removal_operation',true),'')::uuid
 and o.kind='account' and o.authority='admin' and o.organisation_id is null
 and o.authorization_context='{{}}'::jsonb and not o.applied and o.status in ('pending','failed')
 and o.target_id<>o.actor_id and o.target_rank between 0 and 3
 and exists(select from private.installation_identity where singleton and edition='internal')
 and exists(select from public.profiles a join public.user_roles u on u.user_id=a.id
 join public.role_permissions r using(role) where a.id=o.actor_id and a.active and r.permission='users.roles.manage')
 and (exists(select from public.user_roles u where u.user_id=o.actor_id and u.role='admin')
   or (o.target_rank<2 and exists(select from public.user_roles u where u.user_id=o.actor_id and u.role='management')
       and not exists(select from public.user_roles u where u.user_id=o.target_id and u.role in ('admin','management')))
   or (o.target_rank=0 and exists(select from public.user_roles u where u.user_id=o.actor_id and u.role in
       ('senior_lecturer','lecturer','client','participant','guest'))
       and not exists(select from public.user_roles u where u.user_id=o.target_id and u.role in
       ('admin','management','senior_lecturer','lecturer','client','participant','guest'))))"#
    );
    for (name, query, grants) in [
        ("gate", gate.as_str(), ""),
        (
            "target",
            r#"select g.id,g.permit_id,g.target_id from private.removal_dependent_gate g
 join public.profiles p on p.id=g.target_id and not p.active"#,
            "select(target_id)",
        ),
        (
            "jobs",
            r#"select j.id,true lock_only from public.jobs j
 where exists(select from private.removal_dependent_target t join public.job_claims c
 on c.lecturer_id=t.target_id where c.job_id=j.id)"#,
            "select,update(lock_only)",
        ),
        (
            "capture",
            r#"select operation_id,job_id from private.removal_dependent_links x
 where x.tx=pg_current_xact_id() and exists(select from private.removal_dependent_target t
 join public.job_claims c on c.lecturer_id=t.target_id where t.id=x.operation_id and t.permit_id=x.permit_id
 and c.job_id=x.job_id) with local check option"#,
            "insert(operation_id,job_id)",
        ),
        (
            "rooms",
            r#"select id,true lock_only from public.chat_rooms r
 where r.owner_id in(select target_id from private.removal_dependent_target)"#,
            "select,update(lock_only)",
        ),
        (
            "staff",
            r#"select m.room_id,m.user_id from public.chat_members m
 join public.profiles p on p.id=m.user_id and p.active
 join private.removal_dependent_rooms r on r.id=m.room_id
 where m.removed_at is null and exists(select from public.user_roles u where u.user_id=m.user_id
 and u.role in ('admin','owner','management','senior_lecturer','lecturer'))"#,
            "select",
        ),
        (
            "owner_limits",
            r#"select id,owner_id from public.chat_rooms r
 where exists(select from private.removal_dependent_target t where r.owner_id=t.target_id or
 r.owner_id is not distinct from (select m.user_id from public.chat_members m
 join public.profiles p on p.id=m.user_id and p.active where m.room_id=r.id and m.removed_at is null
 and m.user_id<>t.target_id and exists(select from public.user_roles u where u.user_id=m.user_id
 and u.role in ('admin','owner','management','senior_lecturer','lecturer')) order by m.user_id limit 1))
 with local check option"#,
            "",
        ),
        (
            "owners",
            r#"select id,owner_id from private.removal_dependent_owner_limits
 where owner_id in(select target_id from private.removal_dependent_target)"#,
            "select,update(owner_id)",
        ),
        (
            "release",
            r#"select operation_id,job_id from private.removal_dependent_links x
 where x.tx=pg_current_xact_id() and exists(select from private.removal_dependent_gate g
 where g.id=x.operation_id and g.permit_id=x.permit_id
 and not exists(select from public.profiles p where p.id=g.target_id)
 and not exists(select from public.job_claims c where c.lecturer_id=g.target_id))"#,
            "select(operation_id),delete",
        ),
        (
            "capacity",
            r#"select id,status,capacity from public.jobs where status in ('published','filled')
 and id in(select job_id from private.removal_dependent_release) with local check option"#,
            "select,update(status,capacity)",
        ),
    ] {
        writeln!(out,"create or replace view private.removal_dependent_{name} with(security_barrier=true) as {query};
 revoke all on private.removal_dependent_{name} from public,anon,authenticated,service_role,\"{login}\";")?;
        if !grants.is_empty() {
            writeln!(
                out,
                "grant {grants} on private.removal_dependent_{name} to \"{login}\";"
            )?;
        }
    }
    Ok(())
}
