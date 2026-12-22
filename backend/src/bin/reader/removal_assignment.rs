//! Separate operator installation for the confirmed assignment worker only.
//! The caller owns the installer transaction and the restricted removal login.
use std::io::{self, Write};

use sea_query::{
    Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, extension::postgres::PgBinOper,
};

use crate::{trigger_verification::role_check, worker_login};

mod gate {
    use crate::commands::{setting, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn col(table: &'static str, field: &'static str) -> Expr {
        Expr::col((table, field))
    }

    pub(super) fn statement(login: &str) -> SelectStatement {
        let internal = Query::select()
            .expr(1)
            .from(("private", "installation_identity"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        let admin = Query::select()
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
            .and_where(col("u", "role").is_in(["owner", "admin"]))
            .and_where(col("r", "permission").eq("users.manage"))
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
            .and_where(col("o", "kind").eq("assignment"))
            .and_where(col("o", "authority").eq("admin"))
            .and_where(col("o", "organisation_id").is_null())
            .and_where(col("o", "authorization_context").eq(Expr::val("{}").cast_as("jsonb")))
            .and_where(col("o", "applied").not())
            .and_where(col("o", "status").is_in(["pending", "failed"]))
            .and_where(Expr::exists(internal))
            .and_where(Expr::exists(admin))
            .take()
    }

    #[test]
    fn gate_requires_both_operation_settings_and_the_direct_session() {
        let sql = statement("removal_login").to_string(sea_query::PostgresQueryBuilder);
        for marker in [
            "CURRENT_USER = SESSION_USER",
            "private.deletion_permit",
            "private.deletion_operation",
            "luminovia.removal_operation",
            "session_replication_role",
            "users.manage",
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
    }
}
mod links {
    //! Typed claim link and post-delete assignment projections.
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn exists_one(
        schema: &'static str,
        table: &'static str,
        alias: &'static str,
    ) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    pub(super) fn job() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("j", "status"), ("j", "capacity")])
            .expr_as(Expr::val(true), "lock_only")
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::exists(
                exists_one("private", "removal_assignment_gate", "g")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "job_claims"),
                        "c",
                        Expr::col(("c", "id")).equals(("g", "target_id")),
                    )
                    .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                    .take(),
            ))
            .take()
    }

    pub(super) fn capture() -> SelectStatement {
        Query::select()
            .columns([("x", "operation_id"), ("x", "job_id"), ("x", "lecturer_id")])
            .from_as(("private", "removal_assignment_links"), "x")
            .and_where(Expr::col(("x", "tx")).eq(Func::cust("pg_catalog.pg_current_xact_id")))
            .and_where(Expr::exists(
                exists_one("private", "removal_assignment_gate", "g")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "job_claims"),
                        "c",
                        Expr::col(("c", "id")).equals(("g", "target_id")),
                    )
                    .and_where(Expr::col(("g", "id")).equals(("x", "operation_id")))
                    .and_where(Expr::col(("g", "permit_id")).equals(("x", "permit_id")))
                    .and_where(Expr::col(("c", "job_id")).equals(("x", "job_id")))
                    .and_where(Expr::col(("c", "lecturer_id")).equals(("x", "lecturer_id")))
                    .take(),
            ))
            .take()
    }

    pub(super) fn release() -> SelectStatement {
        Query::select()
            .columns([("x", "operation_id"), ("x", "job_id"), ("x", "lecturer_id")])
            .from_as(("private", "removal_assignment_links"), "x")
            .and_where(Expr::col(("x", "tx")).eq(Func::cust("pg_catalog.pg_current_xact_id")))
            .and_where(Expr::exists(
                exists_one("private", "removal_assignment_gate", "g")
                    .and_where(Expr::col(("g", "id")).equals(("x", "operation_id")))
                    .and_where(Expr::col(("g", "permit_id")).equals(("x", "permit_id")))
                    .and_where(
                        Expr::exists(
                            exists_one("public", "job_claims", "c")
                                .and_where(Expr::col(("c", "id")).equals(("g", "target_id")))
                                .take(),
                        )
                        .not(),
                    )
                    .take(),
            ))
            .take()
    }

    pub(super) fn departed() -> SelectStatement {
        Query::select()
            .columns([("x", "job_id"), ("x", "lecturer_id")])
            .from_as(("private", "removal_assignment_release"), "x")
            .and_where(
                Expr::exists(
                    exists_one("public", "job_claims", "c")
                        .and_where(Expr::col(("c", "job_id")).equals(("x", "job_id")))
                        .and_where(Expr::col(("c", "lecturer_id")).equals(("x", "lecturer_id")))
                        .and_where(Expr::col(("c", "status")).eq("confirmed"))
                        .take(),
                )
                .not(),
            )
            .take()
    }

    pub(super) fn capacity() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("j", "status"), ("j", "capacity")])
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "status")).ne("archived"))
            .and_where(
                Expr::col(("j", "id")).in_subquery(
                    Query::select()
                        .column("job_id")
                        .from(("private", "removal_assignment_release"))
                        .take(),
                ),
            )
            .take()
    }

    #[test]
    fn assignment_links_keep_claim_and_transaction_fences() {
        use sea_query::PostgresQueryBuilder;

        let job = job().to_string(PostgresQueryBuilder);
        let capture = capture().to_string(PostgresQueryBuilder);
        let release = release().to_string(PostgresQueryBuilder);
        let departed = departed().to_string(PostgresQueryBuilder);
        let capacity = capacity().to_string(PostgresQueryBuilder);
        assert!(job.contains("lock_only") && job.contains("target_id"));
        assert!(capture.contains("pg_catalog.pg_current_xact_id()"));
        for field in ["operation_id", "permit_id", "job_id", "lecturer_id"] {
            assert!(capture.contains(field), "capture missing {field}");
        }
        assert!(release.contains("NOT") && release.contains("EXISTS"));
        assert!(
            departed.contains("confirmed")
                && departed.contains("NOT")
                && departed.contains("EXISTS")
        );
        assert!(capacity.contains("archived") && capacity.contains("removal_assignment_release"));
    }
}
mod rooms {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn rooms() -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("r", "owner_id")])
            .expr_as(Expr::val(true), "lock_only")
            .from_as(("public", "chat_rooms"), "r")
            .and_where(Expr::col(("r", "kind")).eq("lecturer_course"))
            .and_where(
                Expr::col(("r", "job_id")).in_subquery(
                    Query::select()
                        .column("job_id")
                        .from(("private", "removal_assignment_release"))
                        .take(),
                ),
            )
            .take()
    }

    pub(super) fn member_limits() -> SelectStatement {
        Query::select()
            .columns([("m", "room_id"), ("m", "user_id"), ("m", "removed_at")])
            .from_as(("public", "chat_members"), "m")
            .and_where(Expr::col(("m", "removed_at")).is_null().or(
                Expr::col(("m", "removed_at")).between(
                    sea_query::Func::cust("pg_catalog.transaction_timestamp"),
                    sea_query::Func::cust("pg_catalog.clock_timestamp"),
                ),
            ))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "removal_assignment_departed"), "x")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "chat_rooms"),
                        "r",
                        Expr::col(("r", "job_id"))
                            .equals(("x", "job_id"))
                            .and(Expr::col(("r", "kind")).eq("lecturer_course")),
                    )
                    .and_where(Expr::col(("r", "id")).equals(("m", "room_id")))
                    .and_where(Expr::col(("m", "user_id")).equals(("x", "lecturer_id")))
                    .take(),
            ))
            .take()
    }

    pub(super) fn members() -> SelectStatement {
        Query::select()
            .columns([
                ("removal_assignment_member_limits", "room_id"),
                ("removal_assignment_member_limits", "user_id"),
                ("removal_assignment_member_limits", "removed_at"),
            ])
            .from(("private", "removal_assignment_member_limits"))
            .and_where(Expr::col(("removal_assignment_member_limits", "removed_at")).is_null())
            .take()
    }

    pub(super) fn successors() -> SelectStatement {
        let allowed_role = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]))
            .take();
        Query::select()
            .expr_as(Expr::col(("r", "id")), "room_id")
            .columns([("c", "id"), ("c", "lecturer_id"), ("c", "created_at")])
            .from_as(("private", "removal_assignment_departed"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "job_id"))
                    .equals(("x", "job_id"))
                    .and(Expr::col(("r", "kind")).eq("lecturer_course")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("r", "job_id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("m", "user_id")).equals(("c", "lecturer_id")))
                    .and(Expr::col(("m", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("c", "lecturer_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(Expr::exists(allowed_role))
            .take()
    }

    pub(super) fn owner_limits() -> SelectStatement {
        let successor = Query::select()
            .column(("s", "lecturer_id"))
            .from_as(("private", "removal_assignment_successors"), "s")
            .and_where(Expr::col(("s", "room_id")).equals(("r", "id")))
            .order_by(("s", "created_at"), sea_query::Order::Asc)
            .order_by(("s", "id"), sea_query::Order::Asc)
            .limit(1)
            .take();
        let successor = Expr::SubQuery(None, Box::new(successor.into()));
        let departed = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "removal_assignment_departed"), "x")
            .and_where(Expr::col(("x", "job_id")).equals(("r", "job_id")))
            .and_where(
                Expr::col(("r", "owner_id"))
                    .equals(("x", "lecturer_id"))
                    .or(crate::commands::distinct(Expr::col(("r", "owner_id")), successor).not()),
            )
            .take();
        Query::select()
            .columns([("r", "id"), ("r", "owner_id")])
            .from_as(("public", "chat_rooms"), "r")
            .and_where(Expr::col(("r", "kind")).eq("lecturer_course"))
            .and_where(Expr::exists(departed))
            .take()
    }

    pub(super) fn owners() -> SelectStatement {
        Query::select()
            .columns([
                ("removal_assignment_owner_limits", "id"),
                ("removal_assignment_owner_limits", "owner_id"),
            ])
            .from(("private", "removal_assignment_owner_limits"))
            .and_where(
                Expr::col(("removal_assignment_owner_limits", "owner_id")).in_subquery(
                    Query::select()
                        .column("lecturer_id")
                        .from(("private", "removal_assignment_departed"))
                        .take(),
                ),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn room_removal_keeps_lock_and_successor_guards() {
            let room = rooms().to_string(PostgresQueryBuilder);
            assert!(room.contains(r#"TRUE AS "lock_only""#));
            assert!(room.contains(r#"'lecturer_course'"#));
            let limits = member_limits().to_string(PostgresQueryBuilder);
            assert!(
                limits.contains("transaction_timestamp()") && limits.contains("clock_timestamp()")
            );
            let owners = owner_limits().to_string(PostgresQueryBuilder);
            assert!(owners.contains("IS DISTINCT FROM") && owners.contains("ORDER BY"));
            assert!(owners.contains("LIMIT 1"));
        }
    }
}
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
