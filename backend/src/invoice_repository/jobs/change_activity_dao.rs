//! Typed projections shared with the activity and schedule installers.
use super::activity_dao::{Mutation, New, actor, cast, changed, created, stamp, val};
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid, uuid_set},
};
use sea_query::{Expr, ExprTrait, Func, Query, WithQuery};
use sqlx::{PgConnection, Result};
use std::sync::LazyLock;
pub(super) fn clear(job: &str) -> Mutation {
    changed(
        Query::delete()
            .from_table(("private", "replan_offers"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .returning_col("id")
            .take(),
        "job_sessions",
        "deleted",
    )
}
pub(super) fn replace(job: &str, starts: Vec<String>, ends: Vec<String>) -> Mutation {
    // PostgreSQL expands both set-returning functions in lockstep.
    let unpack = |values: Vec<String>| {
        Expr::from(Func::cust("unnest").arg(Expr::val(values).cast_as("text[]")))
            .cast_as("timestamptz")
    };
    let rows = Query::select()
        .expr(uuid(job))
        .expr(unpack(starts))
        .expr(unpack(ends))
        .take();
    changed(
        Query::insert()
            .into_table(("private", "replan_offers"))
            .columns(["job_id", "starts_at", "ends_at"])
            .select_from(rows)
            .expect("fixed offer projection")
            .returning_col("id")
            .take(),
        "job_sessions",
        "created",
    )
}
pub(super) fn remove_offers(ids: &[&str]) -> Mutation {
    changed(
        Query::delete()
            .from_table(("private", "replan_offers"))
            .and_where(uuid_set("course_session_id", ids))
            .returning_col("id")
            .take(),
        "job_sessions",
        "deleted",
    )
}
pub(super) fn remove_courses(ids: &[&str]) -> Mutation {
    changed(
        Query::delete()
            .from_table(("private", "replan_courses"))
            .and_where(uuid_set("id", ids))
            .returning_col("id")
            .take(),
        "course_sessions",
        "deleted",
    )
}
pub(super) fn course(run: &str, start: &str, end: &str) -> New {
    created(
        Query::insert()
            .into_table(("private", "replan_courses"))
            .columns(["course_run_id", "starts_at", "ends_at"])
            .values_panic([uuid(run), stamp(start), stamp(end)])
            .take(),
        "course_sessions",
    )
}
pub(super) fn offers(id: &str, start: &str, end: &str) -> Mutation {
    let rows = Query::select()
        .column("id")
        .expr(uuid(id))
        .expr(stamp(start))
        .expr(stamp(end))
        .from(("private", "replan_jobs"))
        .take();
    changed(
        Query::insert()
            .into_table(("private", "replan_offers"))
            .columns(["job_id", "course_session_id", "starts_at", "ends_at"])
            .select_from(rows)
            .expect("fixed shared offer projection")
            .returning_col("id")
            .take(),
        "job_sessions",
        "created",
    )
}
#[derive(Default)]
pub(super) struct Amendment<'a> {
    pub claim: &'a str,
    pub change: &'a str,
    pub version: i32,
    pub original: String,
    pub proposed: String,
    pub manager: &'a str,
    pub teacher: &'a str,
    pub direct: bool,
}
impl Amendment<'_> {
    pub(super) fn insert(self) -> New {
        created(
            Query::insert()
                .into_table(("private", "replan_amendments"))
                .columns([
                    "claim_id",
                    "change_id",
                    "version",
                    "original",
                    "accepted",
                    "manager_id",
                    "lecturer_id",
                    "approval_mode",
                ])
                .values_panic([
                    uuid(self.claim),
                    uuid(self.change),
                    Expr::val(self.version),
                    cast(Some(&self.original), "jsonb"),
                    cast(Some(&self.proposed), "jsonb"),
                    uuid(self.manager),
                    uuid(self.teacher),
                    val(if self.direct {
                        "staff_correction"
                    } else {
                        "consented"
                    }),
                ])
                .take(),
            "assignment_amendments",
        )
    }
}
pub(super) fn withdrawal(claim: &str, state: &str, why: &str, resolved: Option<&str>) -> New {
    created(
        Query::insert()
            .into_table(("private", "release_write_items"))
            .columns(["claim_id", "lecturer_id", "status", "reason", "resolved_at"])
            .values_panic([
                uuid(claim),
                actor(),
                val(state),
                val(why),
                cast(resolved, "timestamptz"),
            ])
            .take(),
        "assignment_withdrawals",
    )
}
pub(super) fn review(key: &str, state: &str, why: &str, at: &str) -> Mutation {
    changed(
        Query::update()
            .table(("private", "release_write_items"))
            .value("status", val(state))
            .value("review_reason", val(why))
            .value("reviewed_by", actor())
            .value("resolved_at", stamp(at))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("status").eq(Expr::Constant("pending".into())))
            .and_where(Expr::col("lecturer_id").ne(actor()))
            .returning_col("id")
            .take(),
        "assignment_withdrawals",
        "updated",
    )
}
fn pending(table: &'static str, at: &str) -> sea_query::UpdateStatement {
    Query::update()
        .table(("private", table))
        .value("status", Expr::Constant("superseded".into()))
        .value("resolved_at", stamp(at))
        .and_where(Expr::col("status").eq(Expr::Constant("pending".into())))
        .take()
}
pub(super) fn supersede(at: &str) -> Mutation {
    changed(
        pending("release_write_items", at)
            .returning_col("id")
            .take(),
        "assignment_withdrawals",
        "updated",
    )
}
pub(super) fn silent(at: &str) -> Mutation {
    changed(
        pending("handoff_close_pending", at)
            .returning_col("id")
            .take(),
        "job_substitutions",
        "updated",
    )
}
fn close(at: &str) -> WithQuery {
    let write = pending("handoff_close_pending", at)
        .returning(Query::returning().columns(["id", "target_user_id"]))
        .take();
    business_write(
        write,
        business("job_substitutions", "updated", Expr::col(("c", "id"))),
        Some(
            Query::select()
                .expr(text("id"))
                .expr(text("target_user_id"))
                .take(),
        ),
    )
}
pub(super) async fn recipients(db: &mut PgConnection, at: &str) -> Result<Vec<(String, String)>> {
    let (s, a) = statement(&close(at));
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) fn cancel(id: &str, version: i32, next: i32) -> Mutation {
    changed(
        Query::update()
            .table(("private", "handoff_close_market"))
            .value("status", Expr::Constant("cancelled".into()))
            .value("version", next)
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("version").eq(version))
            .and_where(Expr::col("status").eq(Expr::Constant("open".into())))
            .returning_col("id")
            .take(),
        "replacement_offers",
        "updated",
    )
}
#[derive(Default)]
pub(super) struct Transfer<'a> {
    pub claim: &'a str,
    pub job: &'a str,
    pub target: &'a str,
    pub req: &'a str,
    pub reason: &'a str,
    pub terms: String,
    pub hash: String,
    pub context: String,
    pub until: String,
}
impl Transfer<'_> {
    pub(super) fn insert(self) -> New {
        created(
            Query::insert()
                .into_table(("private", "handoff_write_new"))
                .columns([
                    "original_claim_id",
                    "job_id",
                    "target_user_id",
                    "proposed_by",
                    "request_id",
                    "reason",
                    "quote",
                    "quote_hash",
                    "pricing_context",
                    "expires_at",
                ])
                .values_panic([
                    uuid(self.claim),
                    uuid(self.job),
                    uuid(self.target),
                    actor(),
                    uuid(self.req),
                    val(self.reason),
                    cast(Some(&self.terms), "jsonb"),
                    Expr::val(self.hash),
                    cast(Some(&self.context), "jsonb"),
                    stamp(&self.until),
                ])
                .take(),
            "job_substitutions",
        )
    }
}
#[derive(Default)]
pub(super) struct Sibling<'a> {
    pub claim: &'a str,
    pub teacher: &'a str,
    pub reason: &'a str,
    pub original: &'a str,
    pub proposed: String,
    pub fingerprint: String,
    pub group: &'a str,
}

impl Sibling<'_> {
    pub(super) fn create(self) -> New {
        created(
            Query::insert()
                .into_table(("private", "replan_siblings"))
                .columns([
                    "claim_id",
                    "requester_id",
                    "lecturer_id",
                    "reason",
                    "status",
                    "original",
                    "proposed",
                    "source_hash",
                    "shared_schedule_group_id",
                ])
                .values_panic([
                    uuid(self.claim),
                    actor(),
                    uuid(self.teacher),
                    val(self.reason),
                    Expr::Constant("submitted".into()),
                    cast(Some(self.original), "jsonb"),
                    cast(Some(&self.proposed), "jsonb"),
                    Expr::val(self.fingerprint),
                    uuid(self.group),
                ])
                .take(),
            "assignment_change_requests",
        )
    }
}
#[derive(Default)]
pub(super) struct Draft<'a> {
    pub claim: &'a str,
    pub teacher: &'a str,
    pub reason: &'a str,
    pub encoded: String,
    pub proposed: String,
    pub digest: String,
    pub customer: bool,
    pub coordination: bool,
}
impl Draft<'_> {
    pub(super) fn create(self) -> New {
        created(
            Query::insert()
                .into_table(("private", "amend_requests"))
                .columns([
                    "claim_id",
                    "requester_id",
                    "lecturer_id",
                    "reason",
                    "original",
                    "proposed",
                    "source_hash",
                    "requested_by_customer",
                    "requires_coordination",
                ])
                .values_panic([
                    uuid(self.claim),
                    actor(),
                    uuid(self.teacher),
                    val(self.reason),
                    cast(Some(&self.encoded), "jsonb"),
                    cast(Some(&self.proposed), "jsonb"),
                    Expr::val(self.digest),
                    Expr::val(self.customer),
                    Expr::val(self.coordination),
                ])
                .take(),
            "assignment_change_requests",
        )
    }
}
pub(super) fn revise(
    key: &str,
    reason: &str,
    proposed: String,
    coordination: bool,
    version: i32,
    next: i32,
    at: &str,
) -> Mutation {
    changed(
        Query::update()
            .table(("private", "amend_requests"))
            .value("reason", val(reason))
            .value("proposed", cast(Some(&proposed), "jsonb"))
            .value("requires_coordination", coordination)
            .value("version", next)
            .value("updated_at", stamp(at))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(version))
            .returning_col("id")
            .take(),
        "assignment_change_requests",
        "updated",
    )
}
#[derive(Default)]
pub(super) struct Consent<'a> {
    pub key: &'a str,
    pub status: &'a str,
    pub next: i32,
    pub now: &'a str,
    pub manager: Option<&'a str>,
    pub manager_at: Option<&'a str>,
    pub teacher_at: Option<&'a str>,
    pub version: i32,
}
impl Consent<'_> {
    pub(super) fn update(self) -> Mutation {
        changed(
            Query::update()
                .table(("private", "consent_requests"))
                .value("status", val(self.status))
                .value("version", self.next)
                .value("updated_at", stamp(self.now))
                .value("manager_approved_by", cast(self.manager, "uuid"))
                .value("manager_approved_at", cast(self.manager_at, "timestamptz"))
                .value("lecturer_approved_at", cast(self.teacher_at, "timestamptz"))
                .value(
                    "applied_at",
                    cast(
                        (self.status == "applied").then_some(self.now),
                        "timestamptz",
                    ),
                )
                .and_where(Expr::col("id").eq(uuid(self.key)))
                .and_where(Expr::col("version").eq(self.version))
                .returning_col("id")
                .take(),
            "assignment_change_requests",
            "updated",
        )
    }
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 18]> = LazyLock::new(|| {
    [
        clear("").0,
        replace("", vec![], vec![]).0,
        remove_offers(&[]).0,
        offers("", "", "").0,
        remove_courses(&[]).0,
        course("", "", "").0,
        Amendment::default().insert().0,
        withdrawal("", "", "", None).0,
        review("", "", "", "").0,
        supersede("").0,
        silent("").0,
        close(""),
        Transfer::default().insert().0,
        cancel("", 0, 0).0,
        Sibling::default().create().0,
        Draft::default().create().0,
        revise("", "", String::new(), false, 0, 1, "").0,
        Consent::default().update().0,
    ]
    .map(wire)
});
static QUERIES: LazyLock<[&str; 18]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
pub fn job_change_hooks() -> &'static [Hook] {
    static LIST: LazyLock<[Hook; 7]> = LazyLock::new(|| {
        [
            ("public.job_sessions", "id", "all", &QUERIES[..4]),
            ("public.course_sessions", "id", "all", &QUERIES[4..6]),
            ("private.assignment_amendments", "id", "all", &QUERIES[6..7]),
            (
                "private.assignment_withdrawals",
                "id",
                "all",
                &QUERIES[7..10],
            ),
            ("private.job_substitutions", "id", "all", &QUERIES[10..13]),
            ("private.replacement_offers", "id", "all", &QUERIES[13..14]),
            (
                "private.assignment_change_requests",
                "id",
                "all",
                &QUERIES[14..],
            ),
        ]
    });
    &*LIST
}
pub fn replanned_course_signatures() -> (&'static str, &'static str) {
    (QUERIES[4], QUERIES[5])
}
#[test]
fn command_shapes_are_stable() {
    assert_eq!(
        job_change_hooks()
            .iter()
            .flat_map(|h| h.3)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        18
    );
    assert_eq!(
        QUERIES[1],
        wire(replace("job", vec!["start".into()], vec!["end".into()]).0)
    );
    assert_eq!(QUERIES[4], wire(remove_courses(&["a", "b"]).0));
    assert_eq!(QUERIES[5], wire(course("run", "start", "end").0));
    assert_eq!(
        QUERIES[7],
        wire(withdrawal("claim", "status", "reason", Some("now")).0)
    );
}
