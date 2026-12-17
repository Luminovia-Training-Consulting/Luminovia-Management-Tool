//! Read projections for global planner access, pages and request receipts.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sqlx::{PgConnection, Row};

pub(super) struct PageRow {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) description: String,
    pub(super) link_url: String,
    pub(super) time_zone: String,
    pub(super) starts_at: Option<String>,
    pub(super) ends_at: Option<String>,
    pub(super) version: i32,
    pub(super) published: bool,
    pub(super) archived_at: Option<String>,
    pub(super) updated_at: Option<String>,
}

impl PageRow {
    fn read(row: &sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            description: row.try_get("description")?,
            link_url: row.try_get("link_url")?,
            time_zone: row.try_get("time_zone")?,
            starts_at: row.try_get("starts_at")?,
            ends_at: row.try_get("ends_at")?,
            version: row.try_get("version")?,
            published: row.try_get("published")?,
            archived_at: row.try_get("archived_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

pub(super) async fn manager(db: &mut PgConnection) -> Result<Option<bool>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("manager")
            .from(("private", "planner_access")),
    );
    let row: Option<(bool,)> = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    Ok(row.map(|(manager,)| manager))
}

/// Query parameters for listing paginated global planner events.
pub(super) struct ListArgs {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) manage: bool,
    pub(super) search: String,
    pub(super) before: Option<String>,
    pub(super) id: Option<String>,
    pub(super) limit: u16,
}

fn page_query(args: ListArgs) -> SelectStatement {
    let mut query = Query::select();
    for column in ["id", "starts_at", "ends_at", "archived_at", "updated_at"] {
        query.expr_as(Expr::col(("e", column)).cast_as("text"), column);
    }
    query
        .columns([
            ("e", "title"),
            ("e", "description"),
            ("e", "link_url"),
            ("e", "time_zone"),
            ("e", "version"),
            ("e", "published"),
        ])
        .from_as(("private", "planner_global"), "e")
        .and_where(
            Expr::col(("e", "starts_at"))
                .lt(Expr::val(args.to).cast_as("text").cast_as("timestamptz")),
        )
        .and_where(
            Expr::col(("e", "ends_at"))
                .gt(Expr::val(args.from).cast_as("text").cast_as("timestamptz")),
        );
    if !args.manage {
        query
            .and_where(Expr::col(("e", "published")))
            .and_where(Expr::col(("e", "archived_at")).is_null());
    }
    if !args.search.is_empty() {
        use sea_query::extension::postgres::PgExpr as _;
        let joined = Expr::col(("e", "title"))
            .concatenate(Expr::val(" "))
            .concatenate(Expr::col(("e", "description")));
        query.and_where(
            Expr::from(
                Func::cust("strpos")
                    .arg(Func::lower(joined))
                    .arg(args.search),
            )
            .gt(0_i32),
        );
    }
    if let Some((at, key)) = args.before.zip(args.id) {
        query.and_where(
            Expr::tuple([Expr::col(("e", "updated_at")), Expr::col(("e", "id"))]).lt(Expr::tuple(
                [
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                    uuid(&key),
                ],
            )),
        );
    }
    query
        .order_by(("e", "updated_at"), Order::Desc)
        .order_by(("e", "id"), Order::Desc)
        .limit(u64::from(args.limit) + 1);
    query
}

pub(super) async fn list(
    db: &mut PgConnection,
    input: ListArgs,
) -> Result<(Vec<PageRow>, bool), sqlx::Error> {
    let limit = usize::from(input.limit);
    let (sql, args) = statement(&page_query(input));
    let mut rows = sqlx::query_with(sql, args).fetch_all(db).await?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let items = rows
        .iter()
        .map(PageRow::read)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((items, more))
}

pub(super) async fn receipt(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("payload").cast_as("text"), "payload")
            .expr_as(Expr::col("result").cast_as("text"), "result")
            .from(("private", "planner_write_requests"))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_values_are_bound() {
        let search = "O'Brien Köln";
        let (sql, _) = statement(&page_query(ListArgs {
            from: "2026-01-01".into(),
            to: "2026-02-01".into(),
            manage: false,
            search: search.into(),
            before: Some("2026-01-10".into()),
            id: Some("00000000-0000-0000-0000-000000000001".into()),
            limit: 50,
        }));
        assert!(!sql.0.contains(search));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.as_str().matches(" || ").count() == 2);
        assert!(
            sql.0
                .contains(r#"ORDER BY "e"."updated_at" DESC, "e"."id" DESC"#)
        );
    }
}
