//! Read the template facts used by the run editor.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, WithQuery};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn template(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("owner_organisation_id"), "owner_organisation_id")
            .column("exam_required")
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .expr_as(
                Expr::col("building_block_id")
                    .is_not_null()
                    .or(Expr::col("building_block_source_id").is_not_null()),
                "from_catalogue",
            )
            .from(("private", "editor_templates"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

fn exam_statement(run: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::Func;

    // The edit view permits INSERT only. Return a constant so the command
    // does not require SELECT privileges on any of its columns.
    let write = Query::insert()
        .into_table(("private", "edit_exam"))
        .columns(["run_id", "required", "updated_by"])
        .values_panic([
            uuid(run).into(),
            Expr::Constant(true.into()).into(),
            Func::cust("auth.uid").into(),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    business_write(
        write,
        business("course_exam_settings", "created", uuid(run)),
        None,
    )
}

pub fn exam_activity_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;

    static SQL: LazyLock<String> = LazyLock::new(|| wire(exam_statement("")));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("private.course_exam_settings", "run_id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn create_exam(db: &mut PgConnection, run: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&exam_statement(run));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn slots_statement(run: &str, starts: Vec<String>, ends: Vec<String>) -> WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};

    let rows = Query::select()
        .expr(uuid(run))
        .expr(
            Expr::from(Func::cust("pg_catalog.unnest").arg(Expr::val(starts).cast_as("text[]")))
                .cast_as("timestamptz"),
        )
        .expr(
            Expr::from(Func::cust("pg_catalog.unnest").arg(Expr::val(ends).cast_as("text[]")))
                .cast_as("timestamptz"),
        )
        .take();
    let write = Query::insert()
        .into_table(("private", "edit_slot"))
        .columns(["course_run_id", "starts_at", "ends_at"])
        .select_from(rows)
        .expect("fixed slot projection")
        .returning(Query::returning().column("id"))
        .take();
    business_write(
        write,
        business("course_sessions", "created", Expr::col("id")),
        None,
    )
}

pub fn slot_activity_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;

    static SQL: LazyLock<String> = LazyLock::new(|| wire(slots_statement("", vec![], vec![])));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("public.course_sessions", "id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn create_slots(
    db: &mut PgConnection,
    run: &str,
    starts: Vec<String>,
    ends: Vec<String>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&slots_statement(run, starts, ends));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
