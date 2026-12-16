use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn tests(db: &mut PgConnection) -> super::super::Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("protocol").cast_as("text"), "protocol")
            .expr_as(Expr::col("status").cast_as("text"), "status")
            .column("error_code")
            .expr_as(Expr::col("created_at").cast_as("text"), "created_at")
            .expr_as(Expr::col("finished_at").cast_as("text"), "finished_at")
            .from_as(("private", "oversight_tests"), "t")
            .order_by(("t", "protocol"), Order::Asc)
            .order_by(("t", "created_at"), Order::Desc),
    );
    super::super::super::ordered_rows::first(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "edition",
                "users",
                "roles",
                "gross",
                "admin",
                "management",
                "writable",
            ])
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("mail")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn academy(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .column("email")
            .expr_as(Expr::col("created_at").cast_as("text"), "created_at")
            .column("delivery_rejected")
            .expr_as(Expr::col("status").cast_as("text"), "status")
            .columns([
                "unclaimed",
                "company_invitation",
                "delivery_course_bound",
                "current_course",
            ])
            .from_as(("private", "oversight_academy"), "i")
            .order_by(("i", "created_at"), Order::Desc)
            .order_by(("i", "id"), Order::Asc)
            .limit(80),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

fn invite_range(completed: bool) -> sea_query::SelectStatement {
    let mut q = Query::select();
    for field in [
        "id",
        "created_at",
        "completed_at",
        "requested_role",
        "organisation_id",
    ] {
        q.expr_as(Expr::col(("i", field)).cast_as("text"), field);
    }
    q.columns(["email", "delivery_rejected", "unclaimed"])
        .from_as(("private", "oversight_invites"), "i");
    let time = if completed {
        q.and_where(Expr::col("completed_at").is_not_null());
        "completed_at"
    } else {
        q.and_where(Expr::col("completed_at").is_null());
        "created_at"
    };
    q.order_by(("i", time), Order::Desc)
        .order_by(("i", "id"), Order::Asc)
        .limit(80);
    Query::select()
        .column(sea_query::Asterisk)
        .from_subquery(q, "invites")
        .take()
}
pub(super) async fn invitations(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) =
        statement(invite_range(true).union(sea_query::UnionType::All, invite_range(false)));
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) fn failures(
    db: &mut PgConnection,
) -> futures_core::stream::BoxStream<'_, Result<PgRow, sqlx::Error>> {
    let page = Query::select()
        .column(sea_query::Asterisk)
        .from(("private", "oversight_failures"))
        .order_by("finished_at", Order::Desc)
        .order_by("id", Order::Asc)
        .limit(80)
        .take();
    let mut q = Query::select();
    for field in ["id", "state", "created_at", "finished_at"] {
        q.expr_as(Expr::col(("f", field)).cast_as("text"), field);
    }
    for field in [
        "error_code",
        "active",
        "confirmed",
        "recipient",
        "kind",
        "same_occurrence",
    ] {
        q.column(("f", field));
    }
    let (sql, args) = statement(
        q.expr_as(Expr::col(("r", "outbox_id")).cast_as("text"), "receipt")
            .from_subquery(page, "f")
            .join_as(
                sea_query::JoinType::LeftJoin,
                ("private", "oversight_retries"),
                "r",
                Expr::col(("r", "outbox_id")).equals(("f", "id")),
            ),
    );
    sqlx::query_with(sql, args).fetch(db)
}
