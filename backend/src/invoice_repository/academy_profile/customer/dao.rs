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
    if exists {
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS)
            .bind(revision).bind(wire).execute(&mut *db).await?;
    } else {
        let (sql, args) = statement(&create(org, revision, &wire));
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    crate::invoice_repository::journal_dao::academy_customer_mutate_audit(db, &org).await?;
    Ok(())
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
    static SQL: LazyLock<String> = LazyLock::new(|| wire(create("", 0, "")));
    static STATEMENTS: LazyLock<[&str; 1]> = LazyLock::new(|| [&SQL]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("private.academy_customer_settings", "", "all", &*STATEMENTS)]);
    &*HOOKS
}
