use super::{LIMIT, PgConnection, PgRow, Result, presets::Draft};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};

fn fields() -> [Expr; 9] {
    [
        text("id"),
        Expr::col("name"),
        Expr::col("currency"),
        Expr::col("revision"),
        Expr::col("rate_unit"),
        text("base_rate"),
        text("configuration"),
        text("updated_at"),
        text("archived_at"),
    ]
}
const COLUMNS: [&str; 5] = [
    "name",
    "currency",
    "configuration",
    "base_rate",
    "rate_unit",
];
fn values(d: Draft) -> [Expr; 5] {
    [
        Expr::val(d.name),
        Expr::val(d.currency),
        Expr::val(d.configuration.to_string())
            .cast_as("text")
            .cast_as("jsonb"),
        Expr::val(d.base_rate).cast_as("text").cast_as("numeric"),
        Expr::val(d.rate_unit),
    ]
}
pub(super) async fn list(db: &mut PgConnection, client: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .exprs(fields())
            .from(("private", "pricing_presets"))
            .and_where(Expr::col("organisation_id").eq(uuid(client)))
            .limit(LIMIT as u64),
    );
    super::bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn update(
    db: &mut PgConnection,
    client: &str,
    id: &str,
    version: i32,
    next: i32,
    draft: Option<Draft>,
) -> Result<Option<PgRow>> {
    let now = Expr::val(jiff::Timestamp::now().to_string())
        .cast_as("text")
        .cast_as("timestamptz");
    let mut change = Query::update();
    change
        .table(("private", "price_preset"))
        .value("revision", next)
        .value("updated_at", now.clone());
    if let Some(d) = draft {
        for (column, value) in COLUMNS.into_iter().zip(values(d)) {
            change.value(column, value);
        }
    } else {
        change.value("archived_at", now);
    }
    let (sql, args) = statement(
        change
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("organisation_id").eq(uuid(client)))
            .and_where(Expr::col("revision").eq(version))
            .and_where(Expr::col("archived_at").is_null())
            .returning(Query::returning().exprs(fields())),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn insert(db: &mut PgConnection, client: &str, draft: Draft) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "price_preset"))
            .columns(std::iter::once("organisation_id").chain(COLUMNS))
            .values_panic(std::iter::once(uuid(client)).chain(values(draft)))
            .returning(Query::returning().exprs(fields())),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
