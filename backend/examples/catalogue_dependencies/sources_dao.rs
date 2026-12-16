//! Stream identifiers and ownership metadata in the caller's read-only snapshot.
//! Source membership and dependency normalization stay in Rust.
use super::{Result, SCHEMAS, sources::Sources};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{FromRow, PgConnection, postgres::PgRow};

fn selected(table: &'static str, columns: &[&'static str]) -> SelectStatement {
    let mut query = Query::select();
    query.from(("pg_catalog", table));
    for &column in columns {
        query.expr(Expr::col((table, column)).cast_as("bigint"));
    }
    query
}

fn namespaced(table: &'static str, namespace: &'static str) -> SelectStatement {
    let mut query = selected(table, &["oid"]);
    query.inner_join(
        ("pg_catalog", "pg_namespace"),
        Expr::col(("pg_namespace", "oid")).equals((table, namespace)),
    );
    query
}

async fn scan<T>(
    conn: &mut PgConnection,
    query: SelectStatement,
    mut accept: impl FnMut(T),
) -> Result<()>
where
    T: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let (sql, args) = statement(&query);
    let mut rows = sqlx::query_as_with(sql, args).fetch(conn);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        accept(row?);
    }
    Ok(())
}

pub(super) async fn load(conn: &mut PgConnection) -> Result<Sources> {
    let mut sources = Sources::default();
    let mut relations = namespaced("pg_class", "relnamespace");
    relations
        .columns(["nspname", "relname"])
        .expr(Expr::col("relkind").cast_as("text"))
        .and_where(Expr::col("nspname").is_in(SCHEMAS.into_iter().chain(["auth", "storage"])));
    scan(
        conn,
        relations,
        |(oid, schema, name, kind): (i64, String, String, String)| {
            sources.relation(oid, &schema, &name, &kind);
        },
    )
    .await?;

    for (table, namespace, add) in [
        (
            "pg_proc",
            "pronamespace",
            Sources::routine as fn(&mut Sources, i64),
        ),
        ("pg_type", "typnamespace", Sources::app_type),
    ] {
        let mut query = namespaced(table, namespace);
        query.and_where(Expr::col("nspname").is_in(SCHEMAS));
        scan(conn, query, |(oid,)| add(&mut sources, oid)).await?;
    }

    // Domain constraints can have conrelid = 0. Preserve both parent keys
    // and let the already populated type and relation sets decide membership.
    scan(
        conn,
        selected("pg_constraint", &["oid", "conrelid", "contypid"]),
        |(oid, rel, ty)| sources.constraint(oid, rel, ty),
    )
    .await?;
    let mut triggers = selected("pg_trigger", &["oid", "tgrelid", "tgfoid", "tgconstraint"]);
    triggers.column("tgisinternal");
    scan(
        conn,
        triggers,
        |(oid, rel, routine, constraint, internal)| {
            sources.trigger(oid, rel, routine, internal, constraint);
        },
    )
    .await?;

    let mut policies = selected("pg_policy", &["oid", "polrelid"]);
    policies.column("polname");
    scan(conn, policies, |(oid, rel, name): (i64, i64, String)| {
        sources.policy(oid, rel, &name)
    })
    .await?;
    scan(
        conn,
        selected("pg_attrdef", &["oid", "adrelid"]),
        |(oid, rel)| sources.default_expr(oid, rel),
    )
    .await?;
    let mut rules = selected("pg_rewrite", &["oid", "ev_class"]);
    rules.column("rulename");
    scan(conn, rules, |(oid, rel, name): (i64, i64, String)| {
        sources.rule(oid, rel, &name)
    })
    .await?;
    Ok(sources)
}
