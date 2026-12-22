use crate::invoice_repository::builder::{statement, text as column_text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

use super::super::super::Result;

fn page_query(
    actor: &str,
    run: Option<&str>,
    company: Option<&str>,
    before_at: Option<&str>,
    before_id: Option<&str>,
    internal: bool,
) -> SelectStatement {
    let mut query = Query::select();
    query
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
            Expr::SubQuery(
                None,
                Box::new(Query::select().expr(Func::cust("auth.uid")).take().into()),
            )
            .eq(uuid(actor)),
        );
    if let Some(run_id) = run {
        query.and_where(Expr::col(("r", "id")).eq(uuid(run_id)));
    }
    if let Some(company_id) = company {
        query.and_where(Expr::col(("r", "organisation_id")).eq(uuid(company_id)));
    }
    if let (Some(at), Some(bid)) = (before_at, before_id) {
        let timestamp = Expr::val(at.to_owned())
            .cast_as("text")
            .cast_as("timestamptz");
        query.and_where(
            Expr::col(("r", "created_at"))
                .lt(timestamp.clone())
                .or(Expr::col(("r", "created_at"))
                    .eq(timestamp)
                    .and(Expr::col(("r", "id")).gt(uuid(bid)))),
        );
    }
    if internal {
        let offers = Query::select()
            .column(("j", "course_run_id"))
            .from_as(("private", "library_offers_v2"), "j")
            .and_where(Expr::col(("j", "course_run_id")).eq(Expr::col(("r", "id"))))
            .and_where(Expr::col(("j", "company_internal")))
            .and_where(Expr::col(("j", "mine")))
            .to_owned();
        query.and_where(Expr::exists(offers));
    }
    query
        .order_by(("r", "created_at"), Order::Desc)
        .order_by(("r", "id"), Order::Asc)
        .limit(50)
        .take()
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
    let (sql, args) = statement(&page_query(
        actor, run, company, before_at, before_id, internal,
    ));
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
    let mut query = Query::select();
    query
        .expr(column_text("id"))
        .expr(column_text("course_run_id"))
        .columns(["title", "status", "company_internal"])
        .expr(column_text("claim_deadline"))
        .columns(["capacity", "mine"])
        .from(("private", "library_offers_v2"))
        .and_where(uuid_set("course_run_id", ids));
    if internal {
        query.and_where(Expr::col("company_internal").and(Expr::col("mine")));
    }
    let (sql, args) = statement(
        query
            .order_by("course_run_id", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(2001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn templates(
    db: &mut PgConnection,
    keys: &[String],
    full: bool,
) -> Result<Vec<PgRow>> {
    let mut query = Query::select();
    query
        .expr(column_text("id"))
        .columns(["title", "description"]);
    if full {
        query.columns(["syllabus", "prerequisites"]);
    }
    let (sql, args) = statement(
        query
            .column("exam_required")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_query_omits_optional_filters_and_internal_subquery_when_absent() {
        let (sql, _) = statement(&page_query(
            "00000000-0000-4000-8000-000000000001",
            None,
            None,
            None,
            None,
            false,
        ));
        let plain = sql.0;
        assert!(!plain.contains("IS NULL"), "{plain}");
        assert!(!plain.contains("library_offers_v2"), "{plain}");
        assert!(!plain.contains("organisation_id\" ="), "{plain}");
        assert!(plain.contains("(SELECT auth.uid())"), "{plain}");

        let (sql, _) = statement(&page_query(
            "00000000-0000-4000-8000-000000000001",
            Some("00000000-0000-4000-8000-000000000002"),
            None,
            None,
            None,
            true,
        ));
        let targeted = sql.0;
        assert!(!targeted.contains("IS NULL"), "{targeted}");
        assert!(targeted.contains(r#""r"."id" ="#), "{targeted}");
        assert!(targeted.contains("library_offers_v2"), "{targeted}");
        assert!(targeted.contains("(SELECT auth.uid())"), "{targeted}");
    }
}
