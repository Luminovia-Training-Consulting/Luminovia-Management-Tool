//! Separate operator installation for the confirmed assignment worker only.
//! The caller owns the installer transaction and the restricted removal login.
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login == "public" || !luminovia_backend::invoice_repository::removal::fence::valid(login) {
        return Err(io::Error::other("invalid assignment removal login"));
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

-- No foreign key to a disappearing claim. The transaction identifier and
-- permit bind this proof across the physical delete. Never trust a job or
-- lecturer supplied via a mutable connection setting.
create table if not exists private.removal_assignment_links(
 tx xid8 primary key default pg_current_xact_id(),
 operation_id uuid not null,job_id uuid not null,lecturer_id uuid not null,
 permit_id uuid not null default nullif(current_setting('private.deletion_permit',true),'')::uuid
);
select (case when exists(select from pg_class where oid='private.removal_assignment_links'::regclass
 and relkind='r' and relowner=current_user::regrole)
 then '{login}' else '' end)::regrole;
revoke all on private.removal_assignment_links from public,anon,authenticated,service_role,"{login}";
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
 and o.kind='assignment' and o.authority='admin' and o.organisation_id is null
 and o.authorization_context='{{}}'::jsonb and not o.applied and o.status in ('pending','failed')
 and exists(select from private.installation_identity where singleton and edition='internal')
 and exists(select from public.profiles a join public.user_roles u on u.user_id=a.id
 join public.role_permissions r using(role) where a.id=o.actor_id and a.active
 and u.role in ('owner','admin') and r.permission='users.manage')"#
    );
    for (name, query, grants) in [
        ("gate", gate.as_str(), ""),
        (
            "job",
            r#"select j.id,j.status,j.capacity,true lock_only from public.jobs j
 where exists(select from private.removal_assignment_gate g join public.job_claims c
 on c.id=g.target_id where c.job_id=j.id)"#,
            "select,update(lock_only)",
        ),
        (
            "capture",
            r#"select operation_id,job_id,lecturer_id from private.removal_assignment_links x
 where x.tx=pg_current_xact_id() and exists(select from private.removal_assignment_gate g
 join public.job_claims c on c.id=g.target_id where g.id=x.operation_id and g.permit_id=x.permit_id
 and c.job_id=x.job_id and c.lecturer_id=x.lecturer_id) with local check option"#,
            "insert(operation_id,job_id,lecturer_id)",
        ),
        (
            "release",
            r#"select operation_id,job_id,lecturer_id from private.removal_assignment_links x
 where x.tx=pg_current_xact_id() and exists(select from private.removal_assignment_gate g
 where g.id=x.operation_id and g.permit_id=x.permit_id and not exists(select from public.job_claims c where c.id=g.target_id))"#,
            "select(operation_id),delete",
        ),
        (
            "departed",
            r#"select x.job_id,x.lecturer_id from private.removal_assignment_release x
 where not exists(select from public.job_claims c where c.job_id=x.job_id
 and c.lecturer_id=x.lecturer_id and c.status='confirmed')"#,
            "",
        ),
        (
            "rooms",
            r#"select id,owner_id,true lock_only from public.chat_rooms r
 where r.kind='lecturer_course' and r.job_id in(select job_id from private.removal_assignment_release)"#,
            "select,update(lock_only)",
        ),
        (
            "member_limits",
            r#"select room_id,user_id,removed_at from public.chat_members m
 where (m.removed_at is null or m.removed_at between transaction_timestamp() and clock_timestamp())
 and exists(select from private.removal_assignment_departed x join public.chat_rooms r on r.job_id=x.job_id
 where r.kind='lecturer_course' and r.id=m.room_id and m.user_id=x.lecturer_id) with local check option"#,
            "",
        ),
        (
            "members",
            "select room_id,user_id,removed_at from private.removal_assignment_member_limits where removed_at is null",
            "select,update(removed_at)",
        ),
        (
            "successors",
            r#"select r.id room_id,c.id,c.lecturer_id,c.created_at
 from private.removal_assignment_departed x join public.chat_rooms r on r.job_id=x.job_id and r.kind='lecturer_course'
 join public.job_claims c on c.job_id=r.job_id and c.status='confirmed'
 join public.chat_members m on m.room_id=r.id and m.user_id=c.lecturer_id and m.removed_at is null
 join public.profiles p on p.id=c.lecturer_id and p.active where exists(select from public.user_roles u
 where u.user_id=p.id and u.role in ('admin','owner','management','senior_lecturer','lecturer'))"#,
            "select",
        ),
        (
            "owner_limits",
            r#"select id,owner_id from public.chat_rooms r
 where kind='lecturer_course' and exists(select from private.removal_assignment_departed x where x.job_id=r.job_id
 and (r.owner_id=x.lecturer_id or r.owner_id is not distinct from
 (select s.lecturer_id from private.removal_assignment_successors s where s.room_id=r.id order by s.created_at,s.id limit 1)))
 with local check option"#,
            "",
        ),
        (
            "owners",
            r#"select id,owner_id from private.removal_assignment_owner_limits
 where owner_id in(select lecturer_id from private.removal_assignment_departed)"#,
            "select,update(owner_id)",
        ),
        (
            "capacity",
            r#"select id,status,capacity from public.jobs where status<>'archived'
 and id in(select job_id from private.removal_assignment_release) with local check option"#,
            "select,update(status,capacity)",
        ),
    ] {
        writeln!(out,"create or replace view private.removal_assignment_{name} with(security_barrier=true) as {query};
 revoke all on private.removal_assignment_{name} from public,anon,authenticated,service_role,\"{login}\";")?;
        if !grants.is_empty() {
            writeln!(
                out,
                "grant {grants} on private.removal_assignment_{name} to \"{login}\";"
            )?;
        }
    }
    use sea_query::{
        Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query,
        extension::postgres::PgBinOper,
    };
    let details = Expr::col(("a", "details"));
    let released = Query::select()
        .expr(1)
        .from_as(("private", "removal_assignment_release"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("x", "job_id")),
        )
        .and_where(Expr::col(("j", "status")).ne("archived"))
        .and_where(Expr::col(("x", "job_id")).equals(("a", "resource_id")))
        .and_where(
            details
                .clone()
                .binary(PgBinOper::CastJsonField, "operation_id")
                .eq(Expr::col(("x", "operation_id")).cast_as("text")),
        )
        .and_where(
            Func::cust("pg_catalog.jsonb_typeof")
                .arg(
                    details
                        .clone()
                        .binary(PgBinOper::GetJsonField, "remaining_confirmed"),
                )
                .eq("number"),
        )
        .and_where(
            details
                .sub("operation_id")
                .sub("remaining_confirmed")
                .eq(Expr::val("{}").cast_as("jsonb")),
        )
        .take();
    let filter = Expr::col(("a", "actor_id"))
        .eq(crate::commands::uid())
        .and(Expr::col(("a", "action")).eq("assignment.deletion.applied"))
        .and(Expr::exists(released));
    let audit = Query::select()
        .columns(["actor_id", "action", "resource_id", "details"])
        .from_as(("public", "audit_events"), "a")
        .and_where(filter.clone())
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"create or replace view private.removal_assignment_audit with(security_barrier=true) as {audit} with local check option;
 revoke all on private.removal_assignment_audit from public,anon,authenticated,service_role,"{login}";"#
    )?;
    super::audit_producers::REMOVAL.source(out, login, filter)?;
    writeln!(
        out,
        r#"grant insert(actor_id,action,resource_id,details) on private.removal_assignment_audit to "{login}";"#
    )
}
