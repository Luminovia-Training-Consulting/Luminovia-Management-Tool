//! Relation-level definitions and installed extensions in the reader snapshot.
//! Keep PostgreSQL's native definition and type formatting. Rust assembles the
//! catalogue records and applies the same relation scope as the other readers.
use super::{Result, SCHEMAS, entry, in_scope};
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, JoinType, Keyword, Query, SelectStatement};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection, postgres::PgRow};

fn related(table: &'static str, relation: &'static str) -> SelectStatement {
    Query::select()
        .columns([("n", "nspname"), ("r", "relname")])
        .expr(Expr::col(("r", "relkind")).cast_as("text"))
        .from(("pg_catalog", table))
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_class"),
            "r",
            Expr::col(("r", "oid")).equals((table, relation)),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("r", "relnamespace")),
        )
        // The managed boundary contributes no constraints, indexes or sequences.
        .and_where(Expr::col(("n", "nspname")).is_in(SCHEMAS))
        .take()
}

async fn scan<T>(
    conn: &mut PgConnection,
    query: &SelectStatement,
    output: &mut Vec<Value>,
    mut record: impl FnMut(T) -> Option<Value>,
) -> Result<()>
where
    T: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let (sql, args) = statement(query);
    let mut rows = sqlx::query_as_with(sql, args).fetch(conn);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        if let Some(item) = record(row?) {
            output.push(item);
        }
    }
    Ok(())
}

type Constraint = (
    String,
    String,
    String,
    String,
    String,
    bool,
    bool,
    bool,
    String,
);
type Index = (
    String,
    String,
    String,
    String,
    bool,
    bool,
    bool,
    bool,
    String,
);
type Sequence = (
    String,
    String,
    String,
    String,
    String,
    i64,
    i64,
    i64,
    i64,
    i64,
    bool,
);
type Extension = (String, String, String, String, bool);

pub(super) async fn load(conn: &mut PgConnection) -> Result<Vec<Value>> {
    let mut output = Vec::new();
    scan(
        conn,
        related("pg_constraint", "conrelid")
            .column("conname")
            .expr(Expr::col("contype").cast_as("text"))
            .columns(["convalidated", "condeferrable", "condeferred"])
            .expr(
                Func::cust("pg_catalog.pg_get_constraintdef")
                    .arg(Expr::col(("pg_constraint", "oid"))),
            ),
        &mut output,
        |row: Constraint| {
            let (schema, name, kind, detail, ty, validated, deferrable, deferred, definition) = row;
            in_scope(&schema, &name, &kind).then(|| {
                let data = json!({
                    "type": ty,
                    "validated": validated,
                    "deferrable": deferrable,
                    "initially_deferred": deferred,
                    "definition": definition
                });
                entry("constraint", &schema, &name, &detail, data)
            })
        },
    )
    .await?;
    scan(
        conn,
        related("pg_index", "indrelid")
            .column(("idx", "relname"))
            .columns(["indisunique", "indisprimary", "indisvalid", "indisready"])
            .expr(Func::cust("pg_catalog.pg_get_indexdef").arg(Expr::col("indexrelid")))
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_class"),
                "idx",
                Expr::col(("idx", "oid")).equals(("pg_index", "indexrelid")),
            ),
        &mut output,
        |row: Index| {
            let (schema, name, kind, detail, unique, primary, valid, ready, definition) = row;
            in_scope(&schema, &name, &kind).then(|| {
                let data = json!({
                    "unique": unique,
                    "primary": primary,
                    "valid": valid,
                    "ready": ready,
                    "definition": definition
                });
                entry("index", &schema, &name, &detail, data)
            })
        },
    )
    .await?;
    scan(
        conn,
        related("pg_sequence", "seqrelid")
            .expr(Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col(("r", "relowner"))))
            .expr(
                Func::cust("pg_catalog.format_type")
                    .arg(Expr::col("seqtypid"))
                    .arg(Expr::Keyword(Keyword::Null)),
            )
            .columns([
                "seqstart",
                "seqincrement",
                "seqmin",
                "seqmax",
                "seqcache",
                "seqcycle",
            ]),
        &mut output,
        |row: Sequence| {
            let (schema, name, kind, owner, ty, start, increment, minimum, maximum, cache, cycle) =
                row;
            in_scope(&schema, &name, &kind).then(|| {
                let data = json!({
                    "owner": owner,
                    "type": ty,
                    "start": start,
                    "increment": increment,
                    "minimum": minimum,
                    "maximum": maximum,
                    "cache": cache,
                    "cycle": cycle
                });
                entry("sequence", &schema, &name, "", data)
            })
        },
    )
    .await?;
    // Extensions are reported across all namespaces, including pg_catalog.
    scan(
        conn,
        Query::select()
            .columns(["nspname", "extname", "extversion"])
            .expr(Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("extowner")))
            .column("extrelocatable")
            .from(("pg_catalog", "pg_extension"))
            .inner_join(
                ("pg_catalog", "pg_namespace"),
                Expr::col(("pg_namespace", "oid")).equals(("pg_extension", "extnamespace")),
            ),
        &mut output,
        |(schema, name, version, owner, relocatable): Extension| {
            Some(entry(
                "extension",
                &schema,
                &name,
                "",
                json!({
                    "version": version,
                    "owner": owner,
                    "relocatable": relocatable
                }),
            ))
        },
    )
    .await?;
    Ok(output)
}
