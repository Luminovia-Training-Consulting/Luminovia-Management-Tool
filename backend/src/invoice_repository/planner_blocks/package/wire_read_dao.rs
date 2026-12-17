use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::PgConnection;

fn scoped(query: &mut SelectStatement, org: &str, source: &str, ids: Vec<String>) {
    query
        .and_where(Expr::col("organisation_id").eq(uuid(org)))
        .and_where(Expr::col("source_key").eq(source))
        .and_where(
            Expr::col("external_id").eq(sea_query::extension::postgres::PgFunc::any(
                Expr::val(ids).cast_as("text[]"),
            )),
        )
        .limit(50001);
}

pub(super) async fn originals(
    db: &mut PgConnection,
    org: &str,
    source: &str,
    ids: Vec<String>,
) -> Result<Vec<(String, String, String)>> {
    let mut query = Query::select();
    query
        .column("external_id")
        .expr(text("job_id"))
        .expr(text("source"))
        .from(("private", "block_originals"));
    scoped(&mut query, org, source, ids);
    let (sql, args) = statement(&query);
    let rows = sqlx::query_as_with::<_, (String, String, String), _>(sql, args)
        .fetch_all(db)
        .await?;
    super::super::bounded(rows)
}

pub(super) async fn schedule(
    db: &mut PgConnection,
    org: &str,
    source: &str,
    ids: Vec<String>,
) -> Result<Vec<(String, String)>> {
    let mut query = Query::select();
    query
        .column("external_id")
        .expr(text("source"))
        .from(("private", "block_schedule"));
    scoped(&mut query, org, source, ids);
    let (sql, args) = statement(&query);
    let rows = sqlx::query_as_with::<_, (String, String), _>(sql, args)
        .fetch_all(db)
        .await?;
    super::super::bounded(rows)
}

fn template_query(title: &str, org: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    let write = Query::insert()
        .into_table(("private", "block_load_templates"))
        .columns(["title", "owner_organisation_id"])
        .values_panic([Expr::val(title.to_owned()), uuid(org)])
        .returning(Query::returning().column("id"))
        .take();
    business_write(
        write,
        business("course_templates", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}

pub(super) async fn create_template(
    db: &mut PgConnection,
    title: &str,
    org: &str,
) -> Result<String> {
    let (sql, args) = statement(&template_query(title, org));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn block_load_template_hooks() -> &'static [Hook] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;
    static SQL: LazyLock<String> =
        LazyLock::new(|| wire(template_query("", "00000000-0000-0000-0000-000000000000")));
    static QUERIES: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.course_templates", "id", "all", &*QUERIES)]);
    &*HOOKS
}

fn times_query(run: &str, starts: Vec<String>, ends: Vec<String>) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::Func;

    // PostgreSQL evaluates the two target-list set functions in parallel,
    // padding shorter inputs with NULL just as the original multi-array unnest.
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
        .into_table(("private", "block_load_times"))
        .columns(["course_run_id", "starts_at", "ends_at"])
        .select_from(rows)
        .expect("fixed block load time fields")
        .returning(Query::returning().column("id"))
        .take();
    business_write(
        write,
        business("course_sessions", "created", Expr::col(("c", "id"))),
        None,
    )
}

pub(super) async fn create_times(
    db: &mut PgConnection,
    run: &str,
    starts: Vec<String>,
    ends: Vec<String>,
) -> Result<()> {
    let (sql, args) = statement(&times_query(run, starts, ends));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub fn block_load_times_hooks() -> &'static [Hook] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;
    static SQL: LazyLock<String> = LazyLock::new(|| wire(times_query("", vec![], vec![])));
    static QUERIES: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[Hook; 1]> =
        LazyLock::new(|| [("public.course_sessions", "id", "all", &*QUERIES)]);
    &*HOOKS
}
