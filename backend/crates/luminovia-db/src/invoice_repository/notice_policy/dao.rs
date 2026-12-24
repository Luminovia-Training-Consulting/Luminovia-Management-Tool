//! Scoped preference and eligibility projections. The calendar exposes the
//! order of events only. Both installer and reader use the same projection.
use super::{LearningPreference, PgConnection, PgRow, ReadError, Result};
use crate::invoice_repository::{
    builder::{statement, text, uuid, uuid_set},
    period::bounded,
};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
const PAGE: u64 = 50001;

pub(super) async fn preferences(
    db: &mut PgConnection,
    origin: &str,
    kind: &str,
) -> Result<Vec<(String, Option<bool>)>> {
    let view = match (origin, kind) {
        ("forum", "forum_reply") => "np_forum",
        ("learning", kind) => match LearningPreference::for_kind(kind).ok_or(ReadError::Invalid)? {
            LearningPreference::Chat => "np_learning_chat",
            LearningPreference::JobUpdates => "np_learning_job_updates",
        },
        _ => return Err(ReadError::Invalid),
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .column("enabled")
            .from(("private", view))
            .limit(PAGE),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

type ChatMember = (String, Option<bool>, bool, Option<bool>);
pub(super) async fn chat(db: &mut PgConnection) -> Result<Vec<ChatMember>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .columns(["enabled", "muted", "explicit_mention"])
            .from(("private", "np_chat"))
            .limit(PAGE),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

fn fields(q: &mut SelectStatement, names: &[&'static str]) {
    for &field in names {
        q.expr_as(text(field), field);
    }
}

pub(super) async fn job(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let mut q = Query::select();
    fields(
        &mut q,
        &[
            "id",
            "status",
            "created_by",
            "course_run_id",
            "claim_deadline",
            "selection_ends_at",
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
        ],
    );
    let (sql, args) = statement(
        q.expr_as(Expr::col("capacity").cast_as("integer"), "capacity")
            .columns([
                "company_internal",
                "own_lecturers_only",
                "audience_state",
                "audience",
                "time_zone",
                "delivery_type",
                "rate_unit",
                "currency",
                "pricing_mode",
            ])
            .from(("private", "np_job"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)
}

async fn rows(db: &mut PgConnection, q: &mut SelectStatement) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(q.limit(PAGE));
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn slots(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    fields(&mut q, &["id", "starts_at", "ends_at"]);
    rows(
        db,
        q.columns(["mode", "overrides_enabled", "override_mode"])
            .from(("private", "np_slots")),
    )
    .await
}

// The publication path only needs consent, company visibility and selection.
// No compensation details, profile preferences or CV checks are needed.
pub(super) type Subscriber = (String, Option<bool>, bool, bool, bool);

pub(super) async fn subscribers(db: &mut PgConnection) -> Result<Vec<Subscriber>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["job_updates", "blocked", "member", "invited"])
            .from(("private", "np_people"))
            .limit(PAGE),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn people(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    fields(&mut q, &["id", "percent", "daily_rate"]);
    rows(
        db,
        q.columns([
            "job_updates",
            "member",
            "direct",
            "invited",
            "blocked",
            "senior",
            "mode",
            "currency",
            "exempt",
            "cv",
            "teaching_language",
            "languages",
            "required",
            "qualifications",
            "evidence",
        ])
        .from(("private", "np_people")),
    )
    .await
}

pub(super) async fn confirmed(db: &mut PgConnection) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .from(("private", "np_confirmed"))
            .limit(PAGE),
    );
    bounded(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn subjects(db: &mut PgConnection) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("topic_id"))
            .from(("private", "np_subjects"))
            .limit(PAGE),
    );
    bounded(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn taxonomy(db: &mut PgConnection) -> Result<Vec<(String, Option<String>, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("parent_id"))
            .expr(Expr::col("archived_at").is_not_null())
            .from(("private", "notice_taxonomy"))
            .limit(PAGE),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn contracts(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    fields(
        &mut q,
        &[
            "id",
            "user_id",
            "parent_contract_id",
            "status",
            "effective_from",
            "expires_at",
        ],
    );
    rows(
        db,
        q.expr_as(Expr::col("version"), "contract_version")
            .expr_as(Expr::col("revoked_at").is_not_null(), "revoked")
            .from(("private", "np_contracts"))
            .and_where(uuid_set("user_id", ids)),
    )
    .await
}
pub(super) async fn credentials(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    fields(&mut q, &["user_id", "topic_id", "valid_until"]);
    rows(
        db,
        q.columns(["verified", "evidence"])
            .from(("private", "np_credentials"))
            .and_where(uuid_set("user_id", ids)),
    )
    .await
}

fn edges(users: &[&str]) -> SelectStatement {
    Query::select()
        .expr(text("user_id"))
        .column("opening")
        .from(("private", "np_calendar_edges"))
        .and_where(
            Expr::col("user_id")
                .is_null()
                .or(uuid_set("user_id", users)),
        )
        .order_by("boundary_at", Order::Asc)
        .order_by("opening", Order::Asc)
        .take()
}
pub fn calendar_signature() -> String {
    statement(&edges(&[])).0.0
}

pub(super) async fn visit_edges(
    db: &mut PgConnection,
    users: &[&str],
    mut visit: impl FnMut(Option<&str>, bool) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(&edges(users));
    let mut stream = sqlx::query_as_with::<_, (Option<String>, bool), _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        let (id, opening) = row?;
        visit(id.as_deref(), opening)?;
    }
    Ok(())
}

#[test]
fn calendar_signature_is_stable_and_does_not_project_times() {
    let sql = calendar_signature();
    assert_eq!(sql, statement(&edges(&["private-a", "private-b"])).0.0);
    assert!(!sql.contains("private-"));
    let (projection, ordering) = sql.split_once(" ORDER BY ").unwrap();
    assert!(!projection.contains("boundary_at"));
    assert_eq!(ordering, r#""boundary_at" ASC, "opening" ASC"#);
}
