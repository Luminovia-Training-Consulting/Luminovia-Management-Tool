//! Separate operator installation for the confirmed assignment worker only.
//! The caller owns the installer transaction and the restricted removal login.
use std::io::{self, Write};

use sea_query::{
    Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, extension::postgres::PgBinOper,
};

use crate::{trigger_verification::role_check, worker_login};

#[path = "removal_assignment/gate.rs"]
mod gate;
#[path = "removal_assignment/links.rs"]
mod links;
#[path = "removal_assignment/rooms.rs"]
mod rooms;

pub(super) fn privileges(login: &str) -> String {
    let mut role = worker_login::removal(login);
    for (kind, relation, column, access, allowed) in [
        ("schema", "private", None, "CREATE", false),
        ("table", "public.job_claims", None, "SELECT", true),
        ("table", "private.removal_permits", None, "DELETE", true),
        (
            "column",
            "private.removal_operations",
            Some("applied"),
            "UPDATE",
            true,
        ),
        ("column", "public.jobs", Some("status"), "UPDATE", false),
        (
            "column",
            "public.chat_rooms",
            Some("owner_id"),
            "UPDATE",
            false,
        ),
        (
            "column",
            "public.chat_members",
            Some("removed_at"),
            "UPDATE",
            false,
        ),
    ] {
        let mut check = Func::cust(format!("pg_catalog.has_{kind}_privilege"))
            .arg(Expr::col(("r", "oid")))
            .arg(relation);
        if let Some(column) = column {
            check = check.arg(column);
        }
        let check = Expr::from(check.arg(access));
        role.and_where(if allowed { check } else { check.not() });
    }
    role_check(login, Expr::exists(role))
}

fn relation_owner(login: &str) -> String {
    let owned = Query::select()
        .expr(1)
        .from(("pg_catalog", "pg_class"))
        .and_where(
            Expr::col("oid").eq(Expr::val("private.removal_assignment_links").cast_as("regclass")),
        )
        .and_where(Expr::col("relkind").eq("r"))
        .and_where(
            Expr::col("relowner").eq(
                Expr::from(sea_query::Keyword::Custom("CURRENT_USER".into())).cast_as("regrole"),
            ),
        )
        .take();
    role_check(login, Expr::exists(owned))
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login == "public" || !luminovia_backend::invoice_repository::removal::fence::valid(login) {
        return Err(io::Error::other("invalid assignment removal login"));
    }
    let privileges = privileges(login);
    let owner = relation_owner(login);
    writeln!(
        out,
        r#"
{privileges};

-- No foreign key to a disappearing claim. The transaction identifier and
-- permit bind this proof across the physical delete. Never trust a job or
-- lecturer supplied via a mutable connection setting.
create table if not exists private.removal_assignment_links(
 tx xid8 primary key default pg_current_xact_id(),
 operation_id uuid not null,job_id uuid not null,lecturer_id uuid not null,
 permit_id uuid not null default nullif(current_setting('private.deletion_permit',true),'')::uuid
);
{owner};
revoke all on private.removal_assignment_links from public,anon,authenticated,service_role,"{login}";
"#
    )?;
    for (name, query, check, grants) in [
        ("gate", gate::statement(login), false, ""),
        ("job", links::job(), false, "select,update(lock_only)"),
        (
            "capture",
            links::capture(),
            true,
            "insert(operation_id,job_id,lecturer_id)",
        ),
        (
            "release",
            links::release(),
            false,
            "select(operation_id),delete",
        ),
        ("departed", links::departed(), false, ""),
        ("rooms", rooms::rooms(), false, "select,update(lock_only)"),
        ("member_limits", rooms::member_limits(), true, ""),
        (
            "members",
            rooms::members(),
            false,
            "select,update(removed_at)",
        ),
        ("successors", rooms::successors(), false, "select"),
        ("owner_limits", rooms::owner_limits(), true, ""),
        ("owners", rooms::owners(), false, "select,update(owner_id)"),
        (
            "capacity",
            links::capacity(),
            true,
            "select,update(status,capacity)",
        ),
    ] {
        let query = query.to_string(PostgresQueryBuilder);
        let check = if check {
            " with local check option"
        } else {
            ""
        };
        writeln!(out,"create or replace view private.removal_assignment_{name} with(security_barrier=true) as {query}{check};
 revoke all on private.removal_assignment_{name} from public,anon,authenticated,service_role,\"{login}\";")?;
        if !grants.is_empty() {
            writeln!(
                out,
                "grant {grants} on private.removal_assignment_{name} to \"{login}\";"
            )?;
        }
    }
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
