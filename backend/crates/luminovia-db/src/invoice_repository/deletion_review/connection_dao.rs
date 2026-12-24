//! The review login may inspect dependencies and maintain its own plans.
//! It must never be able to delete or truncate source relations.
use crate::invoice_repository::builder::statement;
use crate::transaction_dao::Profile as TxProfile;
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{Error, PgConnection, PgPool, Postgres, Transaction};

pub(super) async fn validate(db: &mut PgConnection) -> Result<(), Error> {
    let role = Expr::col(("r", "oid"));
    let privilege = |table: Expr, right: &'static str| {
        Expr::from(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(role.clone())
                .arg(table)
                .arg(right),
        )
    };
    let membership = Query::select()
        .column("member")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(
            Expr::col("member")
                .eq(role.clone())
                .or(Expr::col("roleid").eq(role.clone())),
        )
        .take();
    let fixed = |name: &'static str| Expr::Constant(name.into());
    let writable = Query::select()
        .column("oid")
        .from_as(("pg_catalog", "pg_class"), "c")
        .and_where(Expr::col("relkind").is_in(["r", "p"].map(fixed)))
        .and_where(
            Expr::col("relnamespace")
                .is_in(["auth", "public", "private"].map(|ns| fixed(ns).cast_as("regnamespace"))),
        )
        .and_where(privilege(Expr::col(("c", "oid")), "DELETE,TRUNCATE"))
        .take();
    let session = Expr::from(Func::cust("pg_catalog.session_user"));
    let mut q = Query::select();
    q.column(("r", "oid"))
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col("rolname").eq(session.clone()))
        .and_where(Expr::from(Func::cust("pg_catalog.current_user")).eq(session))
        .and_where(Expr::col("rolcanlogin"))
        .and_where(Expr::col("rolbypassrls"))
        .and_where(Expr::exists(membership).not())
        .and_where(Expr::exists(writable).not())
        .and_where(privilege(
            Expr::val("private.deletion_plans").cast_as("text"),
            "SELECT",
        ))
        .and_where(privilege(
            Expr::val("private.handover_owned_plan").cast_as("text"),
            "DELETE",
        ));
    for attr in [
        "rolsuper",
        "rolinherit",
        "rolcreaterole",
        "rolcreatedb",
        "rolreplication",
    ] {
        q.and_where(Expr::col(attr).not());
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| Error::Protocol("invalid review login".into()))?;
    Ok(())
}

pub(super) enum Mode {
    Preview,
    Confirm,
}
pub(super) async fn begin(
    pool: &PgPool,
    mode: Mode,
    statement_timeout: &'static str,
    claims: impl AsRef<str>,
    path: &'static str,
) -> Result<Transaction<'static, Postgres>, Error> {
    let profile = match mode {
        Mode::Preview => TxProfile::Preview,
        Mode::Confirm => TxProfile::Fresh,
    };
    let mut tx = profile.pool(pool).await?;
    local_context!(
        &mut *tx,
        "search_path" => @fixed:"",
        "statement_timeout" => @fixed:statement_timeout,
        "lock_timeout" => @fixed:"2s",
        "row_security" => @fixed:"off",
        "DateStyle" => @fixed:"ISO, YMD",
        "TimeZone" => @fixed:"UTC",
        "request.jwt.claims" => @fixed:claims,
        "request.path" => @fixed:path,
        "request.method" => @fixed:"POST"
    )
    .await?;
    Ok(tx)
}
