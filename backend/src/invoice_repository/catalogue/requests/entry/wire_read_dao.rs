use super::super::Result;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Condition, Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn earliest_brief(db: &mut PgConnection) -> Result<Option<i64>> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "request_history"))
            .and_where(Expr::col("event").eq(Expr::Constant("brief_saved".into()))),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    use sqlx::Row;
    let mut earliest: Option<i64> = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let id: i64 = row?.try_get("id")?;
        if earliest.is_none_or(|old| id < old) {
            earliest = Some(id);
        }
    }
    Ok(earliest)
}

pub(super) async fn brief_snapshot(db: &mut PgConnection, id: i64) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("snapshot"))
            .from(("private", "request_history"))
            .and_where(Expr::col("event").eq(Expr::Constant("brief_saved".into())))
            .and_where(Expr::col("id").eq(id)),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn elevated(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "catalogue_actor"))
            .cond_where(
                Condition::all()
                    .add(
                        Condition::any()
                            .add(Expr::col("admin"))
                            .add(Expr::col("management")),
                    )
                    .add(Expr::col("jobs"))
                    .add(Expr::col("courses")),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn company(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("organisation_id"))
            .from(("private", "request_selection"))
            .and_where(Expr::col("member"))
            .and_where(Expr::col("job_id").is_not_null()),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

fn submission_statement(company: &str, client: &str, payload: String) -> sea_query::WithQuery {
    use crate::invoice_repository::{
        activity_dao::{business, business_write},
        builder::uuid,
    };
    use sea_query::Func;
    let write = Query::insert()
        .into_table(("private", "request_write_submissions"))
        .columns(["organisation_id", "requested_by", "client_id", "payload"])
        .values_panic([
            uuid(company),
            Func::cust("auth.uid").into(),
            uuid(client),
            Expr::val(payload).cast_as("text").cast_as("jsonb"),
        ])
        .returning(Query::returning().column("id"))
        .take();
    business_write(
        write,
        business("client_course_requests", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}

pub(super) async fn submit(
    db: &mut PgConnection,
    company: &str,
    client: &str,
    payload: String,
) -> Result<String> {
    let (sql, args) = statement(&submission_statement(company, client, payload));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub fn submission_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;
    static SQL: LazyLock<String> =
        LazyLock::new(|| wire(submission_statement("", "", String::new())));
    static QUERIES: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("private.client_course_requests", "id", "all", &*QUERIES)]);
    &*HOOKS
}
