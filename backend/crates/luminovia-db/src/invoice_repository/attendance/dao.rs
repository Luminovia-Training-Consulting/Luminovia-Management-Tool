use crate::invoice_repository::{
    builder::{statement, text, uuid},
    period::Cursor,
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};
fn timestamp(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}

pub(super) async fn inspected(
    db: &mut PgConnection,
    cursor: &Cursor,
    user: Option<String>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = Query::select()
        .columns(["name", "state", "register_status", "note"])
        .from_as(("private", "att_retained_marks"), "m")
        .take();
    for col in [
        "session_id",
        "starts_at",
        "ends_at",
        "user_id",
        "arrival_at",
        "departure_at",
    ] {
        q.expr_as(text(col), col);
    }
    if let (Some(at), Some(key), Some(person)) = (&cursor.at, &cursor.key, user) {
        q.and_where(
            Expr::tuple([
                Expr::col("starts_at"),
                Expr::col("session_id"),
                Expr::col("user_id"),
            ])
            .gt(Expr::tuple([
                timestamp(at.clone()),
                uuid(key),
                uuid(&person),
            ])),
        );
    }
    let (sql, args) = statement(
        q.order_by(("m", "starts_at"), Order::Asc)
            .order_by(("m", "session_id"), Order::Asc)
            .order_by(("m", "user_id"), Order::Asc)
            .limit(51),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn slots(
    db: &mut PgConnection,
    cursor: &Cursor,
    run: Option<String>,
    key: Option<String>,
    now: String,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let prior = Query::select()
        .column("session_id")
        .from(("private", "att_lesson_versions"))
        .and_where(Expr::col("session_id").equals(("s", "id")))
        .take();
    let mut q = Query::select()
        .columns(["title", "lecturer_name", "time_zone", "signable"])
        .from_as(("private", "att_lesson_scope_rows"), "s")
        .and_where(Expr::col("signable").or(Expr::exists(prior)))
        .take();
    for col in ["id", "course_run_id", "starts_at", "ends_at"] {
        q.expr_as(text(col), col);
    }
    if let (Some(at), Some(id)) = (&cursor.at, &cursor.key) {
        q.and_where(
            Expr::tuple([Expr::col("starts_at"), Expr::col("id")])
                .lt(Expr::tuple([timestamp(at.clone()), uuid(id)])),
        );
    }
    if let Some(run) = run {
        q.and_where(Expr::col("course_run_id").eq(uuid(&run)));
    }
    if let Some(key) = key {
        q.and_where(Expr::col("id").eq(uuid(&key)));
    } else {
        q.and_where(Expr::col("ends_at").lte(timestamp(now)));
    }
    let (sql, args) = statement(
        q.order_by(("s", "starts_at"), Order::Desc)
            .order_by(("s", "id"), Order::Desc)
            .limit(cursor.limit as u64 + 1),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn versions(
    db: &mut PgConnection,
    keys: Vec<String>,
    limit: u64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let ids = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(keys).cast_as("text[]").cast_as("uuid[]")),
            "id",
        )
        .take();
    let item = Query::select()
        .columns([
            "revision",
            "lecturer_name",
            "scheduled_start",
            "scheduled_end",
            "time_zone",
            "topic",
            "description",
            "signed_at",
        ])
        .from(("private", "att_lesson_versions"))
        .and_where(Expr::col("session_id").equals(("k", "id")))
        .order_by("revision", Order::Desc)
        .limit(limit)
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns([
                "revision",
                "lecturer_name",
                "time_zone",
                "topic",
                "description",
            ])
            .expr_as(text("scheduled_start"), "scheduled_start")
            .expr_as(text("scheduled_end"), "scheduled_end")
            .expr_as(text("signed_at"), "signed_at")
            .from_subquery(ids, "k")
            .join_lateral(JoinType::InnerJoin, item, "item", Expr::val(true))
            .order_by(("k", "id"), Order::Asc)
            .order_by("revision", Order::Desc),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) struct Signature<'a> {
    pub session: &'a str,
    pub revision: i32,
    pub run: &'a str,
    pub org: Option<&'a str>,
    pub lecturer: String,
    pub start: String,
    pub end: String,
    pub zone: &'a str,
    pub topic: &'a str,
    pub description: &'a str,
    pub request: &'a str,
}
pub(super) async fn sign(db: &mut PgConnection, s: Signature<'_>) -> Result<PgRow, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "att_sign_entry"))
            .columns([
                "session_id",
                "revision",
                "course_run_id",
                "organisation_id",
                "lecturer_id",
                "lecturer_name",
                "scheduled_start",
                "scheduled_end",
                "time_zone",
                "topic",
                "description",
                "request_id",
            ])
            .values_panic([
                uuid(s.session),
                Expr::val(s.revision),
                uuid(s.run),
                Expr::val(s.org.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(s.lecturer),
                timestamp(s.start),
                timestamp(s.end),
                Expr::val(s.zone),
                Expr::val(s.topic),
                Expr::val(s.description),
                uuid(s.request),
            ])
            .returning(Query::returning().exprs([
                Expr::col("revision"),
                Expr::col("lecturer_name"),
                text("scheduled_start"),
                text("scheduled_end"),
                Expr::col("time_zone"),
                Expr::col("topic"),
                Expr::col("description"),
                text("signed_at"),
            ])),
    );
    sqlx::query_with(sql, args).fetch_one(db).await
}
pub(super) async fn confirmed(
    db: &mut PgConnection,
    run: &str,
    details: String,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "att_ready_events"))
            .columns(["course_run_id", "actor_id", "action", "details"])
            .values_panic([
                uuid(run),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val("sessions_confirmed"),
                Expr::val(details).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) struct Mark<'a> {
    pub session: &'a str,
    pub user: &'a str,
    pub state: &'a str,
    pub minutes: i32,
    pub status: &'a str,
    pub arrival: Option<String>,
    pub departure: Option<String>,
    pub note: &'a str,
}
pub(super) async fn initial(db: &mut PgConnection, m: Mark<'_>) -> Result<i32, sqlx::Error> {
    let optional = |v: Option<String>| Expr::val(v).cast_as("text").cast_as("timestamptz");
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "att_write_mark"))
            .columns([
                "session_id",
                "user_id",
                "state",
                "minutes",
                "register_status",
                "arrival_at",
                "departure_at",
                "staff_note",
            ])
            .values_panic([
                uuid(m.session),
                uuid(m.user),
                Expr::val(m.state),
                Expr::val(m.minutes),
                Expr::val(m.status),
                optional(m.arrival),
                optional(m.departure),
                Expr::val(m.note),
            ])
            .returning_col("version"),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

// A single snapshot supplies both the roster and its visible marks. Keep the
// sentinel to determine the next page, but never read its attendance history.
pub(super) fn roster(
    db: &mut PgConnection,
    after: Option<String>,
) -> futures_core::stream::BoxStream<'_, Result<PgRow, sqlx::Error>> {
    use sea_query::{CommonTableExpression, Keyword, UnionType};
    let mut people = Query::select()
        .distinct()
        .expr_as(text("user_id"), "uid")
        .column("name")
        .from(("private", "att_members"))
        .order_by("uid", Order::Asc)
        .limit(51)
        .take();
    if let Some(after) = after {
        people.and_where(Expr::col("user_id").gt(uuid(&after)));
    }
    let mut roster = CommonTableExpression::new();
    roster.table_name("roster").materialized(true).query(people);
    let visible = Query::select()
        .column("uid")
        .from("roster")
        .order_by("uid", Order::Asc)
        .limit(50)
        .take();
    let empty = || Expr::Keyword(Keyword::Null);
    let mut runs = Query::select()
        .expr(Expr::val("run"))
        .from(("private", "att_runs"))
        .take();
    for _ in 0..9 {
        runs.expr(empty());
    }
    let marks = Query::select()
        .expr(Expr::val("mark"))
        .expr(text("user_id"))
        .expr(empty())
        .expr(text("state"))
        .expr(text("register_status"))
        .expr(Expr::col("minutes").cast_as("bigint"))
        .expr(text("starts_at"))
        .expr(text("ends_at"))
        .expr(text("arrival_at"))
        .expr(text("departure_at"))
        .from(("private", "att_marks"))
        .join_subquery(
            JoinType::InnerJoin,
            visible,
            "p",
            Expr::col("user_id").eq(Expr::col(("p", "uid")).cast_as("uuid")),
        )
        .take();
    let mut q = Query::select()
        .with_cte(roster)
        .expr_as(Expr::val("person"), "kind")
        .columns(["uid", "name"])
        .from("roster")
        .take();
    for col in [
        "state",
        "register_status",
        "minutes",
        "starts_at",
        "ends_at",
        "arrival_at",
        "departure_at",
    ] {
        q.expr_as(
            empty().cast_as(if col == "minutes" { "bigint" } else { "text" }),
            col,
        );
    }
    let (sql, args) = statement(q.union(UnionType::All, runs).union(UnionType::All, marks));
    sqlx::query_with(sql, args).fetch(db)
}
fn update_query(
    mark: Mark<'_>,
    status: Option<&str>,
    previous: i32,
    next: i32,
    now: String,
) -> sea_query::UpdateStatement {
    let optional = |v: Option<String>| Expr::val(v).cast_as("text").cast_as("timestamptz");
    Query::update()
        .table(("private", "att_write_mark"))
        .value("state", mark.state)
        .value("minutes", mark.minutes)
        .value("register_status", status.map(str::to_owned))
        .value("arrival_at", optional(mark.arrival))
        .value("departure_at", optional(mark.departure))
        .value("staff_note", mark.note)
        .value("version", next)
        .value("updated_at", timestamp(now))
        .and_where(Expr::col("version").eq(previous))
        .returning_col("version")
        .take()
}
pub fn mark_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        statement(&update_query(
            Mark {
                session: "",
                user: "",
                state: "",
                minutes: 0,
                status: "",
                arrival: None,
                departure: None,
                note: "",
            },
            None,
            0,
            1,
            String::new(),
        ))
        .0
        .0
    });
    &SQL
}
pub(super) async fn update(
    db: &mut PgConnection,
    mark: Mark<'_>,
    status: Option<&str>,
    previous: i32,
    next: i32,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(&update_query(
        mark,
        status,
        previous,
        next,
        jiff::Timestamp::now().to_string(),
    ));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
