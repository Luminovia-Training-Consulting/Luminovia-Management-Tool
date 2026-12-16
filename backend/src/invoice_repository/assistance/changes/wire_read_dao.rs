//! Signed support message insertion and its business activity.
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, UpdateStatement, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

fn message_query(key: &str, body: &str, internal: bool) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "assist_update_messages"))
        .columns(["ticket_id", "author_id", "body", "internal"])
        .values_panic([
            uuid(key),
            Func::cust("auth.uid").into(),
            Expr::val(body.to_owned()),
            Expr::val(internal),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())));
    business_write(
        write,
        business("support_messages", "created", uuid(key)),
        None,
    )
}

pub(super) async fn message(
    db: &mut PgConnection,
    key: &str,
    body: &str,
    internal: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&message_query(key, body, internal));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn message_statement() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(message_query("", "", false)));
    &SQL
}

// Compare the returned row with the same restricted view's statement snapshot.
// The journal excludes operational timestamps and records only actual changes.
fn manager_write(mut write: UpdateStatement) -> WithQuery {
    write.returning_all();
    let fields = |alias: &'static str| {
        Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col(alias)))
            .sub(Expr::Constant("updated_at".into()).cast_as("text"))
            .sub(Expr::Constant("last_seen_at".into()).cast_as("text"))
    };
    let mut events = business("support_tickets", "updated", Expr::col(("c", "id")));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", "assist_update_manager"),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .and_where(
            Expr::col(("previous", "id"))
                .is_null()
                .or(fields("c").ne(fields("previous"))),
        );
    business_write(
        write,
        events,
        Some(Query::select().expr(Expr::Constant(1.into())).take()),
    )
}

fn assign_query(assignee: Option<&str>, key: &str) -> WithQuery {
    let mut write = Query::update();
    write
        .table(("private", "assist_update_manager"))
        .value(
            "assigned_to",
            Expr::val(assignee.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        )
        .and_where(Expr::col("id").eq(uuid(key)));
    manager_write(write.take())
}

fn priority_query(priority: &str, key: &str) -> WithQuery {
    let mut write = Query::update();
    write
        .table(("private", "assist_update_manager"))
        .value("priority", Expr::val(priority.to_owned()))
        .and_where(Expr::col("id").eq(uuid(key)));
    manager_write(write.take())
}

pub(super) async fn assign(
    db: &mut PgConnection,
    assignee: Option<&str>,
    key: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&assign_query(assignee, key));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn priority(
    db: &mut PgConnection,
    priority: &str,
    key: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&priority_query(priority, key));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

/// Installer signatures for the two manager mutations, in their original order.
pub fn support_manager_activity_hooks() -> &'static [ActivityHook] {
    static ASSIGN: LazyLock<String> = LazyLock::new(|| wire(assign_query(None, "")));
    static PRIORITY: LazyLock<String> = LazyLock::new(|| wire(priority_query("", "")));
    static COMMANDS: LazyLock<[&str; 2]> = LazyLock::new(|| [ASSIGN.as_str(), PRIORITY.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("private.support_tickets", "id", "all", &*COMMANDS)]);
    &*HOOKS
}

#[test]
fn manager_signatures_are_independent_of_values() {
    let hooks = support_manager_activity_hooks();
    assert_eq!(wire(assign_query(Some("example"), "key")), hooks[0].3[0]);
    assert_eq!(wire(priority_query("urgent", "key")), hooks[0].3[1]);
}

fn ticket_query(
    title: &str,
    description: &str,
    category: &str,
    course: Option<String>,
    claim: Option<String>,
    organisation: Option<String>,
) -> WithQuery {
    let optional_uuid = |value: Option<String>| Expr::val(value).cast_as("text").cast_as("uuid");
    let mut write = Query::insert();
    write
        .into_table(("private", "assist_write_tickets"))
        .columns([
            "requester_id",
            "title",
            "description",
            "category",
            "course_run_id",
            "claim_id",
            "organisation_id",
        ])
        .values_panic([
            Func::cust("auth.uid").into(),
            Expr::val(title.to_owned()),
            Expr::val(description.to_owned()),
            Expr::val(category.to_owned()),
            optional_uuid(course),
            optional_uuid(claim),
            optional_uuid(organisation),
        ])
        .returning(Query::returning().exprs([Expr::col("id")]));
    business_write(
        write,
        business("support_tickets", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}

pub(super) async fn create(
    db: &mut PgConnection,
    title: &str,
    description: &str,
    category: &str,
    course: Option<String>,
    claim: Option<String>,
    organisation: Option<String>,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&ticket_query(
        title,
        description,
        category,
        course,
        claim,
        organisation,
    ));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

fn update_query(key: &str, next: i32, version: i32, at: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "assist_update_ticket"))
        .value("version", next)
        .value(
            "updated_at",
            Expr::val(at.to_owned())
                .cast_as("text")
                .cast_as("timestamptz"),
        )
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("version").eq(version))
        .returning(Query::returning().column("id"))
        .take();
    business_write(
        write,
        business("support_tickets", "updated", Expr::col(("c", "id"))),
        None,
    )
}

pub(super) async fn update(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    version: i32,
    at: &str,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&update_query(key, next, version, at));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn support_activity_hooks() -> &'static [ActivityHook] {
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [message_statement()]);
    static TICKET_SQL: LazyLock<String> =
        LazyLock::new(|| wire(ticket_query("", "", "", None, None, None)));
    static UPDATE_SQL: LazyLock<String> = LazyLock::new(|| wire(update_query("", 0, 0, "")));
    static TICKET_COMMANDS: LazyLock<[&str; 2]> =
        LazyLock::new(|| [TICKET_SQL.as_str(), UPDATE_SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 2]> = LazyLock::new(|| {
        [
            ("private.support_messages", "ticket_id", "all", &*COMMANDS),
            ("private.support_tickets", "id", "all", &*TICKET_COMMANDS),
        ]
    });
    &*HOOKS
}

#[test]
fn signed_message_is_independent_of_input() {
    assert_eq!(
        wire(message_query("example", "O'Brien", true)),
        support_activity_hooks()[0].3[0]
    );
}

#[test]
fn signed_ticket_is_independent_of_input() {
    assert_eq!(
        wire(ticket_query(
            "O'Brien",
            "description",
            "technical",
            Some("example".into()),
            None,
            None
        )),
        support_activity_hooks()[1].3[0]
    );
}

#[test]
fn signed_ticket_update_is_independent_of_input() {
    assert_eq!(
        wire(update_query("example", 2, 1, "2026-01-01")),
        support_activity_hooks()[1].3[1]
    );
}
