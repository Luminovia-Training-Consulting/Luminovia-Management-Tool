use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn locked(column: &'static str, table: &'static str, id: &str, version: i32) -> SelectStatement {
    Query::select()
        .column(column)
        .from(("private", table))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("version").eq(version))
        .lock_exclusive()
        .to_owned()
}

pub(super) async fn preparation(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<Option<bool>> {
    let (sql, args) = statement(&locked("done", "ws_edit_preparation", id, version));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn answer(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<Option<Option<String>>> {
    let (sql, args) = statement(&locked("answer", "ws_edit_questions", id, version));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn file(db: &mut PgConnection, id: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "ws_files"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("hidden").not()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn version(db: &mut PgConnection, feedback: bool) -> Result<Option<i32>> {
    let table = if feedback {
        "ws_edit_feedback"
    } else {
        "ws_edit_notes"
    };
    let (sql, args) = statement(Query::select().column("version").from(("private", table)));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn update_feedback(
    db: &mut PgConnection,
    rating: i32,
    comment: &str,
    next: i32,
    current: i32,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ws_edit_feedback"))
            .value("rating", rating)
            .value("comment", comment.to_owned())
            .value("version", next)
            .and_where(Expr::col("version").eq(current))
            .returning_col("version"),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn insert_feedback(
    db: &mut PgConnection,
    run: &str,
    kind: &str,
    rating: i32,
    comment: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_feedback"))
            .columns(["run_id", "user_id", "kind", "rating", "comment"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::val(kind.to_owned()),
                Expr::val(rating),
                Expr::val(comment.to_owned()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn update_note(
    db: &mut PgConnection,
    note: &str,
    next: i32,
    current: i32,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ws_edit_notes"))
            .value("body", note.to_owned())
            .value("version", next)
            .and_where(Expr::col("version").eq(current))
            .returning_col("version"),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn insert_note(db: &mut PgConnection, run: &str, note: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_notes"))
            .columns(["run_id", "user_id", "body"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::val(note.to_owned()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn insert_question(
    db: &mut PgConnection,
    run: &str,
    body: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_questions"))
            .columns(["run_id", "author_id", "body"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::val(body.to_owned()),
            ])
            .returning(Query::returning().expr(Expr::col("id").cast_as("text"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
