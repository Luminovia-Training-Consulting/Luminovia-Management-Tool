use crate::invoice_repository::builder::{statement, text as column_text, uuid_set};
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

pub(super) async fn slots(db: &mut PgConnection, ids: &[String]) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(column_text("course_run_id"))
            .expr(column_text("id"))
            .expr(column_text("starts_at"))
            .expr(column_text("ends_at"))
            .from(("private", "library_slots"))
            .and_where(uuid_set("course_run_id", ids))
            .order_by("course_run_id", Order::Asc)
            .order_by("starts_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(10001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn offers(
    db: &mut PgConnection,
    ids: &[String],
    internal: bool,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(column_text("id"))
            .expr(column_text("course_run_id"))
            .columns(["title", "status", "company_internal"])
            .expr(column_text("claim_deadline"))
            .columns(["capacity", "mine"])
            .from(("private", "library_offers_v2"))
            .and_where(uuid_set("course_run_id", ids))
            .and_where(
                Expr::val(!internal).or(Expr::col("company_internal").and(Expr::col("mine"))),
            )
            .order_by("course_run_id", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(2001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn templates(db: &mut PgConnection, keys: &[String]) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(column_text("id"))
            .columns([
                "title",
                "description",
                "syllabus",
                "prerequisites",
                "exam_required",
            ])
            .expr(column_text("archived_at"))
            .expr(column_text("owner_organisation_id"))
            .expr(column_text("building_block_id"))
            .expr(column_text("building_block_source_id"))
            .from(("private", "library_templates"))
            .and_where(uuid_set("id", keys))
            .order_by("id", Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
