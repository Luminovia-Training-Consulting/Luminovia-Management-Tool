//! Dedicated identity pool. Validate the session role before reading any secret.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use sqlx::{Error, PgConnection};

fn any_column(relation: Expr) -> Expr {
    Expr::from(
        Func::cust("pg_catalog.has_any_column_privilege")
            .arg(relation)
            .arg("SELECT"),
    )
}
fn login() -> SelectStatement {
    let role = Expr::col(("r", "oid"));
    let memberships = Query::select()
        .column("member")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(
            Expr::col("member")
                .eq(role.clone())
                .or(Expr::col("roleid").eq(role)),
        )
        .take();
    let relation = |schema: &'static str, name: &'static str| {
        Expr::col(("n", "nspname"))
            .eq(Expr::Constant(schema.into()))
            .and(Expr::col(("c", "relname")).eq(Expr::Constant(name.into())))
    };
    let forbidden = Query::select()
        .column(("c", "oid"))
        .from_as(("pg_catalog", "pg_class"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("c", "relnamespace")).equals(("n", "oid")),
        )
        .and_where(
            relation("vault", "decrypted_secrets").or(relation("private", "chat_backend_keys")),
        )
        .and_where(any_column(Expr::col(("c", "oid"))))
        .take();
    let session = Expr::from(Func::cust("pg_catalog.session_user"));
    let mut q = Query::select();
    q.column(("r", "oid"))
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col("rolname").eq(session.clone()))
        .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(session))
        .and_where(Expr::col("rolcanlogin"))
        .and_where(Expr::exists(memberships).not())
        .and_where(Expr::from(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(Expr::val("private.xapi_backend_identity").cast_as("text"))
                .arg("SELECT"),
        ))
        .and_where(any_column(Expr::val("private.xapi_export_identity").cast_as("text")).not())
        .and_where(Expr::exists(forbidden).not());
    for attr in [
        "rolsuper",
        "rolcreatedb",
        "rolcreaterole",
        "rolreplication",
        "rolbypassrls",
        "rolinherit",
    ] {
        q.and_where(Expr::col(attr).not());
    }
    q
}
pub(super) async fn configure(db: &mut PgConnection) -> Result<(), Error> {
    let (sql, args) = statement(&login());
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(|| Error::Protocol("invalid xAPI key login".into()))?;
    let set = |name: &'static str, value: &'static str| {
        Func::cust("pg_catalog.set_config")
            .arg(name)
            .arg(value)
            .arg(false)
    };
    let (sql, args) = statement(
        Query::select()
            .expr(set("default_transaction_read_only", "on"))
            .expr(set("statement_timeout", "2s")),
    );
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    if !super::super::dao::xapi_available(db).await? {
        return Err(Error::Protocol("xAPI key unavailable".into()));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn scoped_login_checks_membership_and_privilege_boundaries() {
        let sql = super::statement(&super::login()).0.0;
        for check in [
            "rolcanlogin",
            "rolsuper",
            "rolcreatedb",
            "rolcreaterole",
            "rolreplication",
            "rolbypassrls",
            "rolinherit",
            "pg_auth_members",
            "pg_catalog.session_user",
            "pg_catalog.current_user",
            "has_table_privilege",
            "has_any_column_privilege",
            "chat_backend_keys",
            "decrypted_secrets",
        ] {
            assert!(sql.contains(check), "{check}");
        }
    }
}
