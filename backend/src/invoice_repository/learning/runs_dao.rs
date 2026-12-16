use super::Scope;
use crate::invoice_repository::{
    MAX_PAYMENTS,
    builder::{statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};
fn query(scope: Scope, org: Option<&str>, from: String, until: String) -> SelectStatement {
    let range = |key: &'static str| {
        let time = |v: &str| Expr::val(v).cast_as("text").cast_as("timestamptz");
        Expr::col(key)
            .gte(time(&from))
            .and(Expr::col(key).lt(time(&until)))
    };
    let mut slots = Query::select()
        .column("course_run_id")
        .from(("private", "learning_slots"))
        .take();
    let scheduled =
        Expr::col(("r", "id")).in_subquery(slots.clone().and_where(range("starts_at")).take());
    let unscheduled = range("created_at").and(
        Expr::exists(
            slots
                .and_where(Expr::col("course_run_id").equals(("r", "id")))
                .take(),
        )
        .not(),
    );
    let mut q = Query::select()
        .expr_as(text("id"), "id")
        .columns([
            "title",
            "organisation",
            "class_name",
            "customer_visible",
            "published",
        ])
        .expr_as(Expr::col("archived_at").is_not_null(), "archived")
        .expr_as(text("created_at"), "created_at")
        .from_as(("private", "learning_runs_v2"), "r")
        .and_where(scheduled.or(unscheduled))
        .limit(MAX_PAYMENTS as u64 + 1)
        .take();
    if let Some(org) = org {
        q.and_where(Expr::col("organisation_id").eq(uuid(org)));
    }
    if scope != Scope::Staff {
        q.and_where(Expr::col("archived_at").is_null());
    }
    let grant = match scope {
        Scope::Staff => "staff",
        Scope::Personal => "teacher",
        Scope::Company => "company",
    };
    q.and_where(Expr::col(grant).eq(true)).take()
}
pub(super) async fn runs(
    db: &mut PgConnection,
    scope: Scope,
    org: Option<&str>,
    from: String,
    until: String,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&query(scope, org, from, until));
    sqlx::query_with(sql, args).fetch_all(db).await
}
#[test]
fn only_staff_can_include_archived_courses() {
    for (scope, flag) in [
        (Scope::Company, "company"),
        (Scope::Personal, "teacher"),
        (Scope::Staff, "staff"),
    ] {
        let (sql, _) = statement(&query(
            scope,
            Some("private-org"),
            "start".into(),
            "end".into(),
        ));
        assert_eq!(
            sql.0.contains("\"archived_at\" IS NULL"),
            scope != Scope::Staff
        );
        assert!(sql.0.contains(&format!("\"{flag}\"")));
        assert!(!sql.0.contains("private-org"));
    }
}
