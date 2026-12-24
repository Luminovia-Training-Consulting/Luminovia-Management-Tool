use super::{
    activity_dao::{Mutation, New, actor, cast, changed, created, stamp, val},
    decision_dao::{revise_as, revise_key},
};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::{business, business_write, state_write, wire},
    builder::{statement, text, uuid, uuid_set},
};
use sea_query::{CommonTableExpression, Expr, ExprTrait, Func, Query, UnionType, WithQuery};
use std::sync::LazyLock;
fn one() -> Expr {
    Expr::Constant(1.into())
}

pub(super) fn ready(
    correct: bool,
    run: &str,
    url: &str,
    change: Option<(i32, &str, Option<i32>)>,
) -> Mutation {
    let table = (
        "private",
        if correct {
            "correct_readiness"
        } else {
            "replan_readiness"
        },
    );
    let action = "course.readiness_changed";
    if let Some((version, at, expected)) = change {
        let mut q = Query::update();
        q.table(table)
            .value("meeting_url", val(url))
            .value("version", version)
            .value("updated_at", stamp(at));
        if let Some(old) = expected {
            q.and_where(Expr::col("version").eq(old));
        }
        Mutation(state_write(
            q.returning_col("course_run_id").take(),
            action,
            None,
        ))
    } else {
        Mutation(state_write(
            Query::insert()
                .into_table(table)
                .columns(["course_run_id", "meeting_url", "version"])
                .values_panic([uuid(run), val(url), one()])
                .returning_col("course_run_id")
                .take(),
            action,
            None,
        ))
    }
}

pub(super) fn release() -> Mutation {
    changed(
        Query::update()
            .table(("private", "release_write_claims"))
            .value("status", "cancelled")
            .and_where(Expr::col("status").eq("confirmed"))
            .returning_col("id")
            .take(),
        "job_claims",
        "updated",
    )
}
fn dispatch<const N: usize>(
    table: &'static str,
    view: &'static str,
    key: &str,
    fields: [(&'static str, Expr); N],
    update: bool,
    at: Option<&str>,
) -> Mutation {
    if update {
        let mut q = Query::update();
        q.table(("private", view))
            .and_where(Expr::col("job_id").eq(uuid(key)));
        for (name, value) in fields {
            q.value(name, value);
        }
        if let Some(at) = at {
            q.value("updated_at", stamp(at));
        }
        revise_key(q, table, view, one(), "job_id")
    } else {
        let mut q = Query::insert();
        q.into_table(("private", view))
            .columns(std::iter::once("job_id").chain(fields.iter().map(|f| f.0)))
            .values_panic(std::iter::once(uuid(key)).chain(fields.into_iter().map(|f| f.1)))
            .returning_col("job_id");
        Mutation(business_write(
            q,
            business(table, "created", Expr::col(("c", "job_id"))),
            None,
        ))
    }
}
pub(super) fn brief(key: &str, fields: [&str; 8], version: i32, at: Option<&str>) -> Mutation {
    let [
        url,
        label,
        description,
        name,
        email,
        phone,
        info,
        visibility,
    ] = fields.map(val);
    dispatch(
        "job_briefings",
        "dispatch_write_brief",
        key,
        [
            ("reference_url", url),
            ("reference_label", label),
            ("reference_description", description),
            ("contact_name", name),
            ("contact_email", email),
            ("contact_phone", phone),
            ("contact_description", info),
            ("contact_visibility", visibility),
            ("version", Expr::val(version)),
            ("updated_by", actor()),
        ],
        at.is_some(),
        at,
    )
}
pub(super) fn details(
    key: &str,
    org: &str,
    class: Option<&str>,
    name: Option<&str>,
    url: Option<&str>,
    contact: Option<String>,
    exists: bool,
) -> Mutation {
    dispatch(
        "job_dispatch",
        "dispatch_write_details",
        key,
        [
            ("organisation_id", uuid(org)),
            ("class_id", cast(class, "uuid")),
            ("class_name", Expr::val(name.map(str::to_owned))),
            ("meeting_url", Expr::val(url.map(str::to_owned))),
            ("contact", cast(contact.as_deref(), "jsonb")),
        ],
        exists,
        None,
    )
}
fn starts_query(key: &str) -> sea_query::SelectStatement {
    Query::select()
        .expr(text("claim_id"))
        .expr(text("starts_at"))
        .from(("private", "correction_active_assignment_sessions"))
        .and_where(Expr::col("claim_id").eq(uuid(key)))
        .take()
}
pub(super) async fn starts(
    db: &mut sqlx::PgConnection,
    key: &str,
) -> Result<Option<jiff::Timestamp>, crate::invoice_repository::ReadError> {
    let (s, a) = statement(&starts_query(key));
    Ok(
        crate::invoice_repository::period::claim_starts(db, sqlx::query_with(s, a))
            .await?
            .remove(key),
    )
}

pub(super) fn run(
    template: &str,
    org: &str,
    context: [&str; 3],
    published: bool,
    own: bool,
    origin: &str,
) -> New {
    let [zone, delivery, venue] = context.map(val);
    created(
        Query::insert()
            .into_table(("private", "create_job_runs"))
            .columns([
                "template_id",
                "organisation_id",
                "time_zone",
                "delivery_type",
                "venue",
                "published",
                "own_lecturers_only",
                "creation_origin",
            ])
            .values_panic([
                uuid(template),
                uuid(org),
                zone,
                delivery,
                venue,
                Expr::val(published),
                Expr::val(own),
                val(origin),
            ])
            .take(),
        "course_runs",
    )
}
pub(super) fn duplicate(source: &str, restricted: bool, origin: &str) -> New {
    created(
        Query::insert()
            .into_table(("private", "duplicate_target"))
            .columns([
                "template_id",
                "organisation_id",
                "time_zone",
                "delivery_type",
                "venue",
                "published",
                "teaching_language",
                "own_lecturers_only",
                "creation_origin",
            ])
            .select_from_checked(
                Query::select()
                    .columns([
                        "template_id",
                        "organisation_id",
                        "time_zone",
                        "delivery_type",
                        "venue",
                    ])
                    .expr(Expr::val(false))
                    .column("teaching_language")
                    .expr(Expr::val(restricted))
                    .expr(val(origin))
                    .from(("private", "duplicate_source"))
                    .and_where(Expr::col("id").eq(uuid(source)))
                    .take(),
            )
            .take(),
        "course_runs",
    )
}
pub(super) fn edit(key: &str, template: Option<&str>, zone: &str, delivery: &str) -> Mutation {
    revise_as(
        Query::update()
            .table(("private", "lifecycle_runs"))
            .value(
                "template_id",
                Func::coalesce([cast(template, "uuid"), Expr::col("template_id")]),
            )
            .value("time_zone", val(zone))
            .value("delivery_type", val(delivery))
            .and_where(Expr::col("id").eq(uuid(key)))
            .take(),
        "course_runs",
        "lifecycle_runs",
        one(),
    )
}
pub(super) fn owner(key: &str, company: &str) -> Mutation {
    owner_opt(key, Some(company))
}
pub(super) fn owner_opt(key: &str, company: Option<&str>) -> Mutation {
    revise_as(
        Query::update()
            .table(("private", "lifecycle_runs"))
            .value(
                "organisation_id",
                Expr::val(company.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
            )
            .and_where(Expr::col("id").eq(uuid(key)))
            .take(),
        "course_runs",
        "lifecycle_runs",
        one(),
    )
}
pub(super) fn language(key: &str, lang: Option<&str>) -> Mutation {
    revise_as(
        Query::update()
            .table(("private", "lifecycle_runs"))
            .value("teaching_language", Expr::val(lang.map(str::to_owned)))
            .and_where(Expr::col("id").eq(uuid(key)))
            .take(),
        "course_runs",
        "lifecycle_runs",
        one(),
    )
}

#[derive(Clone, Copy)]
pub(super) enum Topic<'a> {
    Template,
    Job,
    Edit,
    Copy(&'a str),
    Replacement,
}
impl Topic<'_> {
    fn query(self, key: &str, topics: &[impl AsRef<str>]) -> sea_query::InsertStatement {
        let mut rows = Query::select();
        rows.expr(uuid(key));
        let (table, field) = match self {
            Self::Template | Self::Job => {
                let ids: Vec<String> = topics.iter().map(|id| id.as_ref().to_owned()).collect();
                rows.expr(
                    Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
                );
                if matches!(self, Self::Job) {
                    ("create_job_requirements", "job_id")
                } else {
                    ("create_job_topics", "template_id")
                }
            }
            Self::Edit => {
                rows.column("id")
                    .from(("private", "market_topics"))
                    .and_where(uuid_set("id", topics));
                ("lifecycle_subjects", "job_id")
            }
            Self::Copy(source) => {
                rows.column("topic_id")
                    .from(("private", "lifecycle_subjects"))
                    .and_where(Expr::col("job_id").eq(uuid(source)));
                ("lifecycle_subjects", "job_id")
            }
            Self::Replacement => {
                rows.column("topic_id").from(("private", "sick_topics"));
                ("sick_needs", "job_id")
            }
        };
        Query::insert()
            .into_table(("private", table))
            .columns([field, "topic_id"])
            .select_from_checked(rows)
            .take()
    }
    pub(super) async fn save(
        self,
        db: &mut sqlx::PgConnection,
        key: &str,
        topics: &[impl AsRef<str>],
    ) -> Result<u64, crate::invoice_repository::ReadError> {
        let (s, a) = statement(&self.query(key, topics));
        let cmd = match self {
            Self::Template => JobCommand::Template,
            Self::Job => JobCommand::Requirements,
            Self::Edit => JobCommand::Subjects,
            Self::Copy(_) => JobCommand::Copy,
            Self::Replacement => JobCommand::Replacement,
        };
        crate::invoice_repository::taxonomy::topics(db, topics, cmd.signature()).await?;
        Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
    }
}
#[derive(Default)]
pub(super) struct Offer<'a> {
    pub run: &'a str,
    pub context: [&'a str; 6],
    pub amount: String,
    pub currency: &'a str,
    pub unit: &'a str,
    pub total: String,
    pub terms: &'a str,
    pub contract: bool,
    pub deadline: Option<String>,
    pub basis: &'a str,
    pub internal: bool,
}
impl Offer<'_> {
    pub(super) fn save(self) -> New {
        let [title, desc, customer, delivery, location, zone] = self.context.map(val);
        created(
            Query::insert()
                .into_table(("private", "create_job_jobs"))
                .columns([
                    "course_run_id",
                    "title",
                    "description",
                    "customer_name",
                    "delivery_type",
                    "location",
                    "time_zone",
                    "status",
                    "amount",
                    "currency",
                    "rate_unit",
                    "total_amount",
                    "terms",
                    "requires_contract",
                    "claim_deadline",
                    "created_by",
                    "capacity",
                    "capacity_basis",
                    "company_internal",
                ])
                .values_panic([
                    uuid(self.run),
                    title,
                    desc,
                    customer,
                    delivery,
                    location,
                    zone,
                    val("draft"),
                    cast(Some(&self.amount), "numeric"),
                    val(self.currency),
                    val(self.unit),
                    cast(Some(&self.total), "numeric"),
                    val(self.terms),
                    Expr::val(self.contract),
                    cast(self.deadline.as_deref(), "timestamptz"),
                    actor(),
                    one(),
                    val(self.basis),
                    Expr::val(self.internal),
                ])
                .take(),
            "jobs",
        )
    }
}
pub(super) fn copy_job(source: &str, run: &str, title: &str) -> New {
    created(
        Query::insert()
            .into_table(("private", "lifecycle_new_offer"))
            .columns([
                "course_run_id",
                "title",
                "description",
                "customer_name",
                "delivery_type",
                "location",
                "time_zone",
                "status",
                "amount",
                "currency",
                "rate_unit",
                "total_amount",
                "terms",
                "requires_contract",
                "created_by",
                "capacity",
                "capacity_basis",
                "company_internal",
            ])
            .select_from_checked(
                Query::select()
                    .expr(uuid(run))
                    .expr(val(title))
                    .columns([
                        "description",
                        "customer_name",
                        "delivery_type",
                        "location",
                        "time_zone",
                    ])
                    .expr(Expr::Constant("draft".into()))
                    .columns([
                        "amount",
                        "currency",
                        "rate_unit",
                        "total_amount",
                        "terms",
                        "requires_contract",
                    ])
                    .expr(actor())
                    .expr(one())
                    .columns(["capacity_basis", "company_internal"])
                    .from(("private", "lifecycle_offer"))
                    .and_where(Expr::col("id").eq(uuid(source)))
                    .take(),
            )
            .take(),
        "jobs",
    )
}
pub(super) fn sick(key: &str, amount: &str, total: &str, at: &str) -> Mutation {
    let rows = Query::select()
        .expr(uuid(key))
        .columns(
            [
                "course_run_id",
                "title",
                "description",
                "customer_name",
                "delivery_type",
                "location",
                "time_zone",
            ]
            .map(|c| ("j", c)),
        )
        .expr(Expr::Constant("published".into()))
        .expr(one())
        .expr(Expr::Constant("single_position".into()))
        .expr(cast(Some(amount), "numeric"))
        .expr(cast(Some(total), "numeric"))
        .columns(["currency", "rate_unit", "terms"].map(|c| ("c", c)))
        .column(("j", "requires_contract"))
        .expr(cast(None, "uuid"))
        .expr(stamp(at))
        .column(("j", "company_internal"))
        .from_as(("private", "sick_source"), "j")
        .from_as(("private", "sick_claim"), "c")
        .take();
    Mutation(business_write(
        Query::insert()
            .into_table(("private", "sick_new"))
            .columns([
                "id",
                "course_run_id",
                "title",
                "description",
                "customer_name",
                "delivery_type",
                "location",
                "time_zone",
                "status",
                "capacity",
                "capacity_basis",
                "amount",
                "total_amount",
                "currency",
                "rate_unit",
                "terms",
                "requires_contract",
                "created_by",
                "urgent_reopened_at",
                "company_internal",
            ])
            .select_from_checked(rows)
            .returning(Query::returning().expr(one()))
            .take(),
        business("jobs", "created", uuid(key)),
        None,
    ))
}

fn cte(
    name: &'static str,
    query: impl Into<sea_query::SubQueryStatement>,
) -> CommonTableExpression {
    let mut c = CommonTableExpression::new();
    c.table_name(name).query(query);
    c
}
fn recorded(events: sea_query::SelectStatement) -> CommonTableExpression {
    cte(
        "recorded",
        Query::insert()
            .into_table(("private", "command_business_activity"))
            .columns(["actor_id", "action", "resource_id", "resource_kind"])
            .select_from_checked(events)
            .take(),
    )
}
#[derive(Default)]
pub(super) struct Claim<'a> {
    pub job: &'a str,
    pub teacher: &'a str,
    pub request: &'a str,
    pub amount: String,
    pub total: String,
    pub currency: &'a str,
    pub unit: &'a str,
    pub terms: &'a str,
    pub version: i32,
    pub contract: Option<&'a str>,
}
impl Claim<'_> {
    pub(super) fn create(self) -> New {
        let write = Query::insert()
            .into_table(("private", "allocate_claims"))
            .columns([
                "job_id",
                "lecturer_id",
                "idempotency_key",
                "amount",
                "total_amount",
                "currency",
                "rate_unit",
                "terms",
                "terms_version",
                "contract_id",
            ])
            .values_panic([
                uuid(self.job),
                uuid(self.teacher),
                uuid(self.request),
                cast(Some(&self.amount), "numeric"),
                cast(Some(&self.total), "numeric"),
                val(self.currency),
                val(self.unit),
                val(self.terms),
                Expr::val(self.version),
                cast(self.contract, "uuid"),
            ])
            .returning_col("id")
            .take();
        let transition = Query::insert()
            .into_table(("private", "command_transitions"))
            .columns(["actor_id", "action", "resource_id"])
            .select_from_checked(
                Query::select()
                    .expr(actor())
                    .expr(Expr::Constant("claim.confirmed".into()))
                    .column("id")
                    .from("changed")
                    .take(),
            )
            .take();
        let mut q = WithQuery::new();
        q.cte(cte("changed", write))
            .cte(cte("notified", transition))
            .cte(recorded(business(
                "job_claims",
                "created",
                Expr::col(("c", "id")),
            )))
            .query(Query::select().expr(text("id")).from("changed").take());
        New(q)
    }
}
pub(super) fn slots(
    key: &str,
    run: Option<&str>,
    starts: Vec<String>,
    ends: Vec<String>,
) -> Mutation {
    let unpack = |v: Vec<String>| {
        Func::cust("unnest").arg(Expr::val(v).cast_as("text[]").cast_as("timestamptz[]"))
    };
    let rows = Query::select()
        .expr(uuid(run.unwrap_or(key)))
        .expr(unpack(starts))
        .expr(unpack(ends))
        .take();
    if run.is_none() {
        return changed(
            Query::insert()
                .into_table(("private", "lifecycle_slots"))
                .columns(["job_id", "starts_at", "ends_at"])
                .select_from_checked(rows)
                .returning_col("id")
                .take(),
            "job_sessions",
            "created",
        );
    }
    let added = Query::insert()
        .into_table(("private", "lifecycle_course_slots"))
        .columns(["course_run_id", "starts_at", "ends_at"])
        .select_from_checked(rows)
        .returning(Query::returning().columns(["id", "starts_at", "ends_at"]))
        .take();
    let linked = Query::insert()
        .into_table(("private", "lifecycle_slots"))
        .columns(["job_id", "course_session_id", "starts_at", "ends_at"])
        .select_from_checked(
            Query::select()
                .expr(uuid(key))
                .columns(["id", "starts_at", "ends_at"])
                .from("added")
                .take(),
        )
        .returning_col("id")
        .take();
    let event = |source: &'static str, kind: &'static str| {
        Query::select()
            .expr(actor())
            .expr(Expr::Constant(format!("activity.{kind}.created").into()))
            .column("id")
            .expr(Expr::Constant(kind.into()))
            .from(source)
            .take()
    };
    let mut events = event("added", "course_sessions");
    events.union(UnionType::All, event("linked", "job_sessions"));
    let mut q = WithQuery::new();
    q.cte(cte("added", added))
        .cte(cte("linked", linked))
        .cte(recorded(events))
        .query(Query::select().expr(one()).from("linked").take());
    Mutation(q)
}
#[derive(Clone, Copy)]
pub enum JobCommand {
    Run,
    Duplicate,
    EditRun,
    Owner,
    Offer,
    CopyOffer,
    Sick,
    Release,
    Claim,
    Slots,
    Linked,
    Brief,
    UpdateBrief,
    Details,
    UpdateDetails,
    Correct,
    UpdateCorrect,
    Replan,
    UpdateReplan,
    Starts,
    Template,
    Requirements,
    Subjects,
    Copy,
    Replacement,
    Language,
}
impl JobCommand {
    pub fn signature(self) -> &'static str {
        QUERIES[self as usize]
    }
    pub fn replacement(old: &str) -> Option<&'static str> {
        use crate::invoice_repository::{business_activity as a, taxonomy::prior as t};
        Some(
            match old {
                t::CREATE_TEMPLATE => Self::Template,
                t::CREATE_JOB => Self::Requirements,
                t::EDIT_JOB => Self::Subjects,
                t::COPY_JOB => Self::Copy,
                t::REPLACEMENT => Self::Replacement,
                a::REVIEWED_CREATED_CREATE_JOB_RUNS => Self::Run,
                a::REVIEWED_CREATED_DUPLICATE_TARGET => Self::Duplicate,
                a::REVIEWED_UPDATED_LIFECYCLE_RUNS => Self::EditRun,
                a::REVIEWED_UPDATED_LIFECYCLE_RUNS_2 => Self::Owner,
                _ => return None,
            }
            .signature(),
        )
    }
}
static SQL: LazyLock<[String; 26]> = LazyLock::new(|| {
    let topic = |kind: Topic| statement(&kind.query("", &[""])).0.0;
    [
        wire(run("", "", [""; 3], false, false, "").0),
        wire(duplicate("", false, "").0),
        wire(edit("", None, "", "").0),
        wire(owner("", "").0),
        wire(Offer::default().save().0),
        wire(copy_job("", "", "").0),
        wire(sick("", "", "", "").0),
        wire(release().0),
        wire(Claim::default().create().0),
        wire(slots("", None, vec![], vec![]).0),
        wire(slots("", Some(""), vec![], vec![]).0),
        wire(brief("", [""; 8], 0, None).0),
        wire(brief("", [""; 8], 0, Some("")).0),
        wire(details("", "", None, None, None, None, false).0),
        wire(details("", "", None, None, None, None, true).0),
        wire(ready(true, "", "", None).0),
        wire(ready(true, "", "", Some((0, "", Some(0)))).0),
        wire(ready(false, "", "", None).0),
        wire(ready(false, "", "", Some((0, "", None))).0),
        statement(&starts_query("")).0.0,
        topic(Topic::Template),
        topic(Topic::Job),
        topic(Topic::Edit),
        topic(Topic::Copy("")),
        topic(Topic::Replacement),
        wire(language("", None).0),
    ]
});
static QUERIES: LazyLock<[&str; 26]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
static COURSE_RUN_QUERIES: LazyLock<[&str; 5]> =
    LazyLock::new(|| [QUERIES[0], QUERIES[1], QUERIES[2], QUERIES[3], QUERIES[25]]);
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn job_command_hooks() -> &'static [Hook] {
    static LIST: LazyLock<[Hook; 7]> = LazyLock::new(|| {
        [
            ("public.course_runs", "id", "all", &*COURSE_RUN_QUERIES),
            ("public.jobs", "id", "all", &QUERIES[4..7]),
            ("public.job_claims", "id", "all", &QUERIES[7..9]),
            ("public.job_sessions", "id", "all", &QUERIES[9..11]),
            ("public.course_sessions", "id", "all", &QUERIES[10..11]),
            ("private.job_briefings", "job_id", "all", &QUERIES[11..13]),
            ("private.job_dispatch", "job_id", "all", &QUERIES[13..15]),
        ]
    });
    &*LIST
}
#[test]
fn command_shapes_are_distinct_and_independent_of_payloads() {
    assert_eq!(
        QUERIES
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        26
    );
    assert_eq!(
        JobCommand::Offer.signature(),
        wire(
            Offer {
                context: ["'title"; 6],
                deadline: Some("time".into()),
                contract: true,
                ..Offer::default()
            }
            .save()
            .0
        )
    );
    assert_eq!(
        JobCommand::Linked.signature(),
        wire(slots("job", Some("run"), vec!["start".into()], vec!["end".into()]).0)
    );
    assert_eq!(
        JobCommand::Claim.signature(),
        wire(
            Claim {
                contract: Some("contract"),
                ..Claim::default()
            }
            .create()
            .0
        )
    );
    assert_eq!(
        JobCommand::Requirements.signature(),
        statement(&Topic::Job.query("job", &["a", "b"])).0.0
    );
}
