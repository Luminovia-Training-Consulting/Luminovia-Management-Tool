//! Assignment and staff queries for readiness planning.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, OnConflict, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow, query_as_with, query_scalar_with};
use std::sync::LazyLock;

pub(super) async fn lock_profiles(
    db: &mut PgConnection,
    responsible: &str,
    backup: Option<&str>,
) -> Result<Vec<String>, sqlx::Error> {
    let query = Query::select()
        .expr(text("id"))
        .from(("private", "start_assign_profiles"))
        .and_where(Expr::col("id").is_in(vec![
            crate::invoice_repository::builder::auth_uid(),
            uuid(responsible),
            Expr::val(backup.map(str::to_owned)).cast_as("text").cast_as("uuid"),
        ]))
        .order_by("id", sea_query::Order::Asc)
        .lock_shared()
        .to_owned();
    let (sql, values) = statement(&query);
    query_scalar_with::<_, String, _>(sql, values)
        .fetch_all(&mut *db)
        .await
}

pub(super) async fn saved_policy(
    db: &mut PgConnection,
    run: &str,
) -> Result<Option<(String, Option<String>, i32)>, sqlx::Error> {
    let query = Query::select()
        .expr(text("responsible_user_id"))
        .expr(text("backup_user_id"))
        .expr(Expr::col("version"))
        .from(("private", "start_assign_policy"))
        .and_where(Expr::col("course_run_id").eq(uuid(run)))
        .to_owned();
    let (sql, values) = statement(&query);
    query_as_with(sql, values).fetch_optional(db).await
}

pub(super) async fn staff(db: &mut PgConnection) -> Result<Vec<(String, String)>, sqlx::Error> {
    let query = Query::select()
        .expr(text("id"))
        .expr(Expr::col("name"))
        .from(("private", "start_staff"))
        .order_by("name", sea_query::Order::Asc)
        .order_by("id", sea_query::Order::Asc)
        .limit(50001)
        .to_owned();
    let (sql, values) = statement(&query);
    query_as_with(sql, values).fetch_all(db).await
}

pub(super) async fn lock_run(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "start_assign_run"))
            .lock_exclusive(),
    );
    query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn allowed(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "start_allowed"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    query_scalar_with(sql, args).fetch_optional(db).await
}

// Planning includes scoped ownership in the same round trip as the run.
fn runs(planning: bool) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("r", "id")).cast_as("text"), "id")
        .expr_as(
            Expr::col(("r", "organisation_id")).cast_as("text"),
            "organisation_id",
        )
        .columns(
            [
                "time_zone",
                "delivery_type",
                "title",
                "organisation_name",
                "customer",
                "company_only",
            ]
            .map(|c| ("r", c)),
        )
        .expr_as(
            Expr::col(("r", "preparation_deadline")).cast_as("text"),
            "preparation_deadline",
        )
        .from_as(("private", "start_run_index_v2"), "r");
    if planning {
        query
            .columns(["responsible", "backup", "version"].map(|c| ("p", c)))
            .expr_as(
                Expr::col(("p", "responsible_id")).cast_as("text"),
                "responsible_id",
            )
            .expr_as(Expr::col(("p", "backup_id")).cast_as("text"), "backup_id")
            .join_as(
                JoinType::LeftJoin,
                ("private", "start_policies"),
                "p",
                Expr::col(("p", "course_run_id")).equals(("r", "id")),
            );
    }
    query
}

pub(super) async fn selected(
    db: &mut PgConnection,
    key: &str,
    planning: bool,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(runs(planning).and_where(Expr::col(("r", "id")).eq(uuid(key))));
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn range(
    db: &mut PgConnection,
    lower: String,
    upper: Option<String>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = runs(upper.is_some());
    query.and_where(Expr::col(("r", "company_only")).not());
    let mut times = Query::select();
    times
        .column(("s", "course_run_id"))
        .from_as(("private", "start_run_times"), "s")
        .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")));
    let lower = Expr::val(lower).cast_as("text").cast_as("timestamptz");
    if let Some(upper) = upper {
        query.and_where(Expr::col(("r", "offered")));
        let upper = Expr::val(upper).cast_as("text").cast_as("timestamptz");
        times.and_where(Expr::col(("s", "starts_at")).between(lower, upper));
        query.and_where(Expr::exists(times));
    } else {
        let unscheduled = Expr::not_exists(times.clone());
        times.and_where(Expr::col(("s", "ends_at")).gte(lower));
        query.and_where(unscheduled.or(Expr::exists(times)));
    }
    let (sql, args) = statement(query.limit(50001));
    sqlx::query_with(sql, args).fetch_all(db).await
}
fn policy(key: &str, who: &str, backup: Option<String>, version: i32) -> sea_query::WithQuery {
    use crate::invoice_repository::readiness::activity_dao::state_write;
    let write = Query::insert()
        .into_table(("private", "start_assign_policy"))
        .columns([
            "course_run_id",
            "responsible_user_id",
            "backup_user_id",
            "version",
        ])
        .values_panic([
            uuid(key),
            uuid(who),
            Expr::val(backup).cast_as("text").cast_as("uuid"),
            Expr::val(version),
        ])
        .on_conflict(
            OnConflict::column("course_run_id")
                .update_columns(["responsible_user_id", "backup_user_id", "version"])
                .value("checked_at", Expr::null())
                .to_owned(),
        )
        .returning_col("course_run_id")
        .take();
    state_write(write, "course.start_policy_changed", None)
}

pub(super) async fn save_policy(
    db: &mut PgConnection,
    key: String,
    who: String,
    backup: Option<String>,
    version: i32,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&policy(&key, &who, backup, version));
    sqlx::query_with(sql, args).execute(db).await.map(|_| ())
}

pub(in crate::invoice_repository) fn signatures() -> &'static [&'static str] {
    use crate::invoice_repository::readiness::activity_dao::wire;
    static SQL: LazyLock<[String; 1]> = LazyLock::new(|| [wire(policy("", "", None, 0))]);
    static LIST: LazyLock<[&str; 1]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    &*LIST
}

pub(super) async fn company_managed_runs(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "start_run_index_v2"))
            .and_where(uuid_set("id", ids))
            .and_where(Expr::col("company_manager")),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
