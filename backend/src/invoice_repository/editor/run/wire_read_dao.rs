//! Read the template facts used by the run editor.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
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
            uuid(run),
            Expr::Constant(true.into()),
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

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn exam_activity_hooks() -> &'static [ActivityHook] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;

    static SQL: LazyLock<String> = LazyLock::new(|| wire(exam_statement("")));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("private.course_exam_settings", "run_id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn create_exam(db: &mut PgConnection, run: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&exam_statement(run));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
