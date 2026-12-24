use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::PgConnection;

pub(super) async fn company(db: &mut PgConnection, edit: bool) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "operational_company"))
            .lock(if edit {
                LockType::NoKeyUpdate
            } else {
                LockType::Share
            }),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn current(
    db: &mut PgConnection,
    key: &str,
    edit: bool,
) -> Result<Option<(i32, String, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("revision")
            .expr(Expr::col("config").cast_as("text"))
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .from(("private", "operational_presets"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock(if edit {
                LockType::Update
            } else {
                LockType::Share
            }),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn archive(
    db: &mut PgConnection,
    key: &str,
    revision: i32,
    at: &str,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "operational_presets"))
            .value(
                "archived_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .value("revision", revision)
            .and_where(Expr::col("id").eq(uuid(key)))
            .returning(Query::returning().column("id")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn update(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    config: &str,
    revision: i32,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "operational_presets"))
            .value("name", name)
            .value(
                "config",
                Expr::val(config.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
            )
            .value("revision", revision)
            .and_where(Expr::col("id").eq(uuid(key)))
            .returning(Query::returning().column("id")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn reached(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1_i32.into()))
            .from(("private", "operational_presets"))
            .and_where(Expr::col("archived_at").is_null())
            .limit(1)
            .offset(99),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn insert(
    db: &mut PgConnection,
    org: &str,
    name: &str,
    config: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "operational_presets"))
            .columns(["organisation_id", "name", "config"])
            .values_panic([
                uuid(org),
                Expr::val(name.to_owned()),
                Expr::val(config.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
            ])
            .returning(Query::returning().expr(crate::invoice_repository::builder::text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
