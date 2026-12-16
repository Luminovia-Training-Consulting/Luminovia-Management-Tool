//! Bound dispatch contact and class reads.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn contacts(
    db: &mut PgConnection,
    job: &str,
    org: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let c = |table: &'static str, column: &'static str| Expr::col((table, column));
    let (sql, args) = statement(
        Query::select()
            .expr_as(c("c", "id").cast_as("text"), "id")
            .column(("c", "name"))
            .column(("c", "email"))
            .column(("c", "phone"))
            .column(("c", "configured"))
            .expr_as(c("c", "default_id").cast_as("text"), "default_id")
            .expr_as(c("w", "contact_id").cast_as("text"), "contact_id")
            .from_as(("private", "dispatch_contacts"), "c")
            .join_as(
                JoinType::LeftJoin,
                ("private", "dispatch_course_contact"),
                "w",
                c("w", "id").eq(uuid(job)),
            )
            .and_where(c("c", "organisation_id").eq(uuid(org)))
            .order_by(("c", "created_at"), Order::Desc)
            .order_by(("c", "id"), Order::Desc)
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn class(
    db: &mut PgConnection,
    id: &str,
    org: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .column("name")
            .column("meeting_url")
            .from(("private", "dispatch_write_classes"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .lock(LockType::Share),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
