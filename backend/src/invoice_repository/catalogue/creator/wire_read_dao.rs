use crate::invoice_repository::activity_dao::{business, business_write, wire};
use crate::invoice_repository::builder;
use sea_query::{Condition, Expr, ExprTrait, Query, SelectStatement, WithQuery};
use sqlx::{PgConnection, postgres::PgRow};
use std::sync::LazyLock;

fn copy_query(source: &str, title: &str, target: &str) -> WithQuery {
    let rows = Query::select()
        .expr(builder::uuid(target))
        .expr(Expr::val(title.to_owned()))
        .columns([
            "description",
            "syllabus",
            "prerequisites",
            "building_block_id",
            "building_block_source_id",
            "owner_organisation_id",
            "exam_required",
        ])
        .from(("private", "creator_copy_templates"))
        .and_where(Expr::col("id").eq(builder::uuid(source)))
        .take();
    let write = Query::insert()
        .into_table(("private", "creator_copy_templates"))
        .columns([
            "id",
            "title",
            "description",
            "syllabus",
            "prerequisites",
            "building_block_id",
            "building_block_source_id",
            "owner_organisation_id",
            "exam_required",
        ])
        .select_from(rows)
        .expect("fixed template copy fields")
        .returning(Query::returning().column("id"))
        .take();
    business_write(
        write,
        business("course_templates", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(builder::text("id")).take()),
    )
}

pub(super) async fn copy_template(
    db: &mut PgConnection,
    source: &str,
    title: &str,
    target: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = builder::statement(&copy_query(source, title, target));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn creator_copy_hooks() -> &'static [Hook] {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(copy_query("", "", "")));
    static QUERIES: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.course_templates", "id", "all", &*QUERIES)]);
    &*HOOKS
}

fn projection(table: &'static str, columns: &[&'static str]) -> SelectStatement {
    let mut query = Query::select();
    for column in columns {
        query.column(*column);
    }
    query.from(("private", table));
    query.to_owned()
}

fn candidates(key: &str, version: i32) -> SelectStatement {
    projection("creator_edit_drafts", &[])
        .expr_as(builder::text("id"), "id")
        .expr_as(builder::text("updated_at"), "updated_at")
        .cond_where(
            Condition::all()
                .add(Expr::col("enquiry_id").eq(builder::uuid(key)))
                .add(Expr::col("enquiry_version").eq(version))
                .add(Expr::col("state").eq(Expr::Constant("editing".into()))),
        )
        .to_owned()
}

fn discarded(key: &str) -> SelectStatement {
    projection("creator_edit_drafts", &["revision"])
        .expr_as(builder::text("updated_at"), "updated_at")
        .expr_as(builder::text("enquiry_id"), "enquiry_id")
        .cond_where(
            Condition::all()
                .add(Expr::col("id").eq(builder::uuid(key)))
                .add(Expr::col("state").eq(Expr::Constant("discarded".into()))),
        )
        .to_owned()
}

pub(super) async fn read_candidates(
    db: &mut PgConnection,
    key: &str,
    version: i32,
    mut visit: impl FnMut(PgRow) -> super::super::Result<()>,
) -> super::super::Result<()> {
    let (sql, args) = builder::statement(&candidates(key, version));
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}
pub(super) async fn read_discarded(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = builder::statement(&discarded(key));
    sqlx::query_with(sql, args).fetch_optional(db).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_copy_binds_inputs_and_journals_returned_id() {
        let query = wire(copy_query("source-secret", "title-secret", "target-secret"));
        assert_eq!(query, creator_copy_hooks()[0].3[0]);
        assert!(!query.contains("source-secret"));
        assert!(!query.contains("title-secret"));
        assert!(!query.contains("target-secret"));
        assert!(query.contains("activity.course_templates.created"));
        assert!(query.contains("\"private\".\"creator_copy_templates\""));
        assert!(query.contains("$1"));
        assert!(query.contains("$2"));
        assert!(query.contains("$3"));
    }
    #[test]
    fn candidate_values_are_bound() {
        let (sql, _) = builder::statement(&candidates("untrusted-key", 123));
        assert!(!sql.0.contains("untrusted-key"));
        assert!(!sql.0.contains("123"));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains("$2"));
        assert!(sql.0.contains("'editing'"));
    }
}

pub(super) async fn company_receipt(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = builder::statement(
        projection("creator_rows", &[])
            .expr(builder::text("course_organisation"))
            .cond_where(
                Condition::all()
                    .add(Expr::col("id").eq(builder::uuid(key)))
                    .add(Expr::col("state").ne(Expr::Constant("discarded".into())))
                    .add(
                        Condition::any()
                            .add(Expr::col("state").eq(Expr::Constant("editing".into())))
                            .add(Expr::col("course_run_id").is_not_null()),
                    ),
            ),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn jobs_actor(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) =
        builder::statement(projection("editor_actor", &["jobs"]).and_where(Expr::col("jobs")));
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn intake_run(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = builder::statement(
        projection("intake_write_rows", &[])
            .expr(builder::text("course_run_id"))
            .and_where(Expr::col("course_run_id").is_not_null()),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
