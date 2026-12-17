use super::{PgConnection, Result};
use crate::invoice_repository::activity_dao::{business, business_write, wire};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Keyword, Query, WithQuery};
use std::sync::LazyLock;

pub(super) async fn settings(db: &mut PgConnection) -> Result<Option<(i32, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .column("revision")
            .expr_as(text("settings"), "settings")
            .from(("private", "academy_customer_mutate_settings")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn contact(db: &mut PgConnection) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .column("available")
            .from(("private", "academy_customer_contact")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn save(
    db: &mut PgConnection,
    org: &str,
    revision: i32,
    wire: String,
    exists: bool,
) -> Result<()> {
    let query = if exists {
        update(revision, &wire)
    } else {
        create(org, revision, &wire)
    };
    let (sql, args) = statement(&query);
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(super::super::CONFLICT);
    }
    crate::invoice_repository::journal_dao::academy_customer_mutate_audit(db, org).await?;
    Ok(())
}

fn update(revision: i32, settings: &str) -> WithQuery {
    let query = Query::update()
        .table(("private", "academy_customer_mutate_settings"))
        .value("revision", revision)
        .value(
            "settings",
            Expr::val(settings.to_owned())
                .cast_as("text")
                .cast_as("jsonb"),
        )
        // Save is reached only for a changed document with a checked next revision.
        .and_where(Expr::col("revision").eq(revision - 1))
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    let event = business(
        "academy_customer_settings",
        "updated",
        Expr::Keyword(Keyword::Null).cast_as("uuid"),
    );
    business_write(query, event, None)
}
fn create(org: &str, revision: i32, settings: &str) -> WithQuery {
    let mut insert = Query::insert();
    insert
        .into_table(("private", "academy_customer_mutate_settings"))
        .columns(["organisation_id", "revision", "settings"])
        .values_panic([
            Expr::val(org.to_owned()).cast_as("text").cast_as("uuid"),
            Expr::val(revision),
            Expr::val(settings.to_owned())
                .cast_as("text")
                .cast_as("jsonb"),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())));
    business_write(
        insert,
        business(
            "academy_customer_settings",
            "created",
            Expr::Keyword(Keyword::Null).cast_as("uuid"),
        ),
        None,
    )
}

pub fn academy_customer_settings_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| [wire(create("", 0, "")), wire(update(0, ""))]);
    static STATEMENTS: LazyLock<[&str; 2]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("private.academy_customer_settings", "", "all", &*STATEMENTS)]);
    &*HOOKS
}
