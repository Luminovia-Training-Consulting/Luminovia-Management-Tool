use super::{
    Fact, MAX_INVOICES, MAX_PAYMENTS,
    builder::{statement, text, uuid},
};
use crate::transaction_dao::Profile as TxProfile;
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

// A dedicated login may only assume authenticated. Check role attributes and
// membership options together, before switching the effective identity.
pub(super) async fn validate(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    use sea_query::Func;
    let login = Expr::from(Func::cust("pg_catalog.session_user"));
    let forbidden = Query::select()
        .column("roleid")
        .from(("pg_catalog", "pg_auth_members"))
        .and_where(Expr::col("member").equals(("r", "oid")))
        .and_where(
            Expr::col("roleid")
                .ne(Expr::val("authenticated")
                    .cast_as("text")
                    .cast_as("regrole"))
                .or(Expr::col("admin_option"))
                .or(Expr::col("inherit_option")),
        )
        .take();
    let grant = Func::cust("pg_catalog.pg_has_role")
        .arg(Expr::col(("r", "oid")))
        .arg(Expr::val("authenticated").cast_as("name"))
        .arg("SET");
    let (sql, args) = statement(
        Query::select()
            .columns([
                "rolsuper",
                "rolinherit",
                "rolcreatedb",
                "rolcreaterole",
                "rolreplication",
                "rolbypassrls",
            ])
            .expr(Expr::from(Func::cust("pg_catalog.current_user")).eq(login.clone()))
            .expr(text("rolname"))
            .expr(grant)
            .expr(Expr::exists(forbidden))
            .from_as(("pg_catalog", "pg_roles"), "r")
            .and_where(Expr::col("rolname").eq(login)),
    );
    let (
        admin,
        inherit,
        create_db,
        create_role,
        replicate,
        bypass,
        same,
        name,
        can_set,
        unsafe_membership,
    ): (bool, bool, bool, bool, bool, bool, bool, String, bool, bool) =
        sqlx::query_as_with(sql, args).fetch_one(db).await?;
    Ok(same
        && can_set
        && !unsafe_membership
        && !matches!(
            name.as_str(),
            "authenticated" | "service_role" | "authenticator" | "anon"
        )
        && !(admin || inherit || create_db || create_role || replicate || bypass))
}
pub(super) enum Isolation {
    Fresh,
    Write,
    Read,
}
pub(super) async fn begin(
    pool: &PgPool,
    isolation: Isolation,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let profile = match isolation {
        Isolation::Fresh => TxProfile::Fresh,
        Isolation::Write => TxProfile::Serializable,
        Isolation::Read => TxProfile::Snapshot,
    };
    let mut tx = profile.pool(pool).await?;
    local_context!(
        &mut *tx,
        "role" => @fixed:"authenticated",
        "statement_timeout" => @fixed:"3000ms",
        "DateStyle" => @fixed:"ISO, YMD",
        "jit" => @fixed:"off",
        "random_page_cost" => @fixed:"1.1",
        "work_mem" => @fixed:"8MB"
    )
    .await?;
    Ok(tx)
}
pub(super) async fn begin_request(
    pool: &PgPool,
    isolation: Isolation,
    timeout_ms: &'static str,
    claims: impl AsRef<str>,
    path: &str,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let profile = match isolation {
        Isolation::Fresh => TxProfile::Fresh,
        Isolation::Write => TxProfile::Serializable,
        Isolation::Read => TxProfile::Snapshot,
    };
    let mut tx = profile.pool(pool).await?;
    local_context!(
        &mut *tx,
        "role" => @fixed:"authenticated",
        "statement_timeout" => @fixed:timeout_ms,
        "DateStyle" => @fixed:"ISO, YMD",
        "TimeZone" => @fixed:"UTC",
        "jit" => @fixed:"off",
        "random_page_cost" => @fixed:"1.1",
        "work_mem" => @fixed:"8MB",
        "request.jwt.claims" => @fixed:claims,
        "request.path" => @fixed:path,
        "request.method" => @fixed:"POST"
    )
    .await?;
    Ok(tx)
}
pub(in crate::invoice_repository) async fn extend_import_timeout(
    db: &mut PgConnection,
) -> Result<(), sqlx::Error> {
    local_context!(db, "statement_timeout" => @fixed:"15000ms").await?;
    Ok(())
}
pub(super) async fn request(
    db: &mut PgConnection,
    claims: impl AsRef<str>,
    path: &str,
) -> Result<(), sqlx::Error> {
    local_context!(db,"TimeZone"=>@fixed:"UTC","request.jwt.claims"=>@fixed:claims,"request.path"=>@fixed:path,"request.method"=>@fixed:"POST").await?;
    Ok(())
}
pub(super) async fn invoices(
    db: &mut PgConnection,
    owner: Option<&str>,
) -> Result<Vec<Fact>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(text("id"))
        .expr(text("issued_on"))
        .column("currency")
        .expr(text("status"))
        .column("labels")
        .expr(text("total_amount"))
        .from(("private", "book_invoices"))
        .limit(MAX_INVOICES as u64 + 1);
    if let Some(id) = owner {
        q.and_where(Expr::col("user_id").eq(uuid(id)));
    }
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn payments(
    db: &mut PgConnection,
    owner: Option<&str>,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(Expr::col(("p", "invoice_id")).cast_as("text"))
        .expr(Expr::col(("p", "amount")).cast_as("text"))
        .from_as(("private", "book_receipts"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "book_invoices"),
            "i",
            Expr::col(("i", "id")).equals(("p", "invoice_id")),
        )
        .and_where(Expr::col(("p", "voided_at")).is_null())
        .limit(MAX_PAYMENTS as u64 + 1);
    if let Some(id) = owner {
        q.and_where(Expr::col(("i", "user_id")).eq(uuid(id)));
    }
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) enum Method {
    Get,
    Post,
}
/// Only for public bootstrap and published assets. Check the effective role
/// after setting empty claims and before loading any application data.
pub(super) async fn public_read(
    pool: &PgPool,
    route: &'static str,
    method: Method,
) -> Result<Transaction<'static, Postgres>, super::ReadError> {
    use sea_query::{CommonTableExpression, Func, WithQuery};
    let mut tx = TxProfile::Snapshot.pool(pool).await?;
    let method_str = match method {
        Method::Get => "GET",
        Method::Post => "POST",
    };
    let mut apply = Query::select();
    for (i, (key, value)) in [
        ("role", "authenticated"),
        ("statement_timeout", "3000ms"),
        ("DateStyle", "ISO, YMD"),
        ("TimeZone", "UTC"),
        ("jit", "off"),
        ("random_page_cost", "1.1"),
        ("work_mem", "8MB"),
        ("request.jwt.claims", r#"{"role":"anon"}"#),
        ("request.path", route),
        ("request.method", method_str),
    ]
    .into_iter()
    .enumerate()
    {
        let expr = Func::cust("pg_catalog.set_config")
            .arg(key)
            .arg(value)
            .arg(true);
        match i {
            0 => {
                apply.expr_as(expr, "applied_role");
            }
            7 => {
                apply.expr_as(expr, "applied_claims");
            }
            _ => {
                apply.expr(expr);
            }
        }
    }
    let mut cte = CommonTableExpression::new();
    cte.table_name("ctx").materialized(true).query(apply);
    // Referencing ctx columns inside CASE prevents PostgreSQL from hoisting
    // current_user / auth.uid() into a one-time filter before ctx executes.
    let check = Query::select()
        .expr(
            Expr::case(
                Expr::col(("ctx", "applied_role"))
                    .eq("authenticated")
                    .and(Expr::col(("ctx", "applied_claims")).eq(r#"{"role":"anon"}"#)),
                Expr::from(Func::cust("pg_catalog.current_user"))
                    .cast_as("text")
                    .eq("authenticated")
                    .and(Expr::from(Func::cust("auth.uid")).is_null()),
            )
            .finally(false),
        )
        .from("ctx")
        .take();
    let (sql, args) = statement(WithQuery::new().cte(cte).query(check));
    let ok: bool = sqlx::query_scalar_with(sql, args)
        .fetch_one(&mut *tx)
        .await?;
    if !ok {
        return Err(super::ReadError::Denied);
    }
    Ok(tx)
}
