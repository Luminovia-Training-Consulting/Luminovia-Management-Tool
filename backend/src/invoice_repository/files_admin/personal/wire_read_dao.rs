use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use sqlx::PgConnection;

pub(super) async fn update_labels(
    db: &mut PgConnection,
    tags: &[String],
    folder: &str,
    current: i32,
    next: i32,
    at: String,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "filing_labels"))
            .values([
                ("tags", Expr::val(tags.to_vec())),
                ("folder", Expr::val(folder)),
                ("version", Expr::val(next)),
                (
                    "updated_at",
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                ),
            ])
            .and_where(Expr::col("version").eq(current))
            .returning(Query::returning().column("version")),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn insert_labels(
    db: &mut PgConnection,
    key: &str,
    tags: &[String],
    folder: &str,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "filing_labels"))
            .columns(["user_id", "document_id", "tags", "folder"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(key),
                Expr::val(tags.to_vec()),
                Expr::val(folder),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().column("version")),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
