//! Separate operator installation for the confirmed dependent worker only.
//! The caller owns the installer transaction and the restricted removal login.
use std::io::{self, Write};

use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};

#[path = "removal_dependents/gate.rs"]
mod gate;
#[path = "removal_dependents/links.rs"]
mod links;
#[path = "removal_dependents/rooms.rs"]
mod rooms;

fn relation_owner(login: &str) -> String {
    let owned = Query::select()
        .expr(1)
        .from(("pg_catalog", "pg_class"))
        .and_where(
            Expr::col("oid").eq(Expr::val("private.removal_dependent_links").cast_as("regclass")),
        )
        .and_where(Expr::col("relkind").eq("r"))
        .and_where(
            Expr::col("relowner").eq(Expr::custom_keyword("CURRENT_USER").cast_as("regrole")),
        )
        .take();
    crate::trigger_verification::role_check(login, Expr::exists(owned))
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login == "public" || !luminovia_backend::invoice_repository::removal::fence::valid(login) {
        return Err(io::Error::other("invalid dependent removal login"));
    }
    let privileges = super::removal_assignment::privileges(login);
    let owner = relation_owner(login);
    writeln!(
        out,
        r#"
{privileges};

-- No foreign key to the disappearing profile or claims. The transaction identifier and
-- permit bind this proof across the physical delete. Never trust a job supplied
-- via a mutable connection setting.
create table if not exists private.removal_dependent_links(
 tx xid8 not null default pg_current_xact_id(),
 operation_id uuid not null,job_id uuid not null,primary key(tx,job_id),
 permit_id uuid not null default nullif(current_setting('private.deletion_permit',true),'')::uuid
);
{owner};
revoke all on private.removal_dependent_links from public,anon,authenticated,service_role,"{login}";
"#
    )?;
    for (name, query, check, grants) in [
        ("gate", gate::statement(login), false, ""),
        ("target", links::target(), false, "select(target_id)"),
        ("jobs", links::jobs(), false, "select,update(lock_only)"),
        (
            "capture",
            links::capture(),
            true,
            "insert(operation_id,job_id)",
        ),
        ("rooms", rooms::rooms(), false, "select,update(lock_only)"),
        ("staff", rooms::staff(), false, "select"),
        ("owner_limits", rooms::owner_limits(), true, ""),
        ("owners", rooms::owners(), false, "select,update(owner_id)"),
        (
            "release",
            links::release(),
            false,
            "select(operation_id),delete",
        ),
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
        writeln!(out,"create or replace view private.removal_dependent_{name} with(security_barrier=true) as {query}{check};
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
