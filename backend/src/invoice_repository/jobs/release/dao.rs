//! Release projections preserve per-status limits and the original lock order.
//! Eligibility, consent and temporal decisions are made by Rust callers.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement, UnionType};
use sqlx::{IntoArguments, PgConnection, Result, postgres::PgRow};

fn pending() -> Expr {
    Expr::Constant("pending".into())
}
fn actor() -> Expr {
    Func::cust("auth.uid").into()
}

fn item_range(job: Option<&str>, open: bool) -> SelectStatement {
    let mut q = Query::select();
    for column in [
        "id",
        "claim_id",
        "job_id",
        "lecturer_id",
        "created_at",
        "resolved_at",
    ] {
        q.expr_as(text(column), column);
    }
    q.columns([
        "title",
        "display_name",
        "status",
        "reason",
        "review_reason",
        "claim_status",
        "invoiced",
        "own",
        "emergency",
    ])
    .from_as(("private", "release_items_v2"), "w")
    .and_where(if open {
        Expr::col("status").eq(pending())
    } else {
        Expr::col("status").ne(pending())
    });
    if let Some(id) = job {
        q.and_where(Expr::col("job_id").eq(uuid(id)));
    }
    q.order_by(("w", "created_at"), Order::Desc)
        .order_by(("w", "id"), Order::Asc)
        .limit(200);
    // Scope ordering and limit to this branch, including the first arm.
    Query::select()
        .column(sea_query::Asterisk)
        .from_subquery(q, "items")
        .to_owned()
}

pub(super) async fn items(db: &mut PgConnection, job: Option<&str>) -> Result<Vec<PgRow>> {
    let (sql, args) =
        statement(item_range(job, true).union(UnionType::All, item_range(job, false)));
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn claims(db: &mut PgConnection, job: Option<&str>) -> Result<Vec<PgRow>> {
    let mut requests = Query::select();
    requests
        .column("claim_id")
        .from_as(("private", "release_items_v2"), "w")
        .and_where(Expr::col(("w", "claim_id")).equals(("c", "id")))
        .and_where(Expr::col(("w", "status")).eq(pending()));
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["emergency", "invoiced"])
        .expr_as(Expr::exists(requests), "pending")
        .from_as(("private", "release_claims_v2"), "c")
        .and_where(Expr::col("own"))
        .and_where(Expr::col("status").eq(Expr::Constant("confirmed".into())));
    if let Some(id) = job {
        q.and_where(Expr::col("job_id").eq(uuid(id)));
    }
    let (sql, args) = statement(q.limit(50001));
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn retired(db: &mut PgConnection) -> Result<Option<String>> {
    let mut allowed = Query::select();
    allowed
        .column("allowed")
        .from(("private", "release_retired"));
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "release_target"))
            .and_where(Expr::from(allowed)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) enum Receipt {
    Withdrawal,
    Replacement,
}
pub(super) async fn replay(
    db: &mut PgConnection,
    source: Receipt,
    request: &str,
) -> Result<Option<(String, String, String)>> {
    let (commands, items, key) = match source {
        Receipt::Withdrawal => (
            "release_write_commands",
            "release_items_v2",
            "withdrawal_id",
        ),
        Receipt::Replacement => ("release_write_actions", "release_claims_v2", "result"),
    };
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("w", "payload")).cast_as("text"))
            .expr(Expr::col(("i", "id")).cast_as("text"))
            .column(("i", "status"))
            .from_as(("private", commands), "w")
            .join_as(
                JoinType::InnerJoin,
                ("private", items),
                "i",
                Expr::col(("i", "id")).equals(("w", key)),
            )
            .and_where(Expr::col(("w", "request_id")).eq(uuid(request))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn managers(db: &mut PgConnection) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "release_managers"))
            .and_where(Expr::col("id").ne(actor()))
            .limit(50001),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) async fn pending_item(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("reason")
            .from(("private", "release_write_items"))
            .and_where(Expr::col("status").eq(pending()))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn review_claim(db: &mut PgConnection, item: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("claim_id"))
            .from(("private", "release_items_v2"))
            .and_where(Expr::col("id").eq(uuid(item)))
            .and_where(Expr::col("own").not()),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn reopen_notices(
    db: &mut PgConnection,
    job: &str,
    users: &[String],
    now: String,
) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "release_write_notices"))
            .value("read_at", Expr::Constant(None::<String>.into()))
            .value(
                "created_at",
                Expr::val(now).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("kind").eq(Expr::Constant("job_reopened".into())))
            .and_where(Expr::col("resource_id").eq(uuid(job)))
            .and_where(uuid_set("user_id", users))
            .and_where(Expr::col("created_at").lt(Expr::from(Func::cust("transaction_timestamp")))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) enum Rooms {
    Lecturer,
    Participant,
}
pub(super) async fn rooms(
    db: &mut PgConnection,
    rooms: Rooms,
) -> Result<Vec<(String, Option<String>)>> {
    let kind = match rooms {
        Rooms::Lecturer => "lecturer_course",
        Rooms::Participant => "participant_course",
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("owner_id"))
            .from(("private", "release_write_rooms"))
            .and_where(Expr::col("kind").eq(Expr::Constant(kind.into())))
            .order_by("id", Order::Asc)
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn active_member(db: &mut PgConnection, room: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("room_id")
            .from(("private", "release_write_members"))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("removed_at").is_null())
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn successor(db: &mut PgConnection, room: &str) -> super::Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("lecturer_id"), "lecturer_id")
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("id"), "id")
            .from(("private", "release_successors"))
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    crate::invoice_repository::ordered_rows::successor(
        db,
        sqlx::query_with(sql, args.into_arguments()),
    )
    .await
}
fn session_range(source: &'static str, column: &'static str, key: &str) -> SelectStatement {
    Query::select()
        .expr(text("starts_at"))
        .expr(text("ends_at"))
        .from_as(("private", source), "s")
        .and_where(Expr::col(column).eq(uuid(key)))
        .order_by(("s", "starts_at"), Order::Asc)
        .order_by(("s", "ends_at"), Order::Asc)
        .limit(50001)
        .to_owned()
}
pub(super) async fn actual(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<(String, String, bool)>> {
    let (sql, args) = statement(
        session_range("handover_sessions", "id", key).expr(Expr::col("released_at").is_not_null()),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn expected(db: &mut PgConnection, key: &str) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(&session_range("publication_slots", "job_id", key));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn approval(
    db: &mut PgConnection,
    job: &str,
) -> Result<Option<(bool, bool, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .column(("b", "provisional"))
            .column(("b", "authorized_publication"))
            .expr(Expr::col(("j", "claim_deadline")).cast_as("text"))
            .from_as(("private", "handover_blocks"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("private", "publication_jobs"),
                "j",
                Expr::col(("j", "id")).equals(("b", "job_id")),
            )
            .and_where(Expr::col(("b", "job_id")).eq(uuid(job))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn open_offers(db: &mut PgConnection) -> Result<Vec<(String, i32)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("version")
            .from(("private", "handoff_close_market"))
            .and_where(Expr::col("status").eq(Expr::Constant("open".into())))
            .order_by("id", Order::Asc)
            .limit(50001)
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn directed(
    db: &mut PgConnection,
    substitution: &str,
    claim: &str,
    replacement: &str,
) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("o", "status")).cast_as("text"))
            .expr(Expr::col(("r", "status")).cast_as("text"))
            .from_as(("private", "handoff_write_offers"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "release_target"),
                "t",
                Expr::col(("t", "id"))
                    .equals(("s", "original_claim_id"))
                    .and(Expr::col(("t", "job_id")).equals(("s", "job_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "handoff_write_claims"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("t", "id"))
                    .and(Expr::col(("o", "job_id")).equals(("t", "job_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "handoff_write_claims"),
                "r",
                Expr::col(("r", "id"))
                    .eq(uuid(replacement))
                    .and(Expr::col(("r", "job_id")).equals(("t", "job_id")))
                    .and(Expr::col(("r", "lecturer_id")).equals(("s", "target_user_id"))),
            )
            .and_where(Expr::col(("s", "id")).eq(uuid(substitution)))
            .and_where(Expr::col(("s", "original_claim_id")).eq(uuid(claim)))
            .and_where(Expr::col(("s", "status")).eq(Expr::Constant("accepting".into())))
            .and_where(Expr::col(("s", "target_user_id")).eq(actor())),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn future(db: &mut PgConnection) -> super::Result<jiff::Timestamp> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("starts_at"), "starts_at")
            .from(("private", "decision_sessions")),
    );
    crate::invoice_repository::period::future_session_start(
        db,
        sqlx::query_with(sql, args.into_arguments()),
    )
    .await
}
pub(super) async fn reject(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "decision_write_items"))
            .value("decision", Expr::Constant("rejected".into()))
            .and_where(Expr::col("decision").eq(Expr::Constant("review_required".into()))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn sick_offer(
    db: &mut PgConnection,
    job: &str,
    amounts: [String; 6],
) -> Result<u64> {
    let mut source = Query::select();
    source.expr(uuid(job)).column("organisation_id");
    for value in amounts {
        source.expr(Expr::val(value).cast_as("text").cast_as("numeric"));
    }
    source
        .columns([
            "currency",
            "pricing_mode",
            "regular_percent",
            "senior_percent",
            "policy_version",
        ])
        .from(("private", "sick_pricing"));
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "sick_offer"))
            .columns([
                "job_id",
                "organisation_id",
                "gross_amount",
                "gross_total_amount",
                "platform_percent",
                "platform_total_amount",
                "lecturer_net_amount",
                "lecturer_net_total_amount",
                "currency",
                "pricing_mode",
                "regular_percent",
                "senior_percent",
                "policy_version",
            ])
            .select_from(source)
            .expect("thirteen sick offer columns"),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

#[test]
fn status_pages_keep_separate_bounds_and_bind_both_filters() {
    fn page(job: Option<&str>) -> (String, usize) {
        let (sql, args) =
            statement(item_range(job, true).union(UnionType::All, item_range(job, false)));
        (sql.0, args.0.0.len())
    }
    let (all, defaults) = page(None);
    let id = "exact-requested-job";
    let (one, scoped) = page(Some(id));
    for query in [&all, &one] {
        assert_eq!(query.matches(" LIMIT ").count(), 2);
        assert_eq!(query.matches("ORDER BY").count(), 2);
        assert_eq!(query.matches("UNION ALL").count(), 1);
    }
    assert!(!one.contains(id));
    assert_eq!(scoped, defaults + 2);
}
