use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};
pub(super) async fn clear_release(
    db: &mut PgConnection,
    operation: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "removal_assignment_release"))
            .and_where(Expr::col("operation_id").eq(uuid(operation))),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn remove_members(
    db: &mut PgConnection,
    lecturer: &str,
    at: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let timestamp = Expr::val(at.to_owned())
        .cast_as("text")
        .cast_as("timestamptz");
    let (sql, args) = statement(
        Query::update()
            .table(("private", "removal_assignment_members"))
            .value("removed_at", timestamp)
            .and_where(Expr::col("user_id").eq(uuid(lecturer)))
            .and_where(Expr::col("removed_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn active_member(
    db: &mut PgConnection,
    job: &str,
    lecturer: &str,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from_as(("public", "chat_members"), "m")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id")).equals(("m", "room_id")),
            )
            .and_where(Expr::col(("r", "job_id")).eq(uuid(job)))
            .and_where(Expr::col(("r", "kind")).eq(Expr::Constant("lecturer_course".into())))
            .and_where(Expr::col(("m", "user_id")).eq(uuid(lecturer)))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn successor(db: &mut PgConnection, room: &str) -> super::Result<Option<String>> {
    use crate::invoice_repository::builder::text;
    use sqlx::IntoArguments;
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("lecturer_id"), "lecturer_id")
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("id"), "id")
            .from(("private", "removal_assignment_successors"))
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    crate::invoice_repository::ordered_rows::successor(
        db,
        sqlx::query_with(sql, args.into_arguments()),
    )
    .await
}
