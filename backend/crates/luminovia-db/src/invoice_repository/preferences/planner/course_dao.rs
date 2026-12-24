//! Course calendar pages and the related rows on the same connection.
use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    builder::{statement, text, uuid, uuid_set},
    period::bounded,
};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement,
    WithQuery, extension::postgres::PgExpr,
};
use sqlx::{PgConnection, postgres::PgRow};
pub(super) const PAGE: usize = 250;

#[derive(sqlx::FromRow)]
pub(super) struct RunSlotRow {
    pub(super) id: String,
    pub(super) template_id: String,
    pub(super) organisation_id: Option<String>,
    pub(super) time_zone: String,
    pub(super) title: Option<String>,
    pub(super) name: Option<String>,
    pub(super) slot_id: String,
    pub(super) starts_at: String,
    pub(super) ends_at: String,
}

#[derive(sqlx::FromRow)]
pub(super) struct TemplateTopicRow {
    pub(super) template_id: String,
    pub(super) topic_id: Option<String>,
    pub(super) label_de: Option<String>,
    pub(super) label_en: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(super) struct CourseLecturerRow {
    pub(super) course_run_id: String,
    pub(super) lecturer_id: String,
    pub(super) display_name: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(super) struct MetadataRow {
    pub(super) id: String,
    pub(super) organisation_id: Option<String>,
    pub(super) course_run_id: Option<String>,
    pub(super) title: String,
    pub(super) organisation_name: Option<String>,
    pub(super) customer_name_fallback: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(super) struct JobTopicRow {
    pub(super) id: String,
    pub(super) topic_id: String,
    pub(super) label_de: String,
    pub(super) label_en: String,
}

fn overlap(start: &str, end: &str) -> SelectStatement {
    let at = |s: &str| {
        Expr::val(s.to_owned())
            .cast_as("text")
            .cast_as("timestamptz")
    };
    Query::select()
        .from_as(("private", "planner_course_slots"), "s")
        .and_where(Expr::col(("s", "starts_at")).lt(at(end)))
        .and_where(Expr::col(("s", "ends_at")).gt(at(start)))
        .take()
}
async fn load<T>(db: &mut PgConnection, q: &mut SelectStatement) -> sqlx::Result<Vec<T>>
where
    T: Send + Unpin + for<'r> sqlx::FromRow<'r, PgRow>,
{
    let (sql, args) = statement(q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
/// Drives from the requested session window in a single CTE so
/// `planner_course_slots` and `planner_runs` are scanned once per page.
/// Visibility is enforced by the underlying planner views.
pub(super) async fn runs_with_slots(
    db: &mut PgConnection,
    start: &str,
    end: &str,
    after: Option<&str>,
) -> sqlx::Result<Vec<RunSlotRow>> {
    let mut windowed_slots = overlap(start, end);
    windowed_slots.columns([
        ("s", "id"),
        ("s", "course_run_id"),
        ("s", "starts_at"),
        ("s", "ends_at"),
    ]);
    if let Some(after) = after {
        windowed_slots.and_where(Expr::col(("s", "course_run_id")).gt(uuid(after)));
    }
    let mut slots_cte = CommonTableExpression::new();
    slots_cte
        .table_name("windowed_slots")
        .materialized(true)
        .query(windowed_slots);

    let mut windowed_runs = Query::select();
    windowed_runs
        .column(("ws", "course_run_id"))
        .from_as("windowed_slots", "ws")
        .group_by_col(("ws", "course_run_id"))
        .order_by(("ws", "course_run_id"), Order::Asc)
        .limit(PAGE as u64 + 1);
    let mut runs_cte = CommonTableExpression::new();
    runs_cte.table_name("windowed_runs").query(windowed_runs);

    let mut q = Query::select();
    for field in ["id", "template_id", "organisation_id"] {
        q.expr_as(Expr::col(("r", field)).cast_as("text"), field);
    }
    q.columns([("r", "time_zone"), ("r", "title"), ("r", "name")])
        .expr_as(Expr::col(("ws", "id")).cast_as("text"), "slot_id")
        .expr_as(Expr::col(("ws", "starts_at")).cast_as("text"), "starts_at")
        .expr_as(Expr::col(("ws", "ends_at")).cast_as("text"), "ends_at")
        .from_as("windowed_runs", "wr")
        .join_as(
            JoinType::InnerJoin,
            ("private", "planner_runs"),
            "r",
            Expr::col(("r", "id")).equals(("wr", "course_run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "windowed_slots",
            "ws",
            Expr::col(("ws", "course_run_id")).equals(("wr", "course_run_id")),
        )
        .order_by(("r", "id"), Order::Asc)
        .order_by(("ws", "starts_at"), Order::Asc)
        .order_by(("ws", "id"), Order::Asc);
    let (sql, args) = statement(WithQuery::new().cte(slots_cte).cte(runs_cte).query(q));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn template_topics(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<Vec<TemplateTopicRow>, ReadError> {
    bounded(
        load(
            db,
            Query::select()
                .expr_as(text("template_id"), "template_id")
                .expr_as(text("topic_id"), "topic_id")
                .columns(["label_de", "label_en"])
                .from_as(("private", "planner_course_topics"), "l")
                .and_where(uuid_set("template_id", ids))
                .order_by(("l", "template_id"), Order::Asc)
                .order_by(("l", "topic_id"), Order::Asc)
                .limit(MAX_PAYMENTS as u64 + 1),
        )
        .await?,
    )
}
pub(super) async fn course_lecturers(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<Vec<CourseLecturerRow>, ReadError> {
    bounded(
        load(
            db,
            Query::select()
                .expr_as(text("course_run_id"), "course_run_id")
                .expr_as(text("lecturer_id"), "lecturer_id")
                .column("display_name")
                .from_as(("private", "planner_course_lecturers"), "l")
                .and_where(uuid_set("course_run_id", ids))
                .order_by(("l", "course_run_id"), Order::Asc)
                .order_by(("l", "display_name"), Order::Asc)
                .order_by(("l", "lecturer_id"), Order::Asc)
                .limit(MAX_PAYMENTS as u64 + 1),
        )
        .await?,
    )
}
pub(super) async fn metadata(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<MetadataRow>, ReadError> {
    let mut q = Query::select();
    for field in ["id", "organisation_id", "course_run_id"] {
        q.expr_as(text(field), field);
    }
    let fallback = Expr::from(Func::cust("to_jsonb").arg(Expr::col("j")))
        .cast_json_field("customer_name_fallback");
    bounded(
        load(
            db,
            q.columns(["title", "organisation_name"])
                .expr_as(fallback, "customer_name_fallback")
                .from_as(("private", "planner_metadata"), "j")
                .and_where(uuid_set("id", ids))
                .order_by(("j", "id"), Order::Asc)
                .limit(MAX_PAYMENTS as u64 + 1),
        )
        .await?,
    )
}
pub(super) async fn job_topics(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<JobTopicRow>, ReadError> {
    bounded(
        load(
            db,
            Query::select()
                .expr_as(text("id"), "id")
                .expr_as(text("topic_id"), "topic_id")
                .columns(["label_de", "label_en"])
                .from_as(("private", "planner_topics"), "t")
                .and_where(uuid_set("id", ids))
                .order_by(("t", "id"), Order::Asc)
                .order_by(("t", "label_de"), Order::Asc)
                .order_by(("t", "topic_id"), Order::Asc)
                .limit(MAX_PAYMENTS as u64 + 1),
        )
        .await?,
    )
}
