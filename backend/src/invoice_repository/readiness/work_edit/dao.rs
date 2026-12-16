use super::super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use crate::invoice_repository::readiness::activity_dao::{business, business_write, wire};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, WithQuery};
use std::sync::LazyLock;

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<(String, bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["jobs", "staff"])
            .from(("private", "work_actor")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn source_exists(db: &mut PgConnection, key: &str) -> Result<bool> {
    let select = Query::select()
        .column("id")
        .from(("private", "work_edit_sources"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(select)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn person_exists(db: &mut PgConnection, key: &str) -> Result<bool> {
    let select = Query::select()
        .column("id")
        .from(("private", "work_edit_people"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(select)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn lock_profile(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "work_edit_profile"))
            .lock_shared(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn lock_task(db: &mut PgConnection, key: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "work_edit_tasks"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn lock_creator(db: &mut PgConnection, me: &str) -> Result<()> {
    let hash = Func::cust("hashtextextended")
        .arg(format!("task:{me}"))
        .arg(0_i64);
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn existing(
    db: &mut PgConnection,
    client: &str,
) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("request_payload"), "request_payload")
            .from(("private", "work_edit_tasks"))
            .and_where(Expr::col("creator_id").eq(Func::cust("auth.uid")))
            .and_where(Expr::col("client_id").eq(uuid(client))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn history(
    db: &mut PgConnection,
    key: &str,
    before: Option<String>,
    after: String,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "work_edit_history"))
            .columns(["task_id", "actor_id", "before_state", "after_state"])
            .values_panic([
                uuid(key),
                Func::cust("auth.uid").into(),
                Expr::val(before).cast_as("text").cast_as("jsonb"),
                Expr::val(after).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn update_notice(
    db: &mut PgConnection,
    target: &str,
    key: &str,
    created: String,
) -> Result<u64> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "work_edit_notice"))
            .values([
                (
                    "created_at",
                    Expr::val(created).cast_as("text").cast_as("timestamptz"),
                ),
                ("read_at", Expr::null()),
            ])
            .and_where(Expr::col("user_id").eq(uuid(target)))
            .and_where(Expr::col("resource_id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn task(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let mut query = Query::select();
    for column in [
        "id",
        "due_at",
        "creator_id",
        "assignee_id",
        "source_message_id",
        "room_id",
        "created_at",
        "updated_at",
    ] {
        query.expr_as(text(column), column);
    }
    let (sql, args) = statement(
        query
            .columns([
                "title",
                "description",
                "scope",
                "state",
                "time_zone",
                "version",
                "display_name",
            ])
            .from(("private", "work_visible"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) struct TaskFields<'a> {
    pub(super) title: &'a str,
    pub(super) description: String,
    pub(super) state: String,
    pub(super) due: Option<String>,
    pub(super) time_zone: String,
    pub(super) scope: String,
    pub(super) target: &'a str,
}
fn update(key: &str, f: TaskFields<'_>, version: i32, now: String) -> WithQuery {
    let write = Query::update()
        .table(("private", "work_edit_tasks"))
        .value("title", f.title.to_owned())
        .value("description", f.description)
        .value("state", f.state)
        .value(
            "due_at",
            Expr::val(f.due).cast_as("text").cast_as("timestamptz"),
        )
        .value("time_zone", f.time_zone)
        .value("scope", f.scope)
        .value("assignee_id", uuid(f.target))
        .value("version", version)
        .value(
            "updated_at",
            Expr::val(now).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("id").eq(uuid(key)))
        .returning_all()
        .take();
    let mut events = business("work_tasks", "updated", Expr::col(("c", "id")));
    // Compare the entire restricted-view row, except the two clock fields
    // excluded by the existing journal contract.
    let comparable = |row| {
        Expr::from(Func::cust("to_jsonb").arg(Expr::col(row))).sub(
            Expr::val(vec!["updated_at".to_owned(), "last_seen_at".to_owned()]).cast_as("text[]"),
        )
    };
    let current = comparable("c");
    let previous = comparable("previous");
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", "work_edit_tasks"),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .and_where(
            current
                .clone()
                .ne(previous.clone())
                .or(current
                    .clone()
                    .is_null()
                    .and(previous.clone().is_not_null()))
                .or(current.is_not_null().and(previous.is_null())),
        )
        .and_where(Expr::col(("c", "scope")).eq(Expr::Constant("operations".into())));
    business_write(write, events, Some(Query::select().column("id").take()))
}

pub(super) async fn update_task(
    db: &mut PgConnection,
    key: &str,
    f: TaskFields<'_>,
    version: i32,
    now: String,
) -> Result<bool> {
    let (sql, args) = statement(&update(key, f, version, now));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn create(f: TaskFields<'_>, source: Option<String>, client: String, payload: String) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "work_edit_tasks"))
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
            Func::cust("auth.uid").into(),
            uuid(f.target),
            Expr::val(f.scope),
            Expr::val(f.title.to_owned()),
            Expr::val(f.description),
            Expr::val(f.state),
            Expr::val(f.due).cast_as("text").cast_as("timestamptz"),
            Expr::val(f.time_zone),
            Expr::val(source).cast_as("text").cast_as("uuid"),
            uuid(&client),
            Expr::val(payload).cast_as("text").cast_as("jsonb"),
        ])
        .returning(Query::returning().columns(["id", "scope"]))
        .take();
    let mut events = business("work_tasks", "created", Expr::col(("c", "id")));
    events.and_where(Expr::col(("c", "scope")).eq(Expr::Constant("operations".into())));
    business_write(write, events, Some(Query::select().expr(text("id")).take()))
}

pub(super) async fn create_task(
    db: &mut PgConnection,
    f: TaskFields<'_>,
    source: Option<String>,
    client: String,
    payload: String,
) -> Result<String> {
    let (sql, args) = statement(&create(f, source, client, payload));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(in crate::invoice_repository) fn signatures() -> &'static [&'static str] {
    fn fields() -> TaskFields<'static> {
        TaskFields {
            title: "",
            description: String::new(),
            state: String::new(),
            due: None,
            time_zone: String::new(),
            scope: String::new(),
            target: "",
        }
    }
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [
            wire(update("", fields(), 0, String::new())),
            wire(create(fields(), None, String::new(), String::new())),
        ]
    });
    static LIST: LazyLock<[&str; 2]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    &*LIST
}
