use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn slots(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("starts_at").cast_as("text"))
            .expr(Expr::col("ends_at").cast_as("text"))
            .expr(Expr::col("config").cast_as("text"))
            .from(("private", "copy_slots"))
            .order_by_expr(Expr::col("starts_at").cast_as("timestamptz"), Order::Asc)
            .order_by("id", Order::Asc)
            .limit(61),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

// Expand both arrays together in PostgreSQL so each session receives its
// corresponding configuration in one atomic insert.
pub(super) async fn insert_overrides(
    db: &mut PgConnection,
    ids: &[String],
    configs: Vec<String>,
) -> Result<u64, sqlx::Error> {
    let rows = Query::select()
        .expr(
            Expr::from(
                Func::cust("pg_catalog.unnest").arg(Expr::val(ids.to_vec()).cast_as("text[]")),
            )
            .cast_as("uuid"),
        )
        .expr(
            Expr::from(Func::cust("pg_catalog.unnest").arg(Expr::val(configs).cast_as("text[]")))
                .cast_as("jsonb"),
        )
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "copy_write_overrides"))
            .columns(["course_session_id", "config"])
            .select_from(rows)
            .expect("fixed override projection"),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{text, uuid},
};
use sea_query::WithQuery;
use std::sync::LazyLock;

fn template_statement(title: &str, org: Option<&str>, source: Option<&str>) -> WithQuery {
    let write = if let Some(source) = source {
        let rows = Query::select()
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
            .from(("private", "copy_write_templates"))
            .and_where(Expr::col("id").eq(uuid(source)))
            .take();
        Query::insert()
            .into_table(("private", "copy_write_templates"))
            .columns([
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
            .take()
    } else {
        Query::insert()
            .into_table(("private", "copy_write_templates"))
            .columns(["title", "owner_organisation_id"])
            .values_panic([
                Expr::val(title.to_owned()),
                Expr::val(org.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
            ])
            .returning(Query::returning().column("id"))
            .take()
    };
    business_write(
        write,
        business("course_templates", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}

pub(super) async fn create_template(
    db: &mut PgConnection,
    title: &str,
    org: Option<&str>,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&template_statement(title, org, None));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn copy_template(
    db: &mut PgConnection,
    source: &str,
    title: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&template_statement(title, None, Some(source)));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn copy_template_hooks() -> &'static [Hook] {
    static VALUES: LazyLock<String> = LazyLock::new(|| wire(template_statement("", None, None)));
    static SELECT: LazyLock<String> =
        LazyLock::new(|| wire(template_statement("", None, Some(""))));
    static SQL: LazyLock<[&str; 2]> = LazyLock::new(|| [VALUES.as_str(), SELECT.as_str()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.course_templates", "id", "all", &*SQL)]);
    &*HOOKS
}
