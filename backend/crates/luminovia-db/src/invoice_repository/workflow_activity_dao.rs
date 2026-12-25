//! Closeout, policy and template writes and their signed installer projections.
use super::{
    ReadError,
    activity_dao::{business, business_write, state_write_for, wire},
    builder::{statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, JoinType, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
type Result<T> = std::result::Result<T, ReadError>;
fn json(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("jsonb")
}

fn pin_query(version: i32) -> WithQuery {
    let write = Query::update()
        .table(("private", "act_progress_set_pin"))
        .value("course_completion_policy_version", version)
        .returning_all()
        .take();
    let mut events = business(
        "course_enrolments",
        "updated",
        Expr::col(("c", "course_run_id")),
    );
    let prev = Expr::col(("p", "course_completion_policy_version"));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", "act_progress_set_pin"),
            "p",
            Expr::col(("c", "course_run_id"))
                .equals(("p", "course_run_id"))
                .and(Expr::col(("c", "user_id")).equals(("p", "user_id"))),
        )
        .and_where(
            prev.clone()
                .is_null()
                .or(prev.ne(Expr::col(("c", "course_completion_policy_version")))),
        );
    business_write(
        write,
        events,
        Some(Query::select().expr(Expr::val(1_i32)).take()),
    )
}
pub(super) async fn pin(db: &mut PgConnection, version: i32) -> Result<bool> {
    let (sql, args) = statement(&pin_query(version));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

#[derive(Default)]
pub(super) struct Followup<'a> {
    pub target: &'a str,
    pub title: String,
    pub description: String,
    pub due: &'a str,
    pub zone: &'a str,
    pub payload: String,
}
fn followup(task: Followup<'_>, client: &str) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "progress_make_task"))
        .columns([
            "creator_id",
            "assignee_id",
            "scope",
            "title",
            "description",
            "state",
            "due_at",
            "time_zone",
            "source_message_id",
            "client_id",
            "request_payload",
        ])
        .values_panic([
            crate::invoice_repository::builder::auth_uid(),
            uuid(task.target),
            Expr::Constant("operations".into()),
            Expr::val(task.title),
            Expr::val(task.description),
            Expr::Constant("open".into()),
            Expr::val(task.due.to_owned())
                .cast_as("text")
                .cast_as("timestamptz"),
            Expr::val(task.zone.to_owned()),
            Expr::Constant(None::<String>.into()),
            uuid(client),
            json(task.payload),
        ])
        .returning(Query::returning().column("id"));
    business_write(
        write,
        business("work_tasks", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}
pub(super) async fn create(db: &mut PgConnection, task: Followup<'_>) -> Result<String> {
    let (sql, args) = statement(&followup(task, &super::request_keys::fresh()?));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

fn review_query(run: &str, token: String, items: String, tasks: String) -> WithQuery {
    // The insert-only review view does not grant SELECT on course_run_id.
    let mut write = Query::insert();
    write
        .into_table(("private", "progress_make_review"))
        .columns([
            "course_run_id",
            "reviewed_by",
            "review_token",
            "exceptions",
            "followups",
        ])
        .values_panic([
            uuid(run),
            crate::invoice_repository::builder::auth_uid(),
            Expr::val(token),
            json(items),
            json(tasks),
        ])
        .returning(Query::returning().expr(Expr::val(1_i32)));
    state_write_for(write, "course.closeout_changed", uuid(run), None)
}
pub(super) async fn review(
    db: &mut PgConnection,
    run: &str,
    token: String,
    items: String,
    tasks: String,
) -> Result<()> {
    let (sql, args) = statement(&review_query(run, token, items, tasks));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[derive(Default)]
pub(super) struct Template {
    pub title: String,
    pub shared: bool,
    pub archived: bool,
    pub items: String,
}
fn template(key: &str, t: Template, next: Option<i32>) -> WithQuery {
    template_query(
        ("private", "workflow_template_write_row"),
        Some(key),
        t,
        next,
    )
}
fn template_query(
    table: (&'static str, &'static str),
    key: Option<&str>,
    t: Template,
    next: Option<i32>,
) -> WithQuery {
    let mut events = business(
        "work_task_templates",
        if next.is_some() { "updated" } else { "created" },
        Expr::col(("c", "id")),
    );
    events.and_where(Expr::col(("c", "shared")));
    let result = Some(Query::select().expr(text("id")).column("version").take());
    if let Some(version) = next {
        let Some(key) = key else {
            panic!("template update id");
        };
        // A successful compare-and-set always changes the version.
        let write = Query::update()
            .table(table)
            .value("title", t.title)
            .value("shared", t.shared)
            .value("archived", t.archived)
            .value("items", json(t.items))
            .value("version", version)
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(version - 1))
            .returning(Query::returning().columns(["id", "version", "shared"]))
            .take();
        business_write(write, events, result)
    } else {
        let mut write = Query::insert();
        let mut columns = vec!["creator_id", "title", "shared", "archived", "items"];
        let mut values = vec![
            crate::invoice_repository::builder::auth_uid(),
            Expr::val(t.title),
            Expr::val(t.shared),
            Expr::val(t.archived),
            json(t.items),
        ];
        if let Some(key) = key {
            columns.insert(0, "id");
            values.insert(0, uuid(key));
        }
        write
            .into_table(table)
            .columns(columns)
            .values_panic(values)
            .returning(Query::returning().columns(["id", "version", "shared"]));
        business_write(write, events, result)
    }
}
pub(super) async fn save(
    db: &mut PgConnection,
    key: &str,
    t: Template,
    next: Option<i32>,
) -> Result<(String, i32)> {
    let (sql, args) = statement(&template(key, t, next));
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Conflict)
}
fn plan_query(t: Template, update: Option<(&str, i32)>) -> WithQuery {
    let (key, next) = update.unzip();
    template_query(("private", "plan_ops_workflow"), key, t, next)
}
pub(super) async fn save_plan(
    db: &mut PgConnection,
    t: Template,
    update: Option<(&str, i32)>,
) -> Result<String> {
    let (sql, args) = statement(&plan_query(t, update));
    sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Conflict)
}
static SQL: LazyLock<[String; 7]> = LazyLock::new(|| {
    [
        pin_query(0),
        followup(Followup::default(), ""),
        template("", Template::default(), None),
        template("", Template::default(), Some(1)),
        review_query("", "".into(), "".into(), "".into()),
        plan_query(Template::default(), None),
        plan_query(Template::default(), Some(("", 1))),
    ]
    .map(wire)
});
static QUERIES: LazyLock<[&str; 7]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
pub fn policy_pin_statements() -> &'static [&'static str] {
    &QUERIES[..1]
}
pub fn closeout_statements() -> &'static [&'static str] {
    &QUERIES[4..5]
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn workflow_hooks() -> &'static [Hook] {
    static LIST: LazyLock<[Hook; 4]> = LazyLock::new(|| {
        [
            (
                "public.course_enrolments",
                "course_run_id",
                "all",
                policy_pin_statements(),
            ),
            (
                "private.work_tasks",
                "id",
                "operations_task",
                &QUERIES[1..2],
            ),
            (
                "private.work_task_templates",
                "id",
                "shared_template",
                &QUERIES[2..4],
            ),
            (
                "private.work_task_templates",
                "id",
                "shared_template",
                &QUERIES[5..7],
            ),
        ]
    });
    &*LIST
}

#[test]
fn signed_projections_are_independent_of_input() {
    let value = Template {
        title: "sensitive".into(),
        items: "[]".into(),
        shared: true,
        archived: true,
    };
    assert_eq!(
        wire(plan_query(Template::default(), Some(("hidden", 12)))),
        QUERIES[6]
    );
    assert_eq!(wire(template("hidden", value, Some(12))), QUERIES[3]);
    assert_eq!(wire(pin_query(8)), policy_pin_statements()[0]);
    assert_eq!(
        wire(review_query(
            "hidden",
            "token".into(),
            "[]".into(),
            "{}".into()
        )),
        closeout_statements()[0]
    );
}
