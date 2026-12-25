use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, OnConflict, Query};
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
                crate::invoice_repository::builder::auth_uid(),
                uuid(key),
                Expr::val(tags.to_vec()),
                Expr::val(folder),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().column("version")),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn lock_managed(db: &mut PgConnection, key: &str) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "filing_managed"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock(sea_query::LockType::Update),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn update_managed(
    db: &mut PgConnection,
    key: &str,
    name: Option<&str>,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let mut query = Query::update();
    query
        .table(("private", "filing_managed"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("deleted_at").is_null());
    if let Some(name) = name {
        query.value("original_name", Expr::val(name));
    } else {
        query.value(
            "deleted_at",
            Expr::val(jiff::Timestamp::now().to_string())
                .cast_as("text")
                .cast_as("timestamptz"),
        );
    }
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).execute(db).await
}
