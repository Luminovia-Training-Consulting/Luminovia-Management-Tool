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

/// Fields for updating an attendance snapshot with optimistic locking.
#[derive(Default)]
pub(super) struct UpdateArgs<'a> {
    pub(super) state: &'a str,
    pub(super) minutes: i32,
    pub(super) register: Option<&'a str>,
    pub(super) user: &'a str,
    pub(super) session: &'a str,
    pub(super) next: i32,
    pub(super) expected: i32,
    pub(super) now: &'a str,
}

fn update_statement(input: UpdateArgs<'_>) -> sea_query::UpdateStatement {
    Query::update()
        .table(("private", "ws_edit_attendance"))
        .value("state", input.state.to_owned())
        .value("minutes", input.minutes)
        .value("register_status", input.register.map(str::to_owned))
        .value("version", input.next)
        .value(
            "updated_at",
            Expr::val(input.now.to_owned())
                .cast_as("text")
                .cast_as("timestamptz"),
        )
        .and_where(Expr::col("user_id").eq(uuid(input.user)))
        .and_where(Expr::col("session_id").eq(uuid(input.session)))
        .and_where(Expr::col("version").eq(input.expected))
        .returning_col("version")
        .take()
}
pub(super) async fn update(db: &mut PgConnection, input: UpdateArgs<'_>) -> Result<bool> {
    let (sql, args) = statement(&update_statement(input));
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
            uuid(run),
            Func::cust("auth.uid").into(),
            Expr::val(snapshot.to_owned())
                .cast_as("text")
                .cast_as("jsonb"),
            Expr::val(brand.map(str::to_owned))
                .cast_as("text")
                .cast_as("jsonb"),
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

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn certificate_activity_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> = LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(certificate_statement("", "", None))
    });
    static REVOKE: LazyLock<String> = LazyLock::new(|| {
        crate::invoice_repository::activity_dao::wire(revoke_statement("", "", String::new()))
    });
    static COMMANDS: LazyLock<[&str; 2]> = LazyLock::new(|| [SQL.as_str(), REVOKE.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> = LazyLock::new(|| {
        [(
            "private.course_completion_records",
            "run_id",
            "all",
            &*COMMANDS,
        )]
    });
    &*HOOKS
}

fn report_statement(session: &str) -> sea_query::InsertStatement {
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
    Query::insert()
        .into_table(("private", "ws_edit_attendance"))
        .columns(["session_id", "user_id", "state"])
        .select_from(row)
        .expect("fixed attendance fields")
        .take()
}
pub fn attendance_signatures() -> (&'static str, &'static str) {
    use std::sync::LazyLock;
    static REPORT: LazyLock<String> = LazyLock::new(|| statement(&report_statement("")).0.0);
    static UPDATE: LazyLock<String> =
        LazyLock::new(|| statement(&update_statement(UpdateArgs::default())).0.0);
    (REPORT.as_str(), UPDATE.as_str())
}
pub(super) async fn report(db: &mut PgConnection, session: &str) -> Result<()> {
    let (sql, args) = statement(&report_statement(session));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn revoke_statement(target: &str, reason: &str, at: String) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    let write = Query::update()
        .table(("private", "ws_edit_cert"))
        .value(
            "revoked_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .value("revoked_by", sea_query::Func::cust("auth.uid"))
        .value("revocation_reason", reason.to_owned())
        .and_where(Expr::col("id").eq(uuid(target)))
        .and_where(Expr::col("revoked_at").is_null())
        .returning(Query::returning().columns(["id", "run_id"]))
        .take();
    business_write(
        write,
        business(
            "course_completion_records",
            "updated",
            Expr::col(("c", "run_id")),
        ),
        Some(Query::select().column("id").take()),
    )
}
pub(super) async fn revoke(db: &mut PgConnection, target: &str, reason: &str) -> Result<bool> {
    let (sql, args) = statement(&revoke_statement(
        target,
        reason,
        jiff::Timestamp::now().to_string(),
    ));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
