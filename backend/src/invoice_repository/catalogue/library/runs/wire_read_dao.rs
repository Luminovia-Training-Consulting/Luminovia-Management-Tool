use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

use super::super::super::Result;

fn optional_text(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned)).cast_as("text")
}

pub(super) async fn page(
    db: &mut PgConnection,
    actor: &str,
    run: Option<&str>,
    company: Option<&str>,
    before_at: Option<&str>,
    before_id: Option<&str>,
    internal: bool,
) -> Result<Vec<PgRow>> {
    let timestamp = || optional_text(before_at).cast_as("timestamptz");
    let offers = Query::select()
        .column(("j", "course_run_id"))
        .from_as(("private", "library_offers_v2"), "j")
        .and_where(Expr::col(("j", "course_run_id")).eq(Expr::col(("r", "id"))))
        .and_where(Expr::col(("j", "company_internal")))
        .and_where(Expr::col(("j", "mine")))
        .to_owned();
    let (sql, args) =
        statement(
            Query::select()
                .expr_as(Expr::col(("r", "id")).cast_as("text"), "id")
                .expr_as(
                    Expr::col(("r", "template_id")).cast_as("text"),
                    "template_id",
                )
                .expr_as(
                    Expr::col(("r", "organisation_id")).cast_as("text"),
                    "organisation_id",
                )
                .columns([
                    ("r", "time_zone"),
                    ("r", "delivery_type"),
                    ("r", "venue"),
                    ("r", "published"),
                    ("r", "teaching_language"),
                    ("r", "creation_origin"),
                    ("r", "own_lecturers_only"),
                ])
                .expr_as(
                    Expr::col(("r", "archived_at")).cast_as("text"),
                    "archived_at",
                )
                .expr_as(Expr::col(("r", "created_at")).cast_as("text"), "created_at")
                .from_as(("private", "library_runs"), "r")
                .and_where(
                    Expr::from(Func::cust("auth.uid"))
                        .eq(Expr::val(actor.to_owned()).cast_as("text").cast_as("uuid")),
                )
                .and_where(
                    optional_text(run)
                        .is_null()
                        .or(Expr::col(("r", "id")).eq(optional_text(run).cast_as("uuid"))),
                )
                .and_where(optional_text(company).is_null().or(
                    Expr::col(("r", "organisation_id")).eq(optional_text(company).cast_as("uuid")),
                ))
                .and_where(
                    optional_text(before_at)
                        .is_null()
                        .or(Expr::col(("r", "created_at")).lt(timestamp()))
                        .or(Expr::col(("r", "created_at")).eq(timestamp()).and(
                            Expr::col(("r", "id")).gt(optional_text(before_id).cast_as("uuid")),
                        )),
                )
                .and_where(Expr::val(!internal).or(Expr::exists(offers)))
                .order_by(("r", "created_at"), Order::Desc)
                .order_by(("r", "id"), Order::Asc)
                .limit(50),
        );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
