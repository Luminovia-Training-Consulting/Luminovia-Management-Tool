use super::{Dependency, Graph, Result, sources::Sources};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;

const CLASSES: [&str; 8] = [
    "pg_class",
    "pg_type",
    "pg_proc",
    "pg_constraint",
    "pg_trigger",
    "pg_rewrite",
    "pg_policy",
    "pg_attrdef",
];

pub(super) async fn scan(conn: &mut PgConnection, sources: &Sources) -> Result<Graph> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("pg_class", "oid")).cast_as("bigint"))
            .column("relname")
            .from(("pg_catalog", "pg_class"))
            .inner_join(
                ("pg_catalog", "pg_namespace"),
                Expr::col(("pg_namespace", "oid")).equals(("pg_class", "relnamespace")),
            )
            .and_where(Expr::col("nspname").eq("pg_catalog"))
            .and_where(Expr::col("relname").is_in(CLASSES)),
    );
    let mut classes = BTreeMap::<i64, String>::new();
    for row in sqlx::query_with(sql, args).fetch_all(&mut *conn).await? {
        classes.insert(row.try_get(0)?, row.try_get(1)?);
    }
    if classes.len() != CLASSES.len() {
        return Err("incomplete catalogue".into());
    }
    let relation = *classes
        .iter()
        .find(|(_, name)| name.as_str() == "pg_class")
        .ok_or("missing relation class")?
        .0;
    let oid = |column: &'static str| Expr::col(column).cast_as("bigint");
    let (sql, args) = statement(
        Query::select()
            .expr(oid("classid"))
            .expr(oid("objid"))
            .column("objsubid")
            .expr(oid("refclassid"))
            .expr(oid("refobjid"))
            .column("refobjsubid")
            .expr(Expr::col("deptype").cast_as("text"))
            .from(("pg_catalog", "pg_depend"))
            .and_where(oid("classid").is_in(classes.keys().copied())),
    );
    let mut graph = Graph::default();
    let mut rows = sqlx::query_with(sql, args).fetch(conn);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        graph.include(
            sources,
            &classes,
            relation,
            Dependency {
                source: (row.try_get(0)?, row.try_get(1)?, row.try_get(2)?),
                target: (row.try_get(3)?, row.try_get(4)?, row.try_get(5)?),
                kind: row.try_get(6)?,
            },
        )?;
    }
    Ok(graph)
}
