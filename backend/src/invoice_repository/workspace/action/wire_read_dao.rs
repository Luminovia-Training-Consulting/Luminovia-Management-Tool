use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn locked(column: &'static str, table: &'static str, id: &str, version: i32) -> SelectStatement {
    Query::select()
        .column(column)
        .from(("private", table))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("version").eq(version))
        .lock_exclusive()
        .to_owned()
}

pub(super) async fn preparation(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<Option<bool>> {
    let (sql, args) = statement(&locked("done", "ws_edit_preparation", id, version));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn answer(
    db: &mut PgConnection,
    id: &str,
    version: i32,
) -> Result<Option<Option<String>>> {
    let (sql, args) = statement(&locked("answer", "ws_edit_questions", id, version));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn file(db: &mut PgConnection, id: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "ws_files"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("hidden").not()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn version(db: &mut PgConnection, feedback: bool) -> Result<Option<i32>> {
    let table = if feedback {
        "ws_edit_feedback"
    } else {
        "ws_edit_notes"
    };
    let (sql, args) = statement(Query::select().column("version").from(("private", table)));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn update_feedback(
    db: &mut PgConnection,
    rating: i32,
    comment: &str,
    next: i32,
    current: i32,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ws_edit_feedback"))
            .value("rating", rating)
            .value("comment", comment.to_owned())
            .value("version", next)
            .and_where(Expr::col("version").eq(current))
            .returning_col("version"),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn insert_feedback(
    db: &mut PgConnection,
    run: &str,
    kind: &str,
    rating: i32,
    comment: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_feedback"))
            .columns(["run_id", "user_id", "kind", "rating", "comment"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::val(kind.to_owned()),
                Expr::val(rating),
                Expr::val(comment.to_owned()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn update_note(
    db: &mut PgConnection,
    note: &str,
    next: i32,
    current: i32,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ws_edit_notes"))
            .value("body", note.to_owned())
            .value("version", next)
            .and_where(Expr::col("version").eq(current))
            .returning_col("version"),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn insert_note(db: &mut PgConnection, run: &str, note: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_notes"))
            .columns(["run_id", "user_id", "body"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::val(note.to_owned()),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn insert_question(
    db: &mut PgConnection,
    run: &str,
    body: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_questions"))
            .columns(["run_id", "author_id", "body"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::val(body.to_owned()),
            ])
            .returning(Query::returning().expr(Expr::col("id").cast_as("text"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

fn create_settings_query(run: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::business;
    use sea_query::{CommonTableExpression, WithQuery};

    let existing = Query::select()
        .expr(Expr::Constant(1_i32.into()))
        .from(("private", "ws_edit_settings"))
        .take();
    let source = Query::select()
        .expr(uuid(run))
        .and_where(Expr::not_exists(existing))
        .take();
    let mut write = Query::insert();
    write
        .into_table(("private", "ws_edit_settings"))
        .columns(["run_id"])
        .select_from(source)
        .expect("one settings column")
        .returning(Query::returning().expr(uuid(run)));

    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").column("target").query(write);
    let mut transition = Query::insert();
    transition
        .into_table(("private", "command_transitions"))
        .columns(["actor_id", "action", "resource_id"])
        .select_from(
            Query::select()
                .expr(Func::cust("auth.uid"))
                .expr(Expr::Constant("course.contact_changed".into()))
                .expr(Expr::col("target"))
                .from("changed")
                .take(),
        )
        .expect("three transition columns");
    let mut notified = CommonTableExpression::new();
    notified.table_name("notified").query(transition);
    let mut events = Query::insert();
    events
        .into_table(("private", "command_business_activity"))
        .columns(["actor_id", "action", "resource_id", "resource_kind"])
        .select_from(business(
            "course_workspace_settings",
            "created",
            Expr::col(("c", "target")),
        ))
        .expect("four activity columns");
    let mut query = WithQuery::new();
    query.cte(changed).cte(notified).query(events);
    query
}

pub(super) fn create_settings_sql() -> String {
    statement(&create_settings_query(
        "00000000-0000-0000-0000-000000000000",
    ))
    .0
    .0
}

pub(super) async fn create_settings(db: &mut PgConnection, run: &str) -> Result<()> {
    let (sql, args) = statement(&create_settings_query(run));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn contact_difference(query: &mut sea_query::SelectStatement) {
    use sea_query::JoinType;
    let a = Expr::col(("c", "contact_id"));
    let b = Expr::col(("p", "contact_id"));
    let different = a
        .clone()
        .ne(b.clone())
        .or(a.clone().is_null().and(b.clone().is_not_null()))
        .or(a.is_not_null().and(b.is_null()));
    query
        .join_as(
            JoinType::InnerJoin,
            ("private", "ws_edit_settings"),
            "p",
            Expr::col(("c", "run_id")).equals(("p", "run_id")),
        )
        .and_where(different);
}

fn update_settings_query(contact: Option<&str>, expected: i32, next: i32) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::{CommonTableExpression, SelectStatement};

    let write = Query::update()
        .table(("private", "ws_edit_settings"))
        .value(
            "contact_id",
            Expr::val(contact.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        )
        .value("version", next)
        .and_where(Expr::col("version").eq(expected))
        .returning(Query::returning().columns(["version", "run_id", "contact_id"]))
        .take();
    let events = business(
        "course_workspace_settings",
        "updated",
        Expr::col(("c", "run_id")),
    );
    let result = Query::select().column("version").take();
    let mut query = business_write(write, events, Some(result));
    let mut source: SelectStatement = Query::select()
        .expr(Func::cust("auth.uid"))
        .expr(Expr::Constant("course.contact_changed".into()))
        .expr(Expr::col(("c", "run_id")))
        .from_as("changed", "c")
        .take();
    contact_difference(&mut source);
    let mut transition = Query::insert();
    transition
        .into_table(("private", "command_transitions"))
        .columns(["actor_id", "action", "resource_id"])
        .select_from(source)
        .expect("three transition columns");
    let mut notified = CommonTableExpression::new();
    notified.table_name("notified").query(transition);
    query.cte(notified);
    query
}

pub(super) fn update_settings_sql() -> String {
    statement(&update_settings_query(None, 0, 1)).0.0
}

pub(super) async fn update_settings(
    db: &mut PgConnection,
    contact: Option<&str>,
    expected: i32,
    next: i32,
) -> Result<bool> {
    let (sql, args) = statement(&update_settings_query(contact, expected, next));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
