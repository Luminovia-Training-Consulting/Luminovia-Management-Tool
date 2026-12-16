//! Scoped run titles used when saving a learning programme.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn titles(
    db: &mut PgConnection,
    org: &str,
    ids: &[String],
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("title")
            .from(("private", "paths_runs_v2"))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .and_where(uuid_set("id", ids)),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn member(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let actor = Query::select()
        .column("person")
        .from(("private", "paths_actor"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "paths_members"))
            .and_where(Expr::col("user_id").eq(Expr::SubQuery(None, Box::new(actor.into()))))
            .and_where(Expr::col("active")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn manager(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let actor = Query::select()
        .column("org")
        .from(("private", "paths_actor"))
        .and_where(Expr::col("writable"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "paths_orgs"))
            .and_where(Expr::col("id").eq(Expr::SubQuery(None, Box::new(actor.into()))))
            .and_where(Expr::col("manager")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
use crate::invoice_repository::activity_dao::{business, business_write, wire};
use sea_query::WithQuery;
use std::sync::LazyLock;

fn create_program_statement(
    pid: &str,
    org: &str,
    title: &str,
    description: &str,
    sequential: bool,
    archived_at: Option<&str>,
) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "path_write_program"))
        .columns([
            "id",
            "organisation_id",
            "title",
            "description",
            "sequential",
            "archived_at",
        ])
        .values_panic([
            uuid(pid),
            uuid(org),
            Expr::val(title.to_owned()),
            Expr::val(description.to_owned()),
            Expr::val(sequential),
            Expr::val(archived_at.map(str::to_owned))
                .cast_as("text")
                .cast_as("timestamptz"),
        ])
        .returning_col("id")
        .take();
    business_write(
        write,
        business("learning_programs", "created", Expr::col(("c", "id"))),
        None,
    )
}

pub(super) async fn create_program(
    db: &mut PgConnection,
    pid: &str,
    org: &str,
    title: &str,
    description: &str,
    sequential: bool,
    archived_at: Option<&str>,
) -> Result<(), Error> {
    let (sql, args) = statement(&create_program_statement(
        pid,
        org,
        title,
        description,
        sequential,
        archived_at,
    ));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub fn path_program_create_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    static SQL: LazyLock<String> =
        LazyLock::new(|| wire(create_program_statement("", "", "", "", false, None)));
    static QUERIES: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("private.learning_programs", "id", "all", &*QUERIES)]);
    &*HOOKS
}
