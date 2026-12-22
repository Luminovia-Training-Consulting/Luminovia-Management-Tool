//! Separate operator installation for the confirmed dependent worker only.
//! The caller owns the installer transaction and the restricted removal login.
use std::io::{self, Write};

use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};

mod gate {
    use crate::commands::{setting, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn col(table: &'static str, field: &'static str) -> Expr {
        Expr::col((table, field))
    }

    fn role(user: &'static str, roles: &[&'static str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "u")
                .and_where(col("u", "user_id").equals(("o", user)))
                .and_where(col("u", "role").is_in(roles.iter().copied()))
                .take(),
        )
    }

    pub(super) fn statement(login: &str) -> SelectStatement {
        let internal = Query::select()
            .expr(1)
            .from(("private", "installation_identity"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        let authority = Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                col("u", "user_id").equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "r",
                col("r", "role").equals(("u", "role")),
            )
            .and_where(col("a", "id").equals(("o", "actor_id")))
            .and_where(col("a", "active"))
            .and_where(col("r", "permission").eq("users.roles.manage"))
            .take();
        Query::select()
            .columns([("o", "id"), ("o", "target_id")])
            .expr_as(col("p", "id"), "permit_id")
            .from_as(("private", "deletion_operations"), "o")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_permits"),
                "p",
                col("p", "operation_id")
                    .equals(("o", "id"))
                    .and(col("p", "actor_id").equals(("o", "actor_id"))),
            )
            .and_where(
                Expr::custom_keyword("SESSION_USER")
                    .eq(Expr::val(login.to_owned()).cast_as("name")),
            )
            .and_where(
                Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")),
            )
            .and_where(
                Func::cust("pg_catalog.current_setting")
                    .arg("role")
                    .eq("none"),
            )
            .and_where(
                Func::cust("pg_catalog.current_setting")
                    .arg("session_replication_role")
                    .eq("origin"),
            )
            .and_where(setting("request.path").eq("/rpc/deletion_execution"))
            .and_where(col("p", "id").eq(setting_uuid("private.deletion_permit")))
            .and_where(col("p", "expires_at").gt(Func::cust("pg_catalog.clock_timestamp")))
            .and_where(col("o", "actor_id").eq(uid()))
            .and_where(col("o", "id").eq(setting_uuid("private.deletion_operation")))
            .and_where(col("o", "id").eq(setting_uuid("luminovia.removal_operation")))
            .and_where(col("o", "kind").eq("account"))
            .and_where(col("o", "authority").eq("admin"))
            .and_where(col("o", "organisation_id").is_null())
            .and_where(col("o", "authorization_context").eq(Expr::val("{}").cast_as("jsonb")))
            .and_where(col("o", "applied").not())
            .and_where(col("o", "status").is_in(["pending", "failed"]))
            .and_where(Expr::exists(internal))
            .and_where(col("o", "target_id").ne(col("o", "actor_id")))
            .and_where(col("o", "target_rank").between(0, 3))
            .and_where(Expr::exists(authority))
            .and_where(
                role("actor_id", &["admin"])
                    .or(col("o", "target_rank")
                        .lt(2)
                        .and(role("actor_id", &["management"]))
                        .and(role("target_id", &["admin", "management"]).not()))
                    .or(col("o", "target_rank")
                        .eq(0)
                        .and(role(
                            "actor_id",
                            &[
                                "senior_lecturer",
                                "lecturer",
                                "client",
                                "participant",
                                "guest",
                            ],
                        ))
                        .and(
                            role(
                                "target_id",
                                &[
                                    "admin",
                                    "management",
                                    "senior_lecturer",
                                    "lecturer",
                                    "client",
                                    "participant",
                                    "guest",
                                ],
                            )
                            .not(),
                        )),
            )
            .take()
    }

    #[test]
    fn gate_preserves_separate_permission_and_rank_checks() {
        let sql = statement("dependent_login").to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains("users.roles.manage"), "{sql}");
        assert!(sql.contains("BETWEEN 0 AND 3"), "{sql}");
        assert!(sql.contains("CURRENT_USER = SESSION_USER"), "{sql}");
    }
}
mod links {
    //! Typed target and post-delete dependent removal projections.
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    pub(super) fn target() -> SelectStatement {
        Query::select()
            .columns([("g", "id"), ("g", "permit_id"), ("g", "target_id")])
            .from_as(("private", "removal_dependent_gate"), "g")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("g", "target_id"))
                    .and(Expr::col(("p", "active")).eq(false)),
            )
            .take()
    }

    pub(super) fn jobs() -> SelectStatement {
        Query::select()
            .column(("j", "id"))
            .expr_as(Expr::val(true), "lock_only")
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::exists(
                one("private", "removal_dependent_target", "t")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "job_claims"),
                        "c",
                        Expr::col(("c", "lecturer_id")).equals(("t", "target_id")),
                    )
                    .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                    .take(),
            ))
            .take()
    }

    pub(super) fn capture() -> SelectStatement {
        Query::select()
            .columns([("x", "operation_id"), ("x", "job_id")])
            .from_as(("private", "removal_dependent_links"), "x")
            .and_where(Expr::col(("x", "tx")).eq(Func::cust("pg_catalog.pg_current_xact_id")))
            .and_where(Expr::exists(
                one("private", "removal_dependent_target", "t")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "job_claims"),
                        "c",
                        Expr::col(("c", "lecturer_id")).equals(("t", "target_id")),
                    )
                    .and_where(Expr::col(("t", "id")).equals(("x", "operation_id")))
                    .and_where(Expr::col(("t", "permit_id")).equals(("x", "permit_id")))
                    .and_where(Expr::col(("c", "job_id")).equals(("x", "job_id")))
                    .take(),
            ))
            .take()
    }

    pub(super) fn release() -> SelectStatement {
        Query::select()
            .columns([("x", "operation_id"), ("x", "job_id")])
            .from_as(("private", "removal_dependent_links"), "x")
            .and_where(Expr::col(("x", "tx")).eq(Func::cust("pg_catalog.pg_current_xact_id")))
            .and_where(Expr::exists(
                one("private", "removal_dependent_gate", "g")
                    .and_where(Expr::col(("g", "id")).equals(("x", "operation_id")))
                    .and_where(Expr::col(("g", "permit_id")).equals(("x", "permit_id")))
                    .and_where(
                        Expr::exists(
                            one("public", "profiles", "p")
                                .and_where(Expr::col(("p", "id")).equals(("g", "target_id")))
                                .take(),
                        )
                        .not(),
                    )
                    .and_where(
                        Expr::exists(
                            one("public", "job_claims", "c")
                                .and_where(
                                    Expr::col(("c", "lecturer_id")).equals(("g", "target_id")),
                                )
                                .take(),
                        )
                        .not(),
                    )
                    .take(),
            ))
            .take()
    }

    pub(super) fn capacity() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("j", "status"), ("j", "capacity")])
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
            .and_where(
                Expr::col(("j", "id")).in_subquery(
                    Query::select()
                        .column("job_id")
                        .from(("private", "removal_dependent_release"))
                        .take(),
                ),
            )
            .take()
    }
}
mod rooms {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn rooms() -> SelectStatement {
        Query::select()
            .columns([("r", "id")])
            .expr_as(Expr::val(true), "lock_only")
            .from_as(("public", "chat_rooms"), "r")
            .and_where(
                Expr::col(("r", "owner_id")).in_subquery(
                    Query::select()
                        .column("target_id")
                        .from(("private", "removal_dependent_target"))
                        .take(),
                ),
            )
            .take()
    }

    pub(super) fn staff() -> SelectStatement {
        let privileged = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("m", "user_id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]))
            .take();
        Query::select()
            .columns([("m", "room_id"), ("m", "user_id")])
            .from_as(("public", "chat_members"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "removal_dependent_rooms"),
                "r",
                Expr::col(("r", "id")).equals(("m", "room_id")),
            )
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .and_where(Expr::exists(privileged))
            .take()
    }

    pub(super) fn owner_limits() -> SelectStatement {
        let privileged_other = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("m", "user_id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]))
            .take();
        let successor = Query::select()
            .column(("m", "user_id"))
            .from_as(("public", "chat_members"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(Expr::col(("m", "room_id")).equals(("r", "id")))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .and_where(Expr::col(("m", "user_id")).ne(Expr::col(("t", "target_id"))))
            .and_where(Expr::exists(privileged_other))
            .order_by(("m", "user_id"), sea_query::Order::Asc)
            .limit(1)
            .take();
        let successor = Expr::SubQuery(None, Box::new(successor.into()));
        let target = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "removal_dependent_target"), "t")
            .and_where(
                Expr::col(("r", "owner_id"))
                    .equals(("t", "target_id"))
                    .or(crate::commands::distinct(Expr::col(("r", "owner_id")), successor).not()),
            )
            .take();
        Query::select()
            .columns([("r", "id"), ("r", "owner_id")])
            .from_as(("public", "chat_rooms"), "r")
            .and_where(Expr::exists(target))
            .take()
    }

    pub(super) fn owners() -> SelectStatement {
        Query::select()
            .columns([
                ("removal_dependent_owner_limits", "id"),
                ("removal_dependent_owner_limits", "owner_id"),
            ])
            .from(("private", "removal_dependent_owner_limits"))
            .and_where(
                Expr::col(("removal_dependent_owner_limits", "owner_id")).in_subquery(
                    Query::select()
                        .column("target_id")
                        .from(("private", "removal_dependent_target"))
                        .take(),
                ),
            )
            .take()
    }
}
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
