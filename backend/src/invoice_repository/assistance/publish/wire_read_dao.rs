//! Bound publication lookups and replay receipts.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn revision(
    db: &mut PgConnection,
    draft: &str,
    key: &str,
) -> Result<Option<(Vec<String>, bool, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("audience_roles")
            .column("important")
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "assist_revisions"))
            .and_where(Expr::col("id").eq(uuid(draft)))
            .and_where(Expr::col("announcement_id").eq(uuid(key))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn prior(
    db: &mut PgConnection,
    token: &str,
    signature: &str,
) -> Result<Option<(bool, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(
                Expr::col("payload").eq(Expr::val(signature.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb")),
            )
            .expr(text("result"))
            .from(("private", "assist_edit_requests"))
            .and_where(Expr::col("request_id").eq(uuid(token))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

fn create_statement() -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::Func;

    let write = Query::insert()
        .into_table(("private", "assist_edit_notices"))
        .columns(["created_by"])
        .values_panic([Func::cust("auth.uid").into()])
        .returning(Query::returning().exprs([Expr::col("id")]))
        .take();
    let events = business("portal_announcements", "created", Expr::col(("c", "id")));
    business_write(write, events, Some(Query::select().expr(text("id")).take()))
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

fn revision_statement(
    key: &str,
    version: i32,
    title_de: &str,
    title_en: &str,
    body_de: &str,
    body_en: &str,
    important: bool,
    roles: Vec<String>,
    starts: String,
    ends: String,
    zone: String,
) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::Func;
    let write = Query::insert()
        .into_table(("private", "assist_edit_revisions"))
        .columns([
            "announcement_id",
            "revision",
            "title_de",
            "title_en",
            "body_de",
            "body_en",
            "important",
            "audience_roles",
            "starts_at",
            "ends_at",
            "time_zone",
            "created_by",
        ])
        .values_panic([
            uuid(key),
            version.into(),
            title_de.into(),
            title_en.into(),
            body_de.into(),
            body_en.into(),
            important.into(),
            roles.into(),
            Expr::val(starts)
                .cast_as("text")
                .cast_as("timestamptz"),
            Expr::val(ends)
                .cast_as("text")
                .cast_as("timestamptz"),
            zone.into(),
            Func::cust("auth.uid").into(),
        ])
        .returning(Query::returning().exprs([text("id")]))
        .take();
    let events = business(
        "announcement_revisions",
        "created",
        Expr::col(("c", "id")).cast_as("uuid"),
    );
    business_write(write, events, Some(Query::select().expr(text("id")).take()))
}

fn publication_statement(draft: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::Func;
    let write = Query::insert()
        .into_table(("private", "assist_edit_publications"))
        .columns(["revision_id", "published_by"])
        .values_panic([uuid(draft), Func::cust("auth.uid").into()])
        .returning(Query::returning().exprs([Expr::Constant("1".into())]))
        .take();
    let events = business("announcement_publications", "created", uuid(draft));
    business_write(write, events, None)
}

pub(super) async fn save_revision(
    db: &mut PgConnection,
    key: &str,
    version: i32,
    title_de: &str,
    title_en: &str,
    body_de: &str,
    body_en: &str,
    important: bool,
    roles: Vec<String>,
    starts: String,
    ends: String,
    zone: String,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&revision_statement(
        key, version, title_de, title_en, body_de, body_en, important, roles, starts, ends, zone,
    ));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn publish_revision(
    db: &mut PgConnection,
    draft: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&publication_statement(draft));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

// The version predicate and activity insert share the caller's transaction.
fn update_publication_statement(
    draft: &str,
    key: &str,
    next: i32,
    version: i32,
    now: String,
) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    let write = Query::update()
        .table(("private", "assist_edit_notices"))
        .value("published_revision_id", uuid(draft))
        .value("version", next)
        .value(
            "updated_at",
            Expr::val(now).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("version").eq(version))
        .returning(Query::returning().exprs([Expr::col("id")]))
        .take();
    let events = business("portal_announcements", "updated", Expr::col(("c", "id")));
    business_write(write, events, None)
}

pub(super) async fn update_publication(
    db: &mut PgConnection,
    draft: &str,
    key: &str,
    next: i32,
    version: i32,
    now: String,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(&update_publication_statement(
        draft, key, next, version, now,
    ));
    sqlx::query_with(sql, args).execute(db).await
}
pub fn announcement_activity_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;

    use crate::invoice_repository::activity_dao::wire;
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        [
            wire(create_statement()),
            wire(revision_statement(
                "",
                0,
                "",
                "",
                "",
                "",
                false,
                vec![],
                String::new(),
                String::new(),
                String::new(),
            )),
            wire(publication_statement("")),
            wire(update_publication_statement("", "", 0, 0, String::new())),
        ]
    });
    static ANNOUNCEMENTS: LazyLock<[&str; 2]> =
        LazyLock::new(|| [SQL[0].as_str(), SQL[3].as_str()]);
    static REVISIONS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL[1].as_str()]);
    static PUBLICATIONS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL[2].as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 3]> = LazyLock::new(|| {
        [
            ("private.portal_announcements", "id", "all", &*ANNOUNCEMENTS),
            ("private.announcement_revisions", "id", "all", &*REVISIONS),
            (
                "private.announcement_publications",
                "revision_id",
                "all",
                &*PUBLICATIONS,
            ),
        ]
    });
    &*HOOKS
}

pub(super) async fn create(db: &mut PgConnection) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&create_statement());
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

/// Compare the complete prior public projection for the activity journal.
fn archive_state_statement(
    key: &str,
    next: i32,
    archived: bool,
    now: String,
) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};

    let timestamp = Expr::val(now).cast_as("text").cast_as("timestamptz");
    let archive_time = if archived {
        timestamp.clone()
    } else {
        Expr::Constant("NULL".into())
    };
    let write = Query::update()
        .table(("private", "assist_edit_notices"))
        .value("archived_at", archive_time)
        .value("updated_at", timestamp)
        .value("version", next)
        .and_where(Expr::col("id").eq(uuid(key)))
        .returning_all()
        .take();
    let mut events = business("portal_announcements", "updated", Expr::col(("c", "id")));
    let comparable = |row| {
        Expr::from(sea_query::Func::cust("pg_catalog.to_jsonb").arg(Expr::col(row))).sub(
            Expr::val(vec!["updated_at".to_owned(), "last_seen_at".to_owned()]).cast_as("text[]"),
        )
    };
    let current = comparable("c");
    let previous = comparable("previous");
    events
        .join_as(
            sea_query::JoinType::LeftJoin,
            ("private", "portal_announcements"),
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
        );
    business_write(
        write,
        events,
        Some(Query::select().column(sea_query::Asterisk).take()),
    )
}

/// Archive and recovery retain distinct timestamp assignments. The caller
/// checks the version while holding the lock acquired before this write.
pub(super) async fn archive_state(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    archived: bool,
    now: String,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&archive_state_statement(key, next, archived, now));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

/// Expose both runtime statements for the reader's portal announcement grant.
pub fn announcement_archive_activity_hooks() -> &'static [ActivityHook] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;

    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [
            wire(archive_state_statement("", 0, true, String::new())),
            wire(archive_state_statement("", 0, false, String::new())),
        ]
    });
    static STATEMENTS: LazyLock<[&str; 2]> = LazyLock::new(|| [SQL[0].as_str(), SQL[1].as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("private.portal_announcements", "id", "all", &*STATEMENTS)]);
    &*HOOKS
}
