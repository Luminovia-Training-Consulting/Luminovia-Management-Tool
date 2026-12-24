//! Candidate, booking and correction facts. Restrict on the scoped views
//! before materializing any rows and preserve the original read limits.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, JoinType, LockType, Order, Query, SelectStatement,
};
use sqlx::{PgConnection, Result, postgres::PgRow};
fn cast(value: Option<String>, target: &'static str) -> Expr {
    Expr::val(value).cast_as("text").cast_as(target)
}
fn columns(q: &mut SelectStatement, fields: &[&'static str]) {
    for &field in fields {
        q.expr_as(text(field), field);
    }
}
fn pricing() -> SelectStatement {
    let mut q = Query::select();
    columns(
        &mut q,
        &[
            "course_run_id",
            "claim_deadline",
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
            "selection_ends_at",
        ],
    );
    q.columns([
        "company_internal",
        "own_lecturers_only",
        "time_zone",
        "rate_unit",
        "delivery_type",
        "currency",
        "pricing_mode",
        "terms_version",
        "audience_state",
        "audience",
    ])
    .expr_as(Expr::col("capacity").cast_as("int"), "capacity")
    .expr_as(Expr::col("archived_at").is_not_null(), "archived");
    q
}
pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<String>> {
    let admin = Query::select()
        .column("role")
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").eq(Expr::Constant("admin".into())))
        .take();
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "market_actor"))
            .and_where(Expr::col("teacher").or(Expr::col("manager").and(Expr::exists(admin)))),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn busy(
    db: &mut PgConnection,
    first: String,
    last: String,
) -> Result<Vec<(String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "allocation_busy"))
            .and_where(Expr::col("starts_at").lt(cast(Some(last), "timestamptz")))
            .and_where(Expr::col("ends_at").gt(cast(Some(first), "timestamptz")))
            .limit(50001),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn terms(db: &mut PgConnection) -> Result<PgRow> {
    let mut q = pricing();
    columns(&mut q, &["customer", "training_creation_preset"]);
    let restricted = Query::select()
        .expr(Expr::val(true))
        .from(("private", "allocation_restrictions"))
        .take();
    let (s, a) = statement(
        q.columns([
            "status",
            "lifecycle_version",
            "terms",
            "gross_currency",
            "invited",
            "member",
            "source",
            "rejected",
        ])
        .expr_as(Expr::exists(restricted), "blocked")
        .from(("private", "allocation_terms")),
    );
    sqlx::query_with(s, a).fetch_one(db).await
}
pub(super) async fn publication(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let mut q = pricing();
    columns(&mut q, &["status", "created_by", "organisation_id"]);
    let grants = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq(Expr::Constant("finance.gross.read".into())))
        .take();
    let (s, a) = statement(
        q.expr_as(Expr::col("urgent_reopened_at").is_not_null(), "urgent")
            .expr_as(Expr::exists(grants), "gross")
            .from(("private", "publication_jobs"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn people(
    db: &mut PgConnection,
    key: &str,
    org: Option<&str>,
    search: String,
    selected: Option<&[String]>,
    limit: u64,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    columns(
        &mut q,
        &[
            "id",
            "percent",
            "daily_rate",
            "teaching_start",
            "teaching_end",
        ],
    );
    q.columns([
        "display_name",
        "time_zone",
        "senior",
        "mode",
        "currency",
        "cv",
        "exempt",
        "compensation_version",
        "delivery_formats",
        "teaching_days",
        "urgent_cover",
    ])
    .from_as(("private", "publication_people"), "p");
    if let Some(org_id) = org {
        let matching = Query::select()
            .column("lecturer_id")
            .from(("private", "publication_roster"))
            .and_where(Expr::col("lecturer_id").equals(("p", "id")))
            .and_where(Expr::col("organisation_id").eq(uuid(org_id)))
            .take();
        q.expr_as(Expr::exists(matching), "member");
    } else {
        q.expr_as(Expr::val(false), "member");
    }
    for (table, person, label) in [
        ("publication_invited", "lecturer_id", "invited"),
        ("publication_subjects", "user_id", "subject"),
    ] {
        let matching = Query::select()
            .column(person)
            .from(("private", table))
            .and_where(Expr::col(person).equals(("p", "id")))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .take();
        q.expr_as(Expr::exists(matching), label);
    }
    if !search.is_empty() {
        q.and_where(
            Expr::from(
                Func::cust("pg_catalog.strpos")
                    .arg(Func::lower(Expr::col("display_name")))
                    .arg(search),
            )
            .gt(0),
        );
    }
    if let Some(ids) = selected {
        q.and_where(uuid_set("id", ids));
    }
    let (s, a) = statement(
        q.order_by("display_name", Order::Asc)
            .order_by(("p", "id"), Order::Asc)
            .limit(limit),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) struct Ledger<'a> {
    pub claim: &'a str,
    pub job: &'a str,
    pub customer: Option<&'a str>,
    pub lecturer: &'a str,
    pub gross: String,
    pub total: String,
    pub percent: String,
    pub platform: String,
    pub net: String,
    pub net_total: String,
    pub currency: &'a str,
    pub snapshot: Option<String>,
}
impl Ledger<'_> {
    pub(super) async fn save(self, db: &mut PgConnection) -> Result<()> {
        let amount = |v| cast(Some(v), "numeric");
        let (s, a) = statement(
            Query::insert()
                .into_table(("private", "allocate_ledger"))
                .columns([
                    "claim_id",
                    "job_id",
                    "organisation_id",
                    "lecturer_id",
                    "gross_amount",
                    "gross_total_amount",
                    "platform_percent",
                    "platform_total_amount",
                    "lecturer_net_amount",
                    "lecturer_net_total_amount",
                    "currency",
                    "training_snapshot",
                ])
                .values_panic([
                    uuid(self.claim),
                    uuid(self.job),
                    cast(self.customer.map(str::to_owned), "uuid"),
                    uuid(self.lecturer),
                    amount(self.gross),
                    amount(self.total),
                    amount(self.percent),
                    amount(self.platform),
                    amount(self.net),
                    amount(self.net_total),
                    Expr::val(self.currency.to_owned()),
                    cast(self.snapshot, "jsonb"),
                ]),
        );
        sqlx::query_with(s, a).execute(db).await?;
        Ok(())
    }
}
pub(super) async fn assign(db: &mut PgConnection, room: &str, active: bool) -> Result<bool> {
    let mut q = Query::update();
    q.table(("private", "allocate_origins"))
        .value("assignment", true);
    if !active {
        q.value("manual", false).value("unknown", false);
    }
    let (s, a) = statement(q.and_where(Expr::col("room_id").eq(uuid(room))));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() > 0)
}
pub(super) async fn sessions(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    columns(&mut q, &["id", "starts_at", "ends_at", "course_session_id"]);
    let (s, a) = statement(
        q.from_as(("private", "correction_sessions"), "s")
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(50001),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn active(db: &mut PgConnection, who: &str) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "correct_people"))
            .and_where(Expr::col("id").eq(uuid(who)))
            .and_where(Expr::col("active"))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn contacts(db: &mut PgConnection, key: &str, org: &str) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for (t, c) in [("c", "id"), ("c", "default_id"), ("w", "contact_id")] {
        q.expr_as(Expr::col((t, c)).cast_as("text"), c);
    }
    let (s, a) = statement(
        q.columns([
            ("c", "name"),
            ("c", "email"),
            ("c", "phone"),
            ("c", "configured"),
        ])
        .from_as(("private", "dispatch_contacts"), "c")
        .join_as(
            JoinType::LeftJoin,
            ("private", "dispatch_course_contact"),
            "w",
            Expr::col(("w", "id")).eq(uuid(key)),
        )
        .and_where(Expr::col(("c", "organisation_id")).eq(uuid(org)))
        .order_by(("c", "created_at"), Order::Desc)
        .order_by(("c", "id"), Order::Desc)
        .limit(50001),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn class(db: &mut PgConnection, id: &str, org: &str) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["name", "meeting_url"])
            .from(("private", "dispatch_write_classes"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .lock(LockType::Share),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn dependencies(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let history = Query::select()
        .column("job_id")
        .from(("private", "dispatch_bookings"))
        .and_where(Expr::col("job_id").equals(("d", "id")))
        .take();
    let (s, a) = statement(
        Query::select()
            .column(("d", Asterisk))
            .column(("p", "commissioned"))
            .expr_as(Expr::exists(history), "history")
            .from_as(("private", "dispatch_dependencies"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_prices"),
                "p",
                Expr::col(("p", "id")).equals(("d", "id")),
            )
            .and_where(Expr::col(("d", "id")).eq(uuid(key))),
    );
    sqlx::query_with(s, a).fetch_one(db).await
}
