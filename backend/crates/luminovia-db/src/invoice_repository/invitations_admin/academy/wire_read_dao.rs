use super::super::Result;
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn retry_source(
    db: &mut PgConnection,
    id: &Option<String>,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["display_name", "role"])
            .expr_as(
                Expr::col("organisation_id").cast_as("text"),
                "organisation_id",
            )
            .columns(["company_invitation", "delivery_course_bound"])
            .expr_as(
                Expr::col("delivery_course_id").cast_as("text"),
                "delivery_course_id",
            )
            .from(("private", "invite_academy_requests"))
            .and_where(Expr::col("id").eq(Expr::val(id.clone()).cast_as("text").cast_as("uuid")))
            .and_where(Expr::col("mode").eq(Expr::Constant("invite".into())))
            .and_where(Expr::col("status").eq(Expr::Constant("failed".into())))
            .and_where(Expr::col("delivery_rejected"))
            .and_where(Expr::col("user_id").is_null())
            .lock(LockType::Update),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

type Rows<'a> = futures_core::stream::BoxStream<'a, sqlx::Result<PgRow>>;

pub(super) fn attempts<'a>(db: &'a mut PgConnection, id: &Option<String>) -> Rows<'a> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("actor_id").cast_as("text"), "actor_id")
            .expr_as(Expr::col("request_id").cast_as("text"), "request_id")
            .column("email")
            .expr_as(
                crate::invoice_repository::builder::auth_uid().cast_as("text"),
                "actor",
            )
            .from(("private", "invite_academy_requests"))
            .and_where(
                Expr::col("retry_of").eq(Expr::val(id.clone()).cast_as("text").cast_as("uuid")),
            ),
    );
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) async fn reservation(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .expr_as(Expr::col("user_id").cast_as("text"), "user_id")
            .columns(["email", "display_name"])
            .expr_as(Expr::col("role"), "requested_role")
            .expr_as(
                Expr::col("organisation_id").cast_as("text"),
                "organisation_id",
            )
            .columns(["mode", "status", "company_invitation"])
            .expr_as(Expr::col("retry_of").cast_as("text"), "retry_of")
            .expr_as(Expr::col("created_at").cast_as("text"), "created_at")
            .from(("private", "invite_academy_requests"))
            .and_where(Expr::col("actor_id").eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(Expr::col("request_id").eq(crate::invoice_repository::builder::uuid(key)))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) fn limits(db: &mut PgConnection, worker: bool) -> Rows<'_> {
    let view = if worker {
        "identity_recent"
    } else {
        "invite_academy_activity"
    };
    let (sql, args) = statement(
        Query::select()
            .columns(["own", "destination", "local_installation"])
            .expr_as(Expr::col("mode").cast_as("text"), "mode")
            .expr_as(Expr::col("status").cast_as("text"), "status")
            .expr_as(Expr::col("created_at").cast_as("text"), "created_at")
            .from(("private", view)),
    );
    sqlx::query_with(sql, args).fetch(db)
}
