//! Bound writes for course outlines and attendance evidence.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, OnConflict, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};

fn actor() -> Expr {
    crate::invoice_repository::builder::auth_uid()
}

pub(super) async fn insert_outline(
    db: &mut PgConnection,
    run: &str,
    version: &str,
    next: i32,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "filing_outlines"))
            .columns(["course_run_id", "lecturer_id", "version_id", "revision"])
            .values_panic([uuid(run), actor(), uuid(version), Expr::val(next)])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn update_outline(
    db: &mut PgConnection,
    version: &str,
    next: i32,
    current: i32,
    at: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "filing_outlines"))
            .value("version_id", uuid(version))
            .value("revision", next)
            .value(
                "updated_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("revision").eq(current)),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn restore_resource(
    db: &mut PgConnection,
    key: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "filing_resources"))
            .value("removed_at", Expr::null())
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn attach_internal(
    db: &mut PgConnection,
    session: &str,
    key: &str,
    version: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "filing_attach_internal"))
            .columns(["session_id", "resource_id", "version_id", "attached_by"])
            .values_panic([uuid(session), uuid(key), uuid(version), actor()])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn attach_scan(
    db: &mut PgConnection,
    session: &str,
    version: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "filing_attach_scan"))
            .columns(["session_id", "version_id", "attached_by", "source"])
            .values_panic([
                uuid(session),
                uuid(version),
                actor(),
                Expr::Constant("academy_scan".into()),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
