//! Schedule and directed handover commands. Each journal projection and
//! corresponding reader signature is derived from the same bound builder.
use super::activity_dao::{Mutation, New, actor, cast, changed, created, stamp, val};
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::uuid,
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, UpdateStatement};
use std::sync::LazyLock;
fn revise(write: UpdateStatement, table: &'static str, view: &'static str) -> Mutation {
    revise_as(write, table, view, Expr::Constant(1.into()))
}
pub(super) fn revise_as(
    write: UpdateStatement,
    table: &'static str,
    view: &'static str,
    result: Expr,
) -> Mutation {
    revise_key(write, table, view, result, "id")
}
pub(super) fn revise_key(
    mut write: UpdateStatement,
    table: &'static str,
    view: &'static str,
    result: Expr,
    key: &'static str,
) -> Mutation {
    write.returning_all();
    let fields = |alias: &'static str| {
        Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col(alias)))
            .sub(Expr::Constant("updated_at".into()).cast_as("text"))
            .sub(Expr::Constant("last_seen_at".into()).cast_as("text"))
    };
    let mut event = business(table, "updated", Expr::col(("c", key)));
    event
        .join_as(
            JoinType::LeftJoin,
            ("private", view),
            "previous",
            Expr::col(("c", key)).equals(("previous", key)),
        )
        .and_where(
            Expr::col(("previous", key))
                .is_null()
                .or(fields("c").ne(fields("previous"))),
        );
    Mutation(business_write(
        write,
        event,
        Some(Query::select().expr(result).take()),
    ))
}
pub(super) fn shift(course: bool, key: &str, start: &str, end: &str) -> Mutation {
    let (table, view, field) = if course {
        ("course_sessions", "replan_courses", "id")
    } else {
        ("job_sessions", "replan_offers", "course_session_id")
    };
    revise(
        Query::update()
            .table(("private", view))
            .value("starts_at", stamp(start))
            .value("ends_at", stamp(end))
            .and_where(Expr::col(field).eq(uuid(key)))
            .take(),
        table,
        view,
    )
}
pub(super) fn relocate(run: &str, location: &str) -> Mutation {
    revise(
        Query::update()
            .table(("private", "replan_runs"))
            .value("venue", val(location))
            .and_where(Expr::col("id").eq(uuid(run)))
            .take(),
        "course_runs",
        "replan_runs",
    )
}
pub(super) fn reserve(key: &str, hash: String) -> Mutation {
    revise(
        Query::update()
            .table(("private", "consent_requests"))
            .value("shared_schedule_group_id", Expr::col("id"))
            .value("shared_schedule_offer_hash", hash)
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("shared_schedule_group_id").is_null())
            .take(),
        "assignment_change_requests",
        "consent_requests",
    )
}
#[derive(Default)]
pub(super) struct Proposal<'a> {
    pub claim: &'a str,
    pub teacher: &'a str,
    pub reason: &'a str,
    pub encoded: &'a str,
    pub proposed: String,
    pub digest: String,
    pub patch: String,
    pub org: &'a str,
    pub price: String,
}
impl Proposal<'_> {
    pub(super) fn create(self) -> New {
        created(
            Query::insert()
                .into_table(("private", "proposal_submitted"))
                .columns([
                    "claim_id",
                    "requester_id",
                    "lecturer_id",
                    "reason",
                    "status",
                    "original",
                    "proposed",
                    "source_hash",
                    "requested_by_customer",
                    "company_review_patch",
                    "company_review_organisation_id",
                    "company_review_price",
                ])
                .values_panic([
                    uuid(self.claim),
                    actor(),
                    uuid(self.teacher),
                    val(self.reason),
                    Expr::Constant("submitted".into()),
                    cast(Some(self.encoded), "jsonb"),
                    cast(Some(&self.proposed), "jsonb"),
                    Expr::val(self.digest),
                    Expr::val(true),
                    cast(Some(&self.patch), "jsonb"),
                    uuid(self.org),
                    cast(Some(&self.price), "jsonb"),
                ])
                .take(),
            "assignment_change_requests",
        )
    }
}
pub(super) fn review(
    key: &str,
    approver: Option<&str>,
    now: &str,
    version: i32,
    next: i32,
) -> Mutation {
    let approved = approver.map(|_| now);
    revise(
        Query::update()
            .table(("private", "proposal_review"))
            .value(
                "status",
                val(if approver.is_some() {
                    "applied"
                } else {
                    "rejected"
                }),
            )
            .value("manager_approved_by", cast(approver, "uuid"))
            .value("manager_approved_at", cast(approved, "timestamptz"))
            .value("applied_at", cast(approved, "timestamptz"))
            .value("updated_at", stamp(now))
            .value("version", next)
            .and_where(Expr::col("version").eq(version))
            .and_where(Expr::col("status").eq(Expr::Constant("submitted".into())))
            .and_where(Expr::col("id").eq(uuid(key)))
            .take(),
        "assignment_change_requests",
        "proposal_review",
    )
}
const HANDOFF: &str = "handoff_write_offers";
const SUBS: &str = "job_substitutions";
fn pending() -> Expr {
    Expr::col("status").eq(Expr::Constant("pending".into()))
}
pub(super) fn resolve(key: &str, status: Option<&str>, now: &str) -> Mutation {
    let mut write = Query::update();
    write
        .table(("private", HANDOFF))
        .value("resolved_at", stamp(now))
        .and_where(Expr::col("id").eq(uuid(key)));
    if let Some(state) = status {
        write.value("status", val(state)).and_where(pending());
    } else {
        write.value("status", Expr::Constant("expired".into()));
    }
    revise(write, SUBS, HANDOFF)
}
pub(super) fn accepting(key: &str, now: &str) -> Mutation {
    changed(
        Query::update()
            .table(("private", HANDOFF))
            .value("status", Expr::Constant("accepting".into()))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(pending())
            .and_where(Expr::col("expires_at").gt(stamp(now)))
            .returning_col("id")
            .take(),
        SUBS,
        "updated",
    )
}
pub(super) fn accepted(key: &str, claim: &str, req: &str, now: &str) -> Mutation {
    changed(
        Query::update()
            .table(("private", HANDOFF))
            .value("status", Expr::Constant("accepted".into()))
            .value("accepted_claim_id", uuid(claim))
            .value("accept_request_id", uuid(req))
            .value("resolved_at", stamp(now))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("status").eq(Expr::Constant("accepting".into())))
            .returning_col("id")
            .take(),
        SUBS,
        "updated",
    )
}
pub(super) fn expire(claim: &str, now: &str) -> Mutation {
    changed(
        Query::update()
            .table(("private", HANDOFF))
            .value("status", Expr::Constant("expired".into()))
            .value("resolved_at", stamp(now))
            .and_where(Expr::col("original_claim_id").eq(uuid(claim)))
            .and_where(pending())
            .and_where(Expr::col("expires_at").lte(stamp(now)))
            .returning_col("id")
            .take(),
        SUBS,
        "updated",
    )
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 11]> = LazyLock::new(|| {
    [
        shift(true, "", "", "").0,
        shift(false, "", "", "").0,
        relocate("", "").0,
        reserve("", String::new()).0,
        Proposal::default().create().0,
        review("", None, "", 0, 1).0,
        resolve("", Some(""), "").0,
        resolve("", None, "").0,
        accepting("", "").0,
        accepted("", "", "", "").0,
        expire("", "").0,
    ]
    .map(wire)
});
static QUERIES: LazyLock<[&str; 11]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
pub fn job_decision_hooks() -> &'static [Hook] {
    static LIST: LazyLock<[Hook; 5]> = LazyLock::new(|| {
        [
            ("public.course_sessions", "id", "all", &QUERIES[..1]),
            ("public.job_sessions", "id", "all", &QUERIES[1..2]),
            ("public.course_runs", "id", "all", &QUERIES[2..3]),
            (
                "private.assignment_change_requests",
                "id",
                "all",
                &QUERIES[3..6],
            ),
            ("private.job_substitutions", "id", "all", &QUERIES[6..]),
        ]
    });
    &*LIST
}
pub fn job_decision_signatures() -> (&'static str, &'static str) {
    (QUERIES[0], QUERIES[9])
}
#[test]
fn guarded_projections_are_independent_of_values() {
    assert_eq!(
        job_decision_hooks()
            .iter()
            .flat_map(|h| h.3)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        11
    );
    let (shifted, directed) = job_decision_signatures();
    assert_eq!(shifted, wire(shift(true, "session", "start", "end").0));
    assert_eq!(
        directed,
        wire(accepted("offer", "claim", "request", "now").0)
    );
    assert_eq!(
        QUERIES[5],
        wire(review("id", Some("actor"), "stamp", 4, 5).0)
    );
}
