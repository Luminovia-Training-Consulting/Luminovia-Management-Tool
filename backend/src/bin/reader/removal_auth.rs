//! Grant only the creation instant of the already authorized account.
//! A denied query returns no row. An absent account returns one NULL.
use crate::commands::{path, setting, uid};
use luminovia_backend::invoice_repository::removal::fence;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement, UnionType,
    extension::postgres::PgBinOper,
};
use std::io::{self, Write};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

fn restricted_roles(worker: &str, reviewer: &str) -> SelectStatement {
    let legacy = Query::select()
        .expr(1)
        .from(("pg_catalog", "pg_roles"))
        .and_where(Expr::col("rolname").eq("luminovia_removal_auth"))
        .take();
    let access = |function, rights| {
        Expr::from(
            Func::cust(function)
                .arg(c("r", "oid"))
                .arg("auth.users")
                .arg(rights),
        )
    };
    Query::select()
        .expr(crate::profile_handoff::required(
            Func::cust("pg_catalog.count").arg(c("r", "oid")).eq(2),
        ))
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(c("r", "rolname").is_in([worker, reviewer]))
        .and_where(c("r", "rolcanlogin"))
        .and_where(Expr::exists(legacy).not())
        .and_where(
            access(
                "pg_catalog.has_any_column_privilege",
                "SELECT,INSERT,UPDATE",
            )
            .not(),
        )
        .and_where(access("pg_catalog.has_table_privilege", "DELETE,TRUNCATE").not())
        .take()
}

pub(super) fn active_manager(actor: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "r",
                c("r", "user_id").equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "p",
                c("p", "role").equals(("r", "role")),
            )
            .and_where(c("a", "active"))
            .and_where(c("a", "id").eq(actor))
            .and_where(c("p", "permission").eq("users.roles.manage"))
            .take(),
    )
}

fn plan() -> Expr {
    let snapshot = |key| c("d", "snapshot").binary(PgBinOper::GetJsonField, key);
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "deletion_plans"), "d")
            .and_where(c("d", "id").equals(("o", "plan_id")))
            .and_where(c("d", "actor_id").equals(("o", "actor_id")))
            .and_where(c("d", "kind").equals(("o", "kind")))
            .and_where(c("d", "target_id").equals(("o", "target_id")))
            .and_where(snapshot("scope").equals(("o", "scope")))
            .and_where(snapshot("blockers").eq(Expr::val("[]").cast_as("jsonb")))
            .and_where(
                snapshot("hashes")
                    .binary(PgBinOper::CastJsonField, "auth.users")
                    .binary(PgBinOper::Regex, "^[0-9a-f]{64}$"),
            )
            .take(),
    )
}

fn identity(reviewer: &str, worker: &str) -> SelectStatement {
    let execution = Query::select()
        .column(("o", "target_id"))
        .from_as(("private", "removal_operations"), "o")
        .and_where(crate::participant_hooks::worker_session(worker, false))
        .and_where(path().eq("/rpc/deletion_execution"))
        .and_where(
            c("o", "id")
                .cast_as("text")
                .eq(setting("luminovia.removal_operation")),
        )
        .and_where(c("o", "kind").eq("account"))
        .and_where(c("o", "authority").eq("admin"))
        .and_where(c("o", "actor_id").eq(uid()))
        .and_where(c("o", "target_id").ne(uid()))
        .and_where(c("o", "status").is_in(["pending", "failed"]))
        .and_where(c("o", "target_rank").between(0, 3))
        .and_where(plan())
        .and_where(active_manager(c("o", "actor_id")))
        .take();
    let targets = Query::select()
        .column("id")
        .from(("private", "deletion_account_target"))
        .and_where(crate::participant_hooks::worker_session(reviewer, false))
        .and_where(path().is_in(["/rpc/deletion_preview", "/rpc/deletion_confirm"]))
        .union(UnionType::All, execution)
        .take();
    let internal = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    // Legacy readers interpret NULL as absence. A present user must never
    // match their approved digest, even when the profile has been removed.
    Query::select()
        .expr_as(
            Expr::case(c("u", "id").is_not_null(), Expr::val("").cast_as("text"))
                .finally(Option::<String>::None),
            "fingerprint",
        )
        .expr_as(c("u", "created_at"), "identity_created_at")
        .from_subquery(targets, "target")
        .join_as(
            JoinType::LeftJoin,
            ("auth", "users"),
            "u",
            c("u", "id").equals(("target", "id")),
        )
        .and_where(
            c("target", "id")
                .cast_as("text")
                .eq(setting("luminovia.removal_account")),
        )
        .and_where(c("target", "id").ne(uid()))
        .and_where(
            c("u", "id")
                .is_null()
                .or(c("u", "created_at").is_not_null()),
        )
        .and_where(Expr::exists(internal))
        .take()
}

pub(super) fn install(out: &mut impl Write, reviewer: &str, worker: &str) -> io::Result<()> {
    if !fence::valid(worker) || !fence::valid(reviewer) || worker == reviewer {
        return Err(io::Error::other("expected distinct dedicated logins"));
    }
    let roles = restricted_roles(worker, reviewer).to_string(PostgresQueryBuilder);
    let rows = identity(reviewer, worker).to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"{roles};
create or replace view private.removal_account_identity with(security_barrier=true) as {rows};
revoke all on private.removal_account_identity from public,anon,authenticated,service_role;
grant select on private.removal_account_identity to "{reviewer}","{worker}";"#
    )
}
