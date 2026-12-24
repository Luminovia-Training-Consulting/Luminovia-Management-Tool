//! All reads run as the recipient, including access checks and offer terms.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) async fn visible(db: &mut PgConnection) -> Result<bool, Error> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "notice_actor"))
            .and_where(Expr::col("participant").not()),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn order(
    db: &mut PgConnection,
    key: &str,
) -> Result<(Option<String>, Option<String>), Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("request_id"))
            .expr(text("linked_id"))
            .from(("private", "notice_orders"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_as_with(s, a).fetch_one(db).await
}
pub(super) async fn job(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>, Error> {
    let mut q = Query::select();
    for name in [
        "title",
        "description",
        "delivery_type",
        "time_zone",
        "currency",
        "rate_unit",
        "company_internal",
    ] {
        q.column(("j", name));
    }
    q.expr_as(Expr::col(("j", "capacity")).cast_as("int"), "capacity")
        .column(("t", "pricing_mode"));
    for name in [
        "amount",
        "total_amount",
        "gross_amount",
        "gross_total_amount",
        "regular_percent",
        "senior_percent",
        "platform_percent_override",
        "platform_share_fixed_total",
        "platform_share_per_teaching_day",
        "training_components",
    ] {
        q.expr_as(Expr::col(("t", name)).cast_as("text"), name);
    }
    let (s, a) = statement(
        q.from_as(("private", "discovery_jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "discovery_terms"),
                "t",
                Expr::col(("j", "id")).equals(("t", "id")),
            )
            .and_where(Expr::col(("j", "visible")))
            .and_where(Expr::col(("j", "id")).eq(uuid(key)))
            .and_where(Expr::col(("j", "status")).eq("published")),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn slots(db: &mut PgConnection, key: &str) -> Result<Vec<PgRow>, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .columns(["mode", "overrides_enabled", "override_mode"])
            .from(("private", "discovery_times"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .limit(50001),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn teacher(db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
    let (s, a) = statement(
        Query::select()
            .columns(["senior", "mode"])
            .expr(text("percent"))
            .expr(text("daily_rate"))
            .column("currency")
            .from(("private", "discovery_identity"))
            .and_where(Expr::col("teacher")),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn snapshot(db: &mut PgConnection) -> Result<String, Error> {
    let (s, a) =
        statement(Query::select().expr(sea_query::Func::cust("pg_catalog.pg_export_snapshot")));
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}
pub(super) async fn course_start(
    db: &mut PgConnection,
    company: bool,
    run_id: &str,
) -> Result<Option<(String, String, String, Option<String>)>, Error> {
    let view = if company {
        "notice_course_start_company"
    } else {
        "notice_course_start_lecturer"
    };
    let (s, a) = statement(
        Query::select()
            .column("title")
            .expr(text("starts_at"))
            .columns(["time_zone", "code"])
            .from(("private", view))
            .and_where(Expr::col("id").eq(uuid(run_id))),
    );
    sqlx::query_as_with(s, a).fetch_optional(db).await
}
pub(super) async fn course_start_lecturers(
    db: &mut PgConnection,
    run_id: &str,
) -> Result<Vec<(String, String)>, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .column("display_name")
            .from(("private", "notice_course_start_lecturers"))
            .and_where(Expr::col("run_id").eq(uuid(run_id)))
            .order_by("display_name", sea_query::Order::Asc)
            .order_by("lecturer_id", sea_query::Order::Asc)
            .limit(16),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
