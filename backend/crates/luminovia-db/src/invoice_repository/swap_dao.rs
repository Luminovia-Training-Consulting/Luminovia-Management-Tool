//! Replacement marketplace. Journal and writer share one projection per transition.
use super::{
    ReadError,
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid, uuid_set},
};
use sea_query::{Expr, ExprTrait, LockType, Order, Query, UnionType, WithQuery};
use sqlx::{PgConnection, postgres::PgRow};
use std::sync::LazyLock;
type Result<T> = std::result::Result<T, ReadError>;

pub(super) async fn assignments(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("job_id"))
            .columns(["title", "display_name", "own"])
            .from(("private", "swap_assignments_v2"))
            .order_by("title", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn identity(db: &mut PgConnection) -> Result<PgRow> {
    let (s, a) = statement(
        Query::select()
            .columns(["senior", "mode"])
            .expr(text("percent"))
            .expr(text("daily_rate"))
            .columns(["currency", "compensation_version"])
            .from(("private", "discovery_identity")),
    );
    Ok(sqlx::query_with(s, a).fetch_one(db).await?)
}
const FLAGS: [&str; 12] = [
    "status",
    "assignment",
    "job_status",
    "lifecycle_version",
    "job_version",
    "teacher",
    "unblocked",
    "invited",
    "invoiced",
    "assigned",
    "emergency",
    "rejected",
];
pub(super) async fn page(
    db: &mut PgConnection,
    cursor: Option<&(String, String)>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.columns(FLAGS).columns([
        "title",
        "involved",
        "manager",
        "urgent",
        "version",
        "mode",
        "reason",
        "own",
        "time_zone",
        "terms",
        "terms_version",
        "rate_unit",
        "delivery_type",
        "currency",
        "pricing_mode",
    ]);
    for field in [
        "id",
        "created_at",
        "job_id",
        "amount",
        "total_amount",
        "gross_amount",
        "gross_total_amount",
        "platform_percent_override",
        "platform_share_fixed_total",
        "platform_share_per_teaching_day",
        "regular_percent",
        "senior_percent",
        "training_components",
    ] {
        q.expr_as(text(field), field);
    }
    q.expr_as(Expr::col("capacity").cast_as("int"), "capacity")
        .from(("private", "swap_board"));
    if let Some((before, after)) = cursor {
        let boundary = Expr::val(before.clone())
            .cast_as("text")
            .cast_as("timestamptz");
        q.and_where(
            Expr::col("created_at")
                .lt(boundary.clone())
                .or(Expr::col("created_at")
                    .eq(boundary)
                    .and(Expr::col("id").gt(uuid(after)))),
        );
    }
    let (s, a) = statement(
        q.order_by(("swap_board", "created_at"), Order::Desc)
            .order_by(("swap_board", "id"), Order::Asc)
            .limit(200),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn times(db: &mut PgConnection, ids: &[&String]) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("offer_id"))
            .expr(text("id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .columns(["mode", "overrides_enabled", "override_mode"])
            .from(("private", "swap_times"))
            .and_where(uuid_set("offer_id", ids))
            .limit(50001),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "swap_write_people"))
            .and_where(Expr::col("active"))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn teacher(db: &mut PgConnection) -> Result<Option<bool>> {
    let (s, a) = statement(
        Query::select()
            .column("teacher")
            .from(("private", "market_actor")),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn receipt(db: &mut PgConnection, key: &str) -> Result<Option<(String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("payload"))
            .expr(text("result"))
            .from(("private", "swap_write_receipts"))
            .and_where(Expr::col("request_id").eq(uuid(key))),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn record(
    db: &mut PgConnection,
    key: &str,
    payload: String,
    result: String,
) -> Result<()> {
    let json = |v: String| Expr::val(v).cast_as("text").cast_as("jsonb");
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "swap_write_receipts"))
            .columns(["actor_id", "request_id", "payload", "result"])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                uuid(key),
                json(payload),
                json(result),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn target(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .expr(text("job_id"))
            .from(("private", "release_target")),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn blocked(db: &mut PgConnection, claim: &str) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "release_claims_v2"))
            .and_where(Expr::col("id").eq(uuid(claim)))
            .and_where(Expr::col("emergency"))
            .union(
                UnionType::All,
                Query::select()
                    .column("id")
                    .from(("private", "swap_write_offers"))
                    .and_where(Expr::col("original_claim_id").eq(uuid(claim)))
                    .and_where(Expr::col("status").eq("open"))
                    .take(),
            ),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn lock(db: &mut PgConnection, key: &str) -> Result<Option<(String, i32)>> {
    let (s, a) = statement(
        Query::select()
            .columns(["status", "version"])
            .from(("private", "swap_write_offers"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn can_manage(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "swap_parties"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("can_manage")),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn state(db: &mut PgConnection, key: &str) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::select()
            .column("status")
            .from(("private", "swap_write_own"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn parties(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(String, String, String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("job_id"))
            .expr(text("original_claim_id"))
            .expr(text("requested_by"))
            .expr(text("lecturer_id"))
            .from(("private", "swap_parties"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn proposer(db: &mut PgConnection, key: &str) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("proposer_can_manage")
            .from(("private", "swap_parties"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}
pub(super) async fn offer(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .columns(FLAGS)
            .from(("private", "swap_board"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
fn create_query(
    claim: &str,
    reason: &str,
    mode: &str,
    invited: Vec<String>,
    urgent: bool,
    version: i32,
) -> WithQuery {
    let mut q = Query::insert();
    q.into_table(("private", "swap_write_new"))
        .columns([
            "original_claim_id",
            "requested_by",
            "reason",
            "mode",
            "invited_user_ids",
            "emergency",
            "job_version",
        ])
        .values_panic([
            uuid(claim),
            crate::invoice_repository::builder::auth_uid(),
            Expr::val(reason.to_owned()),
            Expr::val(mode.to_owned()),
            Expr::val(invited).cast_as("text[]").cast_as("uuid[]"),
            Expr::val(urgent),
            Expr::val(version),
        ])
        .returning(Query::returning().columns(["id"]));
    business_write(
        q,
        business("replacement_offers", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}
pub(super) async fn create(
    db: &mut PgConnection,
    claim: &str,
    reason: &str,
    mode: &str,
    invited: Vec<String>,
    urgent: bool,
    version: i32,
) -> Result<String> {
    let (s, a) = statement(&create_query(claim, reason, mode, invited, urgent, version));
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}
fn close_query(
    key: &str,
    version: i32,
    next: i32,
    replacement: Option<(&str, String)>,
) -> WithQuery {
    let mut q = Query::update();
    q.table(("private", "swap_write_offers"))
        .value("version", next);
    if let Some((claim, at)) = replacement {
        q.value("status", "completed")
            .value("replacement_claim_id", uuid(claim))
            .value(
                "completed_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            );
    } else {
        q.value("status", "cancelled");
    }
    q.and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("status").eq("open"))
        .and_where(Expr::col("version").eq(version))
        .returning(Query::returning().columns(["id"]));
    business_write(
        q,
        business("replacement_offers", "updated", Expr::col(("c", "id"))),
        None,
    )
}
pub(super) async fn close(
    db: &mut PgConnection,
    key: &str,
    version: i32,
    replacement: Option<(&str, String)>,
) -> Result<u64> {
    let next = version.checked_add(1).ok_or(ReadError::Conflict)?;
    let (s, a) = statement(&close_query(key, version, next, replacement));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
    [
        create_query("", "", "", vec![], false, 0),
        close_query("", 0, 1, None),
        close_query("", 0, 1, Some(("", String::new()))),
    ]
    .map(wire)
});
static QUERIES: LazyLock<[&str; 3]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
pub fn swap_hooks() -> &'static [Hook] {
    static LIST: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("private.replacement_offers", "id", "all", &*QUERIES)]);
    &*LIST
}
#[test]
fn signed_offers_bind_values_and_separate_transitions() {
    let q = swap_hooks()[0].3;
    assert_eq!(
        q[0],
        wire(create_query(
            "claim",
            "private reason",
            "selected",
            vec!["user".into()],
            true,
            8
        ))
    );
    assert_eq!(q[1], wire(close_query("key", 8, 9, None)));
    assert_eq!(
        q[2],
        wire(close_query("key", 8, 9, Some(("claim", "time".into()))))
    );
    assert_ne!(q[1], q[2]);
    assert!(!q[0].contains("private reason"));
}
