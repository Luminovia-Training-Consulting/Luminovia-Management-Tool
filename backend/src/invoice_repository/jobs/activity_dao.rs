//! A single typed statement supplies the write, per-row activity and installer
//! digest. Legacy digests stay in the reader during rolling upgrades.
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid, uuid_set},
};
use sea_query::{
    Expr, ExprTrait, Func, InsertStatement, JoinType, Query, SubQueryStatement, WithQuery,
};
use sqlx::{PgConnection, Result};
use std::sync::LazyLock;

pub(super) struct New(pub(super) WithQuery);
pub(super) struct Mutation(pub(super) WithQuery);
impl New {
    pub(super) async fn save(self, db: &mut PgConnection) -> Result<String> {
        let (s, a) = statement(&self.0);
        sqlx::query_scalar_with(s, a).fetch_one(db).await
    }
}
impl Mutation {
    pub(super) async fn apply(self, db: &mut PgConnection) -> Result<u64> {
        let (s, a) = statement(&self.0);
        Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
    }
}
pub(super) fn created(mut write: InsertStatement, kind: &'static str) -> New {
    write.returning_col("id");
    New(business_write(
        write,
        business(kind, "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    ))
}
pub(super) fn changed(
    write: impl Into<SubQueryStatement>,
    kind: &'static str,
    action: &'static str,
) -> Mutation {
    Mutation(business_write(
        write,
        business(kind, action, Expr::col(("c", "id"))),
        None,
    ))
}
pub(super) fn actor() -> Expr {
    Func::cust("auth.uid").into()
}
pub(super) fn cast(s: Option<&str>, ty: &'static str) -> Expr {
    Expr::val(s.map(str::to_owned)).cast_as("text").cast_as(ty)
}
pub(super) fn stamp(s: &str) -> Expr {
    cast(Some(s), "timestamptz")
}
pub(super) fn val(s: &str) -> Expr {
    Expr::val(s.to_owned())
}

#[derive(Default)]
pub(super) struct Change<'a> {
    pub claim: &'a str,
    pub teacher: &'a str,
    pub source: &'a str,
    pub proposal: &'a str,
}
impl Change<'_> {
    pub(super) fn draft(&self, reason: &str, hash: &str, at: &str) -> New {
        created(
            Query::insert()
                .into_table(("private", "correct_changes"))
                .columns([
                    "claim_id",
                    "requester_id",
                    "lecturer_id",
                    "reason",
                    "status",
                    "original",
                    "proposed",
                    "source_hash",
                    "manager_approved_by",
                    "manager_approved_at",
                    "staff_direct",
                ])
                .values_panic([
                    uuid(self.claim),
                    actor(),
                    uuid(self.teacher),
                    val(reason),
                    Expr::Constant("draft".into()),
                    cast(Some(self.source), "jsonb"),
                    cast(Some(self.proposal), "jsonb"),
                    val(hash),
                    actor(),
                    stamp(at),
                    Expr::val(true),
                ])
                .take(),
            "assignment_change_requests",
        )
    }
    pub(super) fn amendment(&self, key: &str, version: i32) -> New {
        created(
            Query::insert()
                .into_table(("private", "correct_amendments"))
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
                    uuid(key),
                    Expr::val(version),
                    cast(Some(self.source), "jsonb"),
                    cast(Some(self.proposal), "jsonb"),
                    actor(),
                    uuid(self.teacher),
                    Expr::Constant("staff_correction".into()),
                ])
                .take(),
            "assignment_amendments",
        )
    }
}
pub(super) fn finish(key: &str, at: &str) -> Mutation {
    changed(
        Query::update()
            .table(("private", "correct_changes"))
            .value("status", Expr::Constant("applied".into()))
            .value("applied_at", stamp(at))
            .value("updated_at", stamp(at))
            .value("version", 2)
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(1))
            .and_where(Expr::col("status").eq(Expr::Constant("draft".into())))
            .returning_col("id")
            .take(),
        "assignment_change_requests",
        "updated",
    )
}
pub(super) fn venue(location: &str) -> Mutation {
    changed(
        Query::update()
            .table(("private", "correct_runs"))
            .value("venue", val(location))
            .and_where(
                Expr::col("venue")
                    .is_null()
                    .or(Expr::col("venue").ne(val(location))),
            )
            .returning_col("id")
            .take(),
        "course_runs",
        "updated",
    )
}
pub(super) fn remove_offer(job: &str, id: &str) -> Mutation {
    changed(
        Query::delete()
            .from_table(("private", "lifecycle_slots"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("id").eq(uuid(id)))
            .returning_col("id")
            .take(),
        "job_sessions",
        "deleted",
    )
}
pub(super) fn remove_course(id: &str) -> Mutation {
    changed(
        Query::delete()
            .from_table(("private", "correct_courses"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .returning_col("id")
            .take(),
        "course_sessions",
        "deleted",
    )
}
pub(super) fn course(run: &str, start: &str, end: &str) -> New {
    created(
        Query::insert()
            .into_table(("private", "correct_courses"))
            .columns(["course_run_id", "starts_at", "ends_at"])
            .values_panic([uuid(run), stamp(start), stamp(end)])
            .take(),
        "course_sessions",
    )
}
const SLOTS: [&str; 4] = ["job_id", "course_session_id", "starts_at", "ends_at"];
pub(super) fn slot(job: &str, course: Option<&str>, start: &str, end: &str) -> Mutation {
    changed(
        Query::insert()
            .into_table(("private", "lifecycle_slots"))
            .columns(SLOTS)
            .values_panic([uuid(job), cast(course, "uuid"), stamp(start), stamp(end)])
            .returning_col("id")
            .take(),
        "job_sessions",
        "created",
    )
}
pub(super) fn unlink(job: &str, ids: &[String]) -> Mutation {
    changed(
        Query::delete()
            .from_table(("private", "lifecycle_slots"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(uuid_set("id", ids))
            .returning_col("id")
            .take(),
        "job_sessions",
        "deleted",
    )
}
pub(super) fn unplan(run: &str, ids: &[String]) -> Mutation {
    changed(
        Query::delete()
            .from_table(("private", "lifecycle_course_slots"))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .and_where(uuid_set("id", ids))
            .returning_col("id")
            .take(),
        "course_sessions",
        "deleted",
    )
}
pub(super) fn copy_slots(source: &str, target: &str, run: &str) -> Mutation {
    let rows = Query::select()
        .expr(uuid(target))
        .column(("s", "id"))
        .column(("t", "starts_at"))
        .column(("t", "ends_at"))
        .from_as(("private", "lifecycle_slots"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lifecycle_course_slots"),
            "s",
            Expr::col(("s", "course_run_id"))
                .eq(uuid(run))
                .and(Expr::col(("s", "starts_at")).equals(("t", "starts_at")))
                .and(Expr::col(("s", "ends_at")).equals(("t", "ends_at"))),
        )
        .and_where(Expr::col(("t", "job_id")).eq(uuid(source)))
        .take();
    changed(
        Query::insert()
            .into_table(("private", "lifecycle_slots"))
            .columns(SLOTS)
            .select_from(rows)
            .expect("fixed session projection")
            .returning_col("id")
            .take(),
        "job_sessions",
        "created",
    )
}
pub(super) fn duplicate(source: &str, target: &str) -> Mutation {
    let rows = Query::select()
        .expr(uuid(target))
        .columns(["starts_at", "ends_at"])
        .from(("private", "duplicate_times"))
        .and_where(Expr::col("course_run_id").eq(uuid(source)))
        .take();
    changed(
        Query::insert()
            .into_table(("private", "act_duplicate_times"))
            .columns(["course_run_id", "starts_at", "ends_at"])
            .select_from(rows)
            .expect("fixed course projection")
            .returning_col("id")
            .take(),
        "course_sessions",
        "created",
    )
}
pub(super) fn sessions(job: &str, run: &str) -> Mutation {
    let rows = Query::select()
        .expr(uuid(job))
        .columns(["id", "starts_at", "ends_at"])
        .from(("private", "create_job_courses"))
        .and_where(Expr::col("course_run_id").eq(uuid(run)))
        .take();
    changed(
        Query::insert()
            .into_table(("private", "act_create_job_sessions"))
            .columns(SLOTS)
            .select_from(rows)
            .expect("fixed session projection")
            .returning_col("id")
            .take(),
        "job_sessions",
        "created",
    )
}
pub(super) fn template(title: &str, description: &str, owner: Option<&str>) -> New {
    created(
        Query::insert()
            .into_table(("private", "create_job_templates"))
            .columns(["title", "description", "owner_organisation_id"])
            .values_panic([val(title), val(description), cast(owner, "uuid")])
            .take(),
        "course_templates",
    )
}
pub(super) fn company(name: &str, zone: &str) -> New {
    created(
        Query::insert()
            .into_table(("private", "create_job_companies"))
            .columns(["name", "time_zone"])
            .values_panic([val(name), val(zone)])
            .take(),
        "organisations",
    )
}
pub(super) fn request(client: &str, org: &str, payload: &str, options: &str) -> New {
    created(
        Query::insert()
            .into_table(("private", "create_job_requests"))
            .columns([
                "requested_by",
                "client_id",
                "organisation_id",
                "payload",
                "creation_options",
            ])
            .values_panic([
                actor(),
                uuid(client),
                uuid(org),
                cast(Some(payload), "jsonb"),
                cast(Some(options), "jsonb"),
            ])
            .take(),
        "client_course_requests",
    )
}
pub(super) fn publish(
    id: &str,
    job: &str,
    percent: Option<&str>,
    publication: Option<&str>,
) -> Mutation {
    changed(
        Query::update()
            .table(("private", "create_job_requests"))
            .value("job_id", uuid(job))
            .value("status", Expr::Constant("published".into()))
            .value("published_platform_percent", cast(percent, "numeric"))
            .value("publication_options", cast(publication, "jsonb"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("status").eq(Expr::Constant("submitted".into())))
            .returning_col("id")
            .take(),
        "client_course_requests",
        "updated",
    )
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 17]> = LazyLock::new(|| {
    let change = Change::default();
    [
        change.draft("", "", "").0,
        finish("", "").0,
        change.amendment("", 0).0,
        venue("").0,
        remove_offer("", "").0,
        slot("", None, "", "").0,
        unlink("", &[]).0,
        copy_slots("", "", "").0,
        sessions("", "").0,
        remove_course("").0,
        course("", "", "").0,
        unplan("", &[]).0,
        duplicate("", "").0,
        template("", "", None).0,
        company("", "").0,
        request("", "", "", "").0,
        publish("", "", None, None).0,
    ]
    .map(wire)
});
static QUERIES: LazyLock<[&str; 17]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
pub fn job_write_hooks() -> &'static [Hook] {
    static LIST: LazyLock<[Hook; 8]> = LazyLock::new(|| {
        [
            (
                "private.assignment_change_requests",
                "id",
                "all",
                &QUERIES[..2],
            ),
            ("private.assignment_amendments", "id", "all", &QUERIES[2..3]),
            ("public.course_runs", "id", "all", &QUERIES[3..4]),
            ("public.job_sessions", "id", "all", &QUERIES[4..9]),
            ("public.course_sessions", "id", "all", &QUERIES[9..13]),
            ("public.course_templates", "id", "all", &QUERIES[13..14]),
            ("public.organisations", "id", "all", &QUERIES[14..15]),
            (
                "private.client_course_requests",
                "id",
                "all",
                &QUERIES[15..],
            ),
        ]
    });
    &*LIST
}
pub enum JobWrite {
    RemoveCourse,
    Course,
    Unplan,
    Request,
    Sessions,
    DuplicateTimes,
    Company,
    PublishRequest,
}
impl JobWrite {
    pub fn signature(self) -> &'static str {
        QUERIES[match self {
            Self::RemoveCourse => 9,
            Self::Course => 10,
            Self::Unplan => 11,
            Self::Request => 15,
            Self::Sessions => 8,
            Self::DuplicateTimes => 12,
            Self::Company => 14,
            Self::PublishRequest => 16,
        }]
    }
}
#[test]
fn bound_inputs_do_not_change_permissions() {
    let unique = job_write_hooks()
        .iter()
        .flat_map(|h| h.3)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(unique.len(), 17);
    assert_eq!(JobWrite::Sessions.signature(), wire(sessions("a", "b").0));
    assert_eq!(
        JobWrite::DuplicateTimes.signature(),
        wire(duplicate("a", "b").0)
    );
    assert_eq!(
        JobWrite::Company.signature(),
        wire(company("O'Brien", "Europe/Berlin").0)
    );
    assert_eq!(
        JobWrite::PublishRequest.signature(),
        wire(publish("id", "job", Some("10.50"), Some("{}")).0)
    );
    assert_eq!(QUERIES[6], wire(unlink("job", &["a".into(), "b".into()]).0));
}
