//! Shared revision shapes for timed and text exams. The reader installer
//! derives its allowlist from the same projections the runtime executes.
use super::{PgConnection, PgRow, Result, window::Source};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    builder::{statement, text, uuid, uuid_set},
    ordered_rows,
};
use futures_core::Stream;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockType, OnConflict, Order, PostgresQueryBuilder, Query,
    SelectStatement, extension::postgres::PgFunc,
};
use std::pin::Pin;
use std::sync::LazyLock;
type Rows<'a, T> = Pin<Box<dyn Stream<Item = sqlx::Result<T>> + Send + 'a>>;
pub(in crate::invoice_repository) enum Allowance {
    Timed,
    Text,
    Extra,
}
fn revisions(which: Allowance) -> SelectStatement {
    let mut q = Query::select();
    q.column("revision");
    let table = match which {
        Allowance::Timed => "timed_own_versions",
        Allowance::Text => "assessment_own_allowances",
        Allowance::Extra => "timed_extra_allowances",
    };
    if matches!(which, Allowance::Extra) {
        q.expr(Expr::col("extra_minutes").cast_as("integer"));
    } else {
        q.column("extra_minutes");
    }
    q.from(("private", table)).take()
}
fn roster_query() -> SelectStatement {
    Query::select()
        .expr(text("participant_id"))
        .columns(["revision", "extra_minutes", "manager", "enrolled"])
        .from(("private", "timed_allowance_versions"))
        .take()
}
fn history_query(exams: &[i32], people: Option<&[String]>) -> SelectStatement {
    let mut q = Query::select();
    q.expr(text("learner_id"))
        .columns(["own", "exam_revision", "revision", "extra_minutes"])
        .from(("private", "assessment_time_history"))
        .and_where(
            Expr::col("exam_revision")
                .is_null()
                .or(Expr::col("exam_revision")
                    .eq(PgFunc::any(Expr::val(exams.to_vec()).cast_as("integer[]")))),
        );
    if let Some(keys) = people {
        q.and_where(uuid_set("learner_id", keys));
    }
    q
}
pub(in crate::invoice_repository) fn allowed(name: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 5]> = LazyLock::new(|| {
        [
            revisions(Allowance::Timed),
            revisions(Allowance::Text),
            roster_query(),
            history_query(&[1], None),
            history_query(&[1], Some(&[])),
        ]
        .map(|q| q.build(PostgresQueryBuilder).0)
    });
    static LIST: LazyLock<[&str; 5]> =
        LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2], &SQL[3], &SQL[4]]);
    match name {
        "timed_own_versions" => &LIST[0..1],
        "assessment_own_allowances" => &LIST[1..2],
        "timed_allowance_versions" => &LIST[2..3],
        "assessment_time_history" => &LIST[3..5],
        _ => &[],
    }
}
pub(super) fn allowance(db: &mut PgConnection, which: Allowance) -> Rows<'_, (i32, i32)> {
    let (sql, args) = statement(&revisions(which));
    sqlx::query_as_with(sql, args).fetch(db)
}
type Head = (String, i32, i32, bool, bool);
pub(super) fn heads(db: &mut PgConnection) -> Rows<'_, Head> {
    let (sql, args) = statement(&roster_query());
    sqlx::query_as_with(sql, args).fetch(db)
}
type History = (String, bool, Option<i32>, i32, i32);
pub(in crate::invoice_repository) fn history<'a>(
    db: &'a mut PgConnection,
    exams: &[i32],
    people: Option<&[String]>,
) -> Rows<'a, History> {
    let (sql, args) = statement(&history_query(exams, people));
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) fn window_versions<'a>(db: &'a mut PgConnection, source: &Source) -> Rows<'a, i32> {
    let table = match source {
        Source::Workspace => "ws_exam_revisions",
        Source::File => "access_file_exam_revisions",
    };
    let (sql, args) = statement(Query::select().column("revision").from(("private", table)));
    sqlx::query_scalar_with(sql, args).fetch(db)
}
pub(super) async fn window(
    db: &mut PgConnection,
    source: &Source,
) -> Result<Option<(String, String, i32)>> {
    let table = match source {
        Source::Workspace => "ws_exam_window",
        Source::File => "access_file_exam_window",
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("w"))
            .expr(text("ends_at"))
            .column("extra_minutes")
            .from_as(("private", table), "w"),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn results(
    db: &mut PgConnection,
    org: Option<String>,
    run: Option<String>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("run_id"), "run_id")
        .columns(["course", "title", "score", "pass_percent"])
        .expr_as(text("published_at"), "published_at")
        .from_as(("private", "timed_results"), "r");
    if let Some(id) = org {
        q.and_where(Expr::col("organisation_id").eq(uuid(&id)));
    }
    if let Some(id) = run {
        q.and_where(Expr::col("run_id").eq(uuid(&id)));
    }
    let (sql, args) = statement(
        q.order_by(("r", "published_at"), Order::Desc)
            .order_by(("r", "run_id"), Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn schedule(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let mut q = Query::select();
    for field in ["visible_from", "starts_at", "ends_at", "submitted_at"] {
        q.expr_as(text(field), field);
    }
    let (sql, args) = statement(
        q.columns([
            "title",
            "version",
            "required",
            "published",
            "manager",
            "teacher",
            "client",
            "learner",
            "writable",
            "enrolled",
        ])
        .expr_as(Expr::col("pass_percent").cast_as("integer"), "pass_percent")
        .from(("private", "timed_schedule_base")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn roster(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["participant_id", "submitted_at", "version_id"] {
        q.expr_as(text(field), field);
    }
    let (sql, args) = statement(
        q.columns(["name", "enrolled", "score", "file_name", "eligible"])
            .from_as(("private", "timed_roster_base"), "r")
            .order_by("name", Order::Asc)
            .order_by(("r", "participant_id"), Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn draft(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("version_id"), "version_id")
            .expr_as(text("created_at"), "created_at")
            .from(("private", "timed_draft")),
    );
    ordered_rows::newest_id(db, sqlx::query_with(sql, args)).await
}
pub(super) async fn share(
    db: &mut PgConnection,
    run: &str,
    version: &str,
    audience: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "timed_pdf_links"))
            .columns(["run_id", "version_id", "audience", "created_by"])
            .values_panic([
                uuid(run),
                uuid(version),
                Expr::val(audience.to_owned()),
                crate::invoice_repository::builder::auth_uid(),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn audience(db: &mut PgConnection, key: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("audience")
            .from(("private", "timed_pdf_links"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("removed_at").is_null())
            .lock(LockType::Update),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn lock_import(db: &mut PgConnection, keys: &[String]) -> Result<()> {
    for (table, col) in [
        ("timed_import_profiles", "id"),
        ("timed_import_roles", "user_id"),
        ("timed_import_members", "user_id"),
        ("timed_import_enrolments", "user_id"),
    ] {
        let (sql, args) = statement(
            Query::select()
                .column(col)
                .from(("private", table))
                .and_where(uuid_set(col, keys))
                .order_by(col, Order::Asc)
                .lock(LockType::Share),
        );
        if sqlx::query_with(sql, args).fetch_all(&mut *db).await?.len() != keys.len() {
            return Err(super::STALE);
        }
    }
    Ok(())
}
pub(super) async fn scores(
    db: &mut PgConnection,
    run: &str,
    users: Vec<String>,
    points: Vec<i32>,
) -> Result<u64> {
    let inputs = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(users).cast_as("text[]").cast_as("uuid[]")),
            "id",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(points).cast_as("integer[]")),
            "score",
        )
        .take();
    let source = Query::select()
        .expr(uuid(run))
        .columns([("i", "id"), ("i", "score")])
        .from_subquery(inputs, "i")
        .join_as(
            JoinType::InnerJoin,
            ("private", "timed_roster_base"),
            "r",
            Expr::col(("r", "participant_id")).equals(("i", "id")),
        )
        .and_where(Expr::Constant(true.into()))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "timed_grade_results"))
            .columns(["run_id", "participant_id", "score"])
            .select_from_checked(source)
            .on_conflict(
                OnConflict::columns(["run_id", "participant_id"])
                    .update_column("score")
                    .to_owned(),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_time_history_filters_match_installed_queries() {
        let ids = vec!["private-learner".to_string()];
        for filter in [None, Some(ids.as_slice())] {
            let (query, _) = statement(&history_query(&[4, 6], filter));
            assert!(allowed("assessment_time_history").contains(&query.0.as_str()));
            assert!(!query.0.contains("private-learner"));
        }
    }
}
