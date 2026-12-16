//! Typed Academy commands. Every installer gate fingerprints the very same
//! builder used at runtime. Data, including slot arrays, never changes shape.
use super::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid, uuid_set},
};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, IntoIden, JoinType, Order, Query,
    SelectStatement, SubQueryStatement, TableRef, UpdateStatement, WithQuery,
};
use sqlx::PgConnection;
use std::sync::LazyLock;
fn fixed(s: &'static str) -> Expr {
    Expr::Constant(s.into())
}
fn cast_array(input: Vec<String>, kind: &'static str) -> Expr {
    Expr::from(Func::cust("pg_catalog.unnest").arg(Expr::val(input).cast_as("text[]")))
        .cast_as(kind)
}
fn write(
    q: impl Into<SubQueryStatement>,
    table: &'static str,
    action: &'static str,
    key: &'static str,
) -> WithQuery {
    business_write(q, business(table, action, Expr::col(("c", key))), None)
}
fn revise(
    mut q: UpdateStatement,
    table: &'static str,
    view: &'static str,
    result: Expr,
) -> WithQuery {
    // A schedule UPDATE FROM must exclude the joined input columns from
    // change detection, otherwise even unchanged slots generate events.
    q.returning(Query::returning().column((view, sea_query::Asterisk)));
    let data = |alias: &'static str| {
        Expr::from(Func::cust("to_jsonb").arg(Expr::col(alias)))
            .sub(fixed("updated_at").cast_as("text"))
            .sub(fixed("last_seen_at").cast_as("text"))
    };
    let mut events = business(table, "updated", Expr::col(("c", "id")));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", view),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .and_where(
            Expr::col(("previous", "id"))
                .is_null()
                .or(data("c").ne(data("previous"))),
        );
    business_write(q, events, Some(Query::select().expr(result).take()))
}
fn insert(
    view: &'static str,
    fields: &[&'static str],
    rows: SelectStatement,
    key: &'static str,
) -> sea_query::InsertStatement {
    Query::insert()
        .into_table(("private", view))
        .columns(fields.iter().copied())
        .select_from(rows)
        .expect("fixed Academy projection")
        .returning_col(key)
        .take()
}
pub(super) fn position(id: &str) -> WithQuery {
    let rows = Query::select()
        .expr(uuid(id))
        .columns([
            "id",
            "title",
            "company_name",
            "delivery_type",
            "venue",
            "time_zone",
        ])
        .expr(fixed("filled"))
        .expr(Expr::val(1))
        .expr(Expr::val(0))
        .expr(fixed("EUR"))
        .expr(fixed("fixed_total"))
        .expr(Expr::val(0))
        .expr(fixed("Academy course allocation"))
        .expr(Expr::val(false))
        .column("actor_id")
        .from(("private", "academy_staff_target"))
        .take();
    write(
        insert(
            "academy_staff_position",
            &[
                "id",
                "course_run_id",
                "title",
                "customer_name",
                "delivery_type",
                "location",
                "time_zone",
                "status",
                "capacity",
                "amount",
                "currency",
                "rate_unit",
                "total_amount",
                "terms",
                "requires_contract",
                "created_by",
            ],
            rows,
            "id",
        ),
        "jobs",
        "created",
        "id",
    )
}
pub(super) fn sessions(id: &str) -> WithQuery {
    let rows = Query::select()
        .expr(uuid(id))
        .columns(["starts_at", "ends_at"])
        .from(("private", "academy_staff_slots"))
        .order_by("starts_at", Order::Asc)
        .order_by("id", Order::Asc)
        .take();
    write(
        insert(
            "act_academy_assign_job_sessions",
            &["job_id", "starts_at", "ends_at"],
            rows,
            "id",
        ),
        "job_sessions",
        "created",
        "id",
    )
}
pub(super) fn claim(id: &str) -> WithQuery {
    let rows = Query::select()
        .expr(uuid(id))
        .columns(["position_id", "instructor_id", "request_id"])
        .expr(Expr::val(0))
        .expr(Expr::val(0))
        .expr(fixed("EUR"))
        .expr(fixed("fixed_total"))
        .expr(fixed("Academy course allocation"))
        .expr(Expr::val(1))
        .from(("private", "academy_staff_target"))
        .take();
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(insert(
        "academy_staff_claim",
        &[
            "id",
            "job_id",
            "lecturer_id",
            "idempotency_key",
            "amount",
            "total_amount",
            "currency",
            "rate_unit",
            "terms",
            "terms_version",
        ],
        rows,
        "id",
    ));
    let mut notified = CommonTableExpression::new();
    notified.table_name("notified").query(
        Query::insert()
            .into_table(("private", "command_transitions"))
            .columns(["actor_id", "action", "resource_id"])
            .select_from(
                Query::select()
                    .expr(Func::cust("auth.uid"))
                    .expr(fixed("claim.confirmed"))
                    .column("id")
                    .from("changed")
                    .take(),
            )
            .expect("fixed claim transition")
            .take(),
    );
    let mut q = WithQuery::new();
    q.cte(changed).cte(notified).query(
        Query::insert()
            .into_table(("private", "command_business_activity"))
            .columns(["actor_id", "action", "resource_id", "resource_kind"])
            .select_from(business("job_claims", "created", Expr::col(("c", "id"))))
            .expect("fixed claim activity")
            .take(),
    );
    q
}
pub(super) fn allocation() -> WithQuery {
    let rows = Query::select()
        .columns(["id", "instructor_id", "claim_id", "actor_id", "request_id"])
        .from(("private", "academy_staff_target"))
        .take();
    write(
        insert(
            "academy_staff_allocation",
            &[
                "course_id",
                "instructor_id",
                "claim_id",
                "assigned_by",
                "request_id",
            ],
            rows,
            "course_id",
        ),
        "academy_course_instructors",
        "created",
        "course_id",
    )
}
pub(super) fn cancel() -> WithQuery {
    revise(
        Query::update()
            .table(("private", "academy_staff_claim"))
            .value("status", fixed("cancelled"))
            .take(),
        "job_claims",
        "academy_staff_claim",
        Expr::val(1),
    )
}
pub(super) fn archive(capacity: i32) -> WithQuery {
    revise(
        Query::update()
            .table(("private", "academy_staff_position"))
            .value("status", fixed("archived"))
            .value("capacity", capacity)
            .take(),
        "jobs",
        "academy_staff_position",
        Expr::val(1),
    )
}
pub(super) fn release(at: &str) -> WithQuery {
    write(
        Query::update()
            .table(("private", "academy_staff_allocation"))
            .value(
                "released_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("released_at").is_null())
            .returning_col("course_id")
            .take(),
        "academy_course_instructors",
        "updated",
        "course_id",
    )
}
pub(super) fn remove_slots(ids: &[String]) -> WithQuery {
    write(
        Query::delete()
            .from_table(("private", "academy_schedule_slots"))
            .and_where(uuid_set("id", ids).not())
            .returning_col("id")
            .take(),
        "course_sessions",
        "deleted",
        "id",
    )
}
pub(super) fn add_slots(course: &str, starts: Vec<String>, ends: Vec<String>) -> WithQuery {
    let rows = Query::select()
        .expr(uuid(course))
        .expr(cast_array(starts, "timestamptz"))
        .expr(cast_array(ends, "timestamptz"))
        .take();
    write(
        insert(
            "academy_schedule_slots",
            &["course_run_id", "starts_at", "ends_at"],
            rows,
            "id",
        ),
        "course_sessions",
        "created",
        "id",
    )
}
pub(super) fn change_slots(ids: Vec<String>, starts: Vec<String>, ends: Vec<String>) -> WithQuery {
    let source = Query::select()
        .expr_as(cast_array(ids, "uuid"), "slot_id")
        .expr_as(cast_array(starts, "timestamptz"), "starts")
        .expr_as(cast_array(ends, "timestamptz"), "ends")
        .take();
    revise(
        Query::update()
            .table(("private", "academy_schedule_slots"))
            .value("starts_at", Expr::col(("x", "starts")))
            .value("ends_at", Expr::col(("x", "ends")))
            .from(TableRef::SubQuery(Box::new(source), "x".into_iden()))
            .and_where(Expr::col("id").equals(("x", "slot_id")))
            .take(),
        "course_sessions",
        "academy_schedule_slots",
        Expr::val(1),
    )
}
pub(super) fn schedule(zone: String, kind: String, venue: String) -> WithQuery {
    revise(
        Query::update()
            .table(("private", "academy_schedule_run"))
            .value("time_zone", zone)
            .value("delivery_type", kind)
            .value("venue", venue)
            .take(),
        "course_runs",
        "academy_schedule_run",
        Expr::val(1),
    )
}
pub(super) fn publish() -> WithQuery {
    revise(
        Query::update()
            .table(("private", "academy_publish_run"))
            .value("published", true)
            .take(),
        "course_runs",
        "academy_publish_run",
        Expr::val(1),
    )
}
pub(super) fn organisation(name: &str, zone: &str) -> WithQuery {
    business_write(
        Query::insert()
            .into_table(("private", "academy_create_organisation"))
            .columns(["name", "time_zone"])
            .values_panic([Expr::val(name.to_owned()), Expr::val(zone.to_owned())])
            .returning(Query::returning().columns(["id", "name", "time_zone"]))
            .take(),
        business("organisations", "created", Expr::col(("c", "id"))),
        Some(
            Query::select()
                .expr(text("id"))
                .columns(["name", "time_zone"])
                .take(),
        ),
    )
}
pub(super) fn management(member: &str, enabled: bool) -> WithQuery {
    let table = ("private", "academy_manage_management_role");
    if enabled {
        write(
            Query::insert()
                .into_table(table)
                .columns(["user_id", "role"])
                .values_panic([uuid(member), fixed("management")])
                .returning_col("user_id")
                .take(),
            "user_roles",
            "created",
            "user_id",
        )
    } else {
        write(
            Query::delete()
                .from_table(table)
                .and_where(Expr::col("user_id").eq(uuid(member)))
                .returning_col("user_id")
                .take(),
            "user_roles",
            "deleted",
            "user_id",
        )
    }
}
pub(super) fn activate(active: bool) -> WithQuery {
    revise(
        Query::update()
            .table(("private", "academy_activation_member"))
            .value("active", active)
            .take(),
        "profiles",
        "academy_activation_member",
        Expr::val(1),
    )
}
pub(super) fn profile(value: &str, name: bool) -> WithQuery {
    let (field, projection) = if name {
        ("display_name", Expr::col("display_name"))
    } else {
        ("locale", Expr::val(1))
    };
    revise(
        Query::update()
            .table(("private", "academy_personal_write_account"))
            .value(field, value.to_owned())
            .take(),
        "profiles",
        "academy_personal_write_account",
        projection,
    )
}
pub(super) async fn execute(db: &mut PgConnection, q: WithQuery) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 18]> = LazyLock::new(|| {
    [
        wire(position("")),
        wire(archive(0)),
        wire(sessions("")),
        wire(claim("")),
        wire(cancel()),
        wire(allocation()),
        wire(release("")),
        wire(remove_slots(&[])),
        wire(add_slots("", vec![], vec![])),
        wire(change_slots(vec![], vec![], vec![])),
        wire(schedule(String::new(), String::new(), String::new())),
        wire(publish()),
        wire(organisation("", "")),
        wire(management("", true)),
        wire(management("", false)),
        wire(activate(false)),
        wire(profile("", true)),
        wire(profile("", false)),
    ]
});
static TEXT: LazyLock<[&str; 18]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
pub fn academy_write_hooks() -> &'static [Hook] {
    static HOOKS: LazyLock<[Hook; 9]> = LazyLock::new(|| {
        [
            ("public.jobs", "id", "all", &TEXT[0..2]),
            ("public.job_sessions", "id", "all", &TEXT[2..3]),
            ("public.job_claims", "id", "all", &TEXT[3..5]),
            (
                "private.academy_course_instructors",
                "course_id",
                "all",
                &TEXT[5..7],
            ),
            ("public.course_sessions", "id", "all", &TEXT[7..10]),
            ("public.course_runs", "id", "all", &TEXT[10..12]),
            ("public.organisations", "id", "all", &TEXT[12..13]),
            ("public.user_roles", "user_id", "all", &TEXT[13..15]),
            ("public.profiles", "id", "all", &TEXT[15..18]),
        ]
    });
    &*HOOKS
}
#[derive(Clone, Copy)]
pub enum AcademyWrite {
    Position = 0,
    Archive = 1,
    Sessions = 2,
    Claim = 3,
    Schedule = 10,
    Publish = 11,
    Organisation = 12,
    Grant = 13,
    Revoke = 14,
}
impl AcademyWrite {
    pub fn signature(self) -> &'static str {
        TEXT[self as usize]
    }
}
#[test]
fn signed_academy_commands_bind_variable_values() {
    assert!(academy_write_hooks()[4].3[2].contains(r#"RETURNING "academy_schedule_slots".*"#));
    assert_eq!(wire(claim("key")), AcademyWrite::Claim.signature());
    assert!(AcademyWrite::Claim.signature().contains("claim.confirmed"));
    assert_eq!(wire(position("key")), AcademyWrite::Position.signature());
    assert_eq!(
        wire(organisation("name", "zone")),
        AcademyWrite::Organisation.signature()
    );
    assert_eq!(
        wire(change_slots(
            vec!["slot".into()],
            vec!["start".into()],
            vec!["end".into()]
        )),
        academy_write_hooks()[4].3[2]
    );
    assert_eq!(
        wire(remove_slots(&["id".into()])),
        academy_write_hooks()[4].3[0]
    );
    assert_eq!(
        wire(management("member", false)),
        AcademyWrite::Revoke.signature()
    );
}
