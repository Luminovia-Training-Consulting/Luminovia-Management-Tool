//! Only the reserved target's setup facts are visible to the identity worker.
//! No secrets, hashes, arbitrary metadata or operations on another account.
//! Leave GoTrue's synchronous security hook fully enabled on all paths.
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, SelectStatement};
use std::io::{self, Write};

mod live {
    //! Live password transition facts for a reserved identity target.
    use crate::commands::distinct;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, WithClause,
    };

    fn operations() -> SelectStatement {
        let mut creation = Query::select()
            .columns([("s", "target"), ("r", "email"), ("r", "created_at")])
            .expr_as(Expr::val("password").cast_as("text"), "mode")
            .from_as(("private", "identity_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "account_creation_requests"),
                "r",
                Expr::col(("s", "op"))
                    .eq("creation")
                    .and(Expr::col(("r", "id")).equals(("s", "request_id")))
                    .and(Expr::col(("r", "actor_id")).equals(("s", "actor"))),
            )
            .and_where(Expr::col(("r", "status")).eq("reserved"))
            .and_where(Expr::col(("r", "auth_user_id")).is_null())
            .and_where(Expr::col(("s", "actor")).ne(Expr::col(("s", "target"))))
            .take();
        creation.union(
            sea_query::UnionType::All,
            Query::select()
                .columns([("s", "target"), ("r", "email"), ("r", "created_at")])
                .expr_as(Expr::val("invite").cast_as("text"), "mode")
                .from_as(("private", "identity_scope"), "s")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "invitation_requests"),
                    "r",
                    Expr::col(("s", "op"))
                        .eq("invitation")
                        .and(Expr::col(("r", "id")).equals(("s", "request_id")))
                        .and(Expr::col(("s", "invitation")).equals(("r", "id")))
                        .and(Expr::col(("r", "actor_id")).equals(("s", "actor"))),
                )
                .and_where(Expr::col(("r", "status")).eq("reserved"))
                .and_where(Expr::col(("r", "auth_user_id")).is_null())
                .and_where(Expr::col(("s", "actor")).ne(Expr::col(("s", "target"))))
                .take(),
        );
        creation.union(
            sea_query::UnionType::All,
            Query::select()
                .columns([("s", "target"), ("r", "email"), ("r", "created_at")])
                .expr_as(Expr::col(("r", "mode")).cast_as("text"), "mode")
                .from_as(("private", "identity_scope"), "s")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "academy_account_requests"),
                    "r",
                    Expr::col(("s", "op"))
                        .eq("academy")
                        .and(Expr::col(("r", "id")).equals(("s", "request_id")))
                        .and(Expr::col(("r", "actor_id")).equals(("s", "actor")))
                        .and(Expr::col(("r", "installation_id")).equals(("s", "installation_id"))),
                )
                .and_where(Expr::col(("r", "status")).eq("reserved"))
                .and_where(Expr::col(("r", "user_id")).is_null())
                .and_where(Expr::col(("s", "actor")).ne(Expr::col(("s", "target"))))
                .take(),
        );
        creation
    }

    pub(super) fn statement() -> SelectStatement {
        let mut operations = CommonTableExpression::new()
            .table_name("operations")
            .query(operations())
            .to_owned();
        operations.columns(["target", "email", "reserved_at", "mode"]);
        let json_temporary = Expr::col(("u", "raw_app_meta_data"))
            .binary(PgBinOper::GetJsonField, "portal_temporary_password");
        let mut query = Query::select()
            .columns([("r", "target"), ("r", "mode")])
            .expr_as(Expr::col(("u", "created_at")), "registered_at")
            .column(("r", "reserved_at"))
            .expr_as(
                Expr::col(("u", "email_confirmed_at")).is_not_null(),
                "confirmed",
            )
            .expr_as(Expr::col(("u", "invited_at")).is_not_null(), "invited")
            .expr_as(
                Expr::from(
                    sea_query::Func::cust("NULLIF")
                        .arg(Expr::col(("u", "encrypted_password")))
                        .arg(""),
                )
                .is_not_null(),
                "password_present",
            )
            .expr_as(
                distinct(json_temporary, Expr::val("true").cast_as("jsonb")).not(),
                "temporary",
            )
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "account_password_setup"), "p")
                        .and_where(Expr::col(("p", "user_id")).equals(("r", "target")))
                        .take(),
                ),
                "pending",
            )
            .from_as("operations", "r")
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).equals(("r", "target")).and(
                    Expr::from(
                        sea_query::Func::cust("pg_catalog.lower").arg(Expr::col(("u", "email"))),
                    )
                    .eq(Expr::col(("r", "email"))),
                ),
            )
            .take();
        query.with_cte(WithClause::new().cte(operations).to_owned());
        query
    }

    #[test]
    fn live_facts_are_restricted_to_reserved_operations_and_preserve_json_null_semantics() {
        let sql = statement().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains("WITH \"operations\""));
        assert_eq!(sql.matches("UNION ALL").count(), 2);
        assert!(sql.contains("\"auth\".\"users\""));
        assert!(sql.contains("\"auth_user_id\" IS NULL"));
        assert!(sql.contains("\"user_id\" IS NULL"));
        assert!(sql.contains("IS DISTINCT FROM"));
        assert!(sql.contains("portal_temporary_password"));
        assert!(sql.contains("lower"));
    }
}
mod policy {
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn fallback() -> SelectStatement {
        Query::select()
            .expr_as(Expr::val(None::<String>).cast_as("uuid"), "target")
            .expr_as(Expr::val(None::<String>).cast_as("text"), "mode")
            .expr_as(
                Expr::val(None::<String>).cast_as("timestamptz"),
                "registered_at",
            )
            .expr_as(
                Expr::val(None::<String>).cast_as("timestamptz"),
                "reserved_at",
            )
            .expr_as(Expr::val(false), "confirmed")
            .expr_as(Expr::val(false), "invited")
            .expr_as(Expr::val(false), "password_present")
            .expr_as(Expr::val(false), "temporary")
            .expr_as(Expr::val(false), "pending")
            .and_where(Expr::val(false))
            .take()
    }

    pub(super) fn gate() -> SelectStatement {
        let permitted = Query::select()
            .column("target")
            .from(("private", "identity_password_facts"))
            .and_where(Expr::col("registered_at").gte(Expr::col("reserved_at")))
            .and_where(
                Expr::col("mode")
                    .eq("password")
                    .and(Expr::col("temporary"))
                    .and(Expr::col("confirmed"))
                    .and(Expr::col("password_present"))
                    .or(Expr::col("mode")
                        .eq("invite")
                        .and(Expr::col("invited"))
                        .and(
                            Expr::col("confirmed")
                                .not()
                                .or(Expr::col("password_present").not()),
                        )),
            )
            .take();
        Query::select()
            .column(("account_password_setup", "user_id"))
            .from(("private", "account_password_setup"))
            .and_where(Expr::col(("account_password_setup", "user_id")).in_subquery(permitted))
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn password_policy_keeps_unavailable_facts_closed_and_gate_narrow() {
            let fallback = fallback().to_string(PostgresQueryBuilder);
            assert!(fallback.contains("WHERE FALSE"));
            assert!(fallback.contains(r#"AS "temporary""#));
            let gate = gate().to_string(PostgresQueryBuilder);
            assert!(gate.contains(r#""registered_at" >= "reserved_at""#));
            assert!(gate.contains("'password'"));
            assert!(gate.contains("'invite'"));
            assert!(gate.contains(r#""user_id" IN (SELECT "target""#));
            assert!(!gate.contains("encrypted_password"));
        }
    }
}
fn provider_columns() -> SelectStatement {
    let present = |name| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("pg_catalog", "pg_attribute"))
                .and_where(Expr::col("attrelid").eq(Expr::val("auth.users").cast_as("regclass")))
                .and_where(Expr::col("attname").eq(name))
                .and_where(Expr::col("attnum").gt(0))
                .and_where(Expr::col("attisdropped").not())
                .take(),
        )
    };
    Query::select()
        .expr_as(
            present("invited_at")
                .and(present("encrypted_password"))
                .and(present("raw_app_meta_data")),
            "native_password_facts",
        )
        .take()
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let check =
        crate::trigger_verification::role_check(login, crate::profile_handoff::password_hook());
    let columns = provider_columns().to_string(PostgresQueryBuilder);
    let live = live::statement().to_string(PostgresQueryBuilder);
    let fallback = policy::fallback().to_string(PostgresQueryBuilder);
    let gate = policy::gate().to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"{check};
{columns} \gset
\if :native_password_facts
create or replace view private.identity_password_facts with (security_barrier=true) as {live};
\else
-- Minimal installations without the provider columns cannot establish a
-- password transition. Other worker operations remain available.
create or replace view private.identity_password_facts with (security_barrier=true) as {fallback};
\endif
create or replace view private.identity_password_gate with (security_barrier=true) as {gate}
 with local check option;
revoke all on private.identity_password_facts,private.identity_password_gate from public,anon,authenticated,service_role;
grant select on private.identity_password_facts to "{login}";
grant select(user_id),insert(user_id) on private.identity_password_gate to "{login}";"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_check_requires_every_live_column_on_auth_users() {
        let sql = provider_columns().to_string(PostgresQueryBuilder);
        for term in [
            "invited_at",
            "encrypted_password",
            "raw_app_meta_data",
            "native_password_facts",
        ] {
            assert!(sql.contains(term), "{sql}");
        }
        for term in ["EXISTS", "auth.users", "attnum", "attisdropped"] {
            assert_eq!(sql.matches(term).count(), 3, "{sql}");
        }
    }
}
