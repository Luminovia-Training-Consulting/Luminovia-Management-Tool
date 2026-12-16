use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::postgres::PgRow;

pub(super) async fn snapshot(
    db: &mut PgConnection,
    user: &str,
    session: &str,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("session_id").cast_as("text"), "session_id")
            .expr_as(Expr::col("user_id").cast_as("text"), "user_id")
            .columns(["state", "minutes", "version"])
            .expr_as(Expr::col("updated_at").cast_as("text"), "updated_at")
            .column("register_status")
            .expr_as(Expr::col("arrival_at").cast_as("text"), "arrival_at")
            .expr_as(Expr::col("departure_at").cast_as("text"), "departure_at")
            .column("staff_note")
            .from(("private", "ws_edit_attendance"))
            .and_where(Expr::col("user_id").eq(uuid(user)))
            .and_where(Expr::col("session_id").eq(uuid(session))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn minutes(db: &mut PgConnection) -> Result<Vec<i64>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("minutes").cast_as("bigint"))
            .from(("private", "ws_session_facts"))
            .and_where(Expr::col("minutes").is_not_null()),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn update(
    db: &mut PgConnection,
    state: &str,
    minutes: i32,
    register: Option<&str>,
    user: &str,
    session: &str,
    next: i32,
    expected: i32,
    now: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ws_edit_attendance"))
            .value("state", state.to_owned())
            .value("minutes", minutes)
            .value("register_status", register.map(str::to_owned))
            .value("version", next)
            .value(
                "updated_at",
                Expr::val(now.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("user_id").eq(uuid(user)))
            .and_where(Expr::col("session_id").eq(uuid(session)))
            .and_where(Expr::col("version").eq(expected))
            .returning_col("version"),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

fn certificate_statement(run: &str, snapshot: &str, brand: Option<&str>) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::Func;

    let write = Query::insert()
        .into_table(("private", "ws_edit_cert"))
        .columns(["run_id", "user_id", "snapshot", "academy_pdf_brand"])
        .values_panic([
            uuid(run).into(),
            Func::cust("auth.uid").into(),
            Expr::val(snapshot.to_owned())
                .cast_as("text")
                .cast_as("jsonb")
                .into(),
            Expr::val(brand.map(str::to_owned))
                .cast_as("text")
                .cast_as("jsonb")
                .into(),
        ])
        .returning(Query::returning().exprs([Expr::col("id").cast_as("text"), Expr::col("run_id")]))
        .take();
    business_write(
        write,
        business(
            "course_completion_records",
            "created",
            Expr::col(("c", "run_id")),
        ),
        Some(Query::select().column("id").take()),
    )
}

pub(super) async fn create_certificate(
    db: &mut PgConnection,
    run: &str,
    snapshot: String,
    brand: Option<String>,
) -> Result<String> {
    let (sql, args) = statement(&certificate_statement(run, &snapshot, brand.as_deref()));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub fn certificate_activity_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> = LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(certificate_statement("", "", None))
    });
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> = LazyLock::new(|| {
        [(
            "private.course_completion_records",
            "run_id",
            "all",
            &*COMMANDS,
        )]
    });
    &*HOOKS
}

pub(super) async fn report(db: &mut PgConnection, session: &str) -> Result<()> {
    use sea_query::Func;
    let previous = Query::select()
        .column("user_id")
        .from(("private", "ws_edit_attendance"))
        .and_where(Expr::col("session_id").eq(uuid(session)))
        .and_where(Expr::col("user_id").eq(Func::cust("auth.uid")))
        .take();
    let row = Query::select()
        .expr(uuid(session))
        .expr(Func::cust("auth.uid"))
        .expr(Expr::Constant("reported".into()))
        .and_where(Expr::exists(previous).not())
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_attendance"))
            .columns(["session_id", "user_id", "state"])
            .select_from(row)
            .expect("fixed attendance fields"),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
