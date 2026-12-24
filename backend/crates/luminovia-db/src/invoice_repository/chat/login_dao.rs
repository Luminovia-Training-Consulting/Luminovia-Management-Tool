//! Dedicated key reader. Check membership in both directions, including
//! roles with NOINHERIT, before exposing a connection to the pool.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use sqlx::PgConnection;
fn login() -> SelectStatement {
    let session = Expr::from(Func::cust("pg_catalog.session_user"));
    let memberships = Query::select()
        .column("member")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(
            Expr::col("member")
                .equals(("r", "oid"))
                .or(Expr::col("roleid").equals(("r", "oid"))),
        )
        .take();
    let privilege = |object: Expr| {
        Expr::from(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(object)
                .arg("SELECT"),
        )
    };
    let mut q = Query::select()
        .expr(
            Func::cust("pg_catalog.set_config")
                .arg("default_transaction_read_only")
                .arg("on")
                .arg(false),
        )
        .expr(
            Func::cust("pg_catalog.set_config")
                .arg("statement_timeout")
                .arg("2s")
                .arg(false),
        )
        .from_as(("pg_catalog", "pg_roles"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_class"),
            "c",
            Expr::col(("c", "relname")).eq("decrypted_secrets"),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("c", "relnamespace")).equals(("n", "oid")),
        )
        .and_where(Expr::col(("n", "nspname")).eq("vault"))
        .and_where(Expr::col(("r", "rolname")).eq(session.clone()))
        .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(session))
        .and_where(Expr::col(("r", "rolcanlogin")))
        .and_where(Expr::exists(memberships).not())
        .and_where(privilege(Expr::col(("c", "oid"))).not())
        .and_where(privilege(
            Expr::val("private.chat_backend_keys").cast_as("text"),
        ))
        .take();
    for flag in [
        "rolsuper",
        "rolcreatedb",
        "rolcreaterole",
        "rolreplication",
        "rolbypassrls",
        "rolinherit",
    ] {
        q.and_where(Expr::col(("r", flag)).not());
    }
    q
}
pub(super) async fn configure(db: &mut PgConnection) -> sqlx::Result<()> {
    let (sql, args) = statement(&login());
    let settings: Option<(String, String)> =
        sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    if !matches!(settings,Some((mode,timeout)) if mode=="on" && timeout=="2s") {
        return Err(sqlx::Error::Protocol("invalid content key login".into()));
    }
    Ok(())
}
#[test]
fn login_checks_both_membership_edges_and_sets_session_limits() {
    let (s, _) = statement(&login());
    for key in [
        "member",
        "roleid",
        "rolbypassrls",
        "rolinherit",
        "pg_namespace",
    ] {
        assert!(s.0.contains(key));
    }
    assert_eq!(s.0.matches("set_config").count(), 2);
    assert_eq!(s.0.matches("has_table_privilege").count(), 2);
}
