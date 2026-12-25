//! Course activity is journalled in the same statement as its source change.
//! The installer consumes the very same templates used by the writer.
use super::{
    activity_dao::{state_write, state_write_for, wire},
    builder::{statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, OnConflict, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
fn json(s: String) -> Expr {
    Expr::val(s).cast_as("text").cast_as("jsonb")
}
fn audit_query(
    session: &str,
    user: &str,
    before: String,
    after: String,
    reason: &str,
) -> WithQuery {
    let insert = Query::insert()
        .into_table(("private", "att_write_audit"))
        .columns([
            "session_id",
            "user_id",
            "actor_id",
            "old_state",
            "new_state",
            "reason",
        ])
        .values_panic([
            uuid(session),
            uuid(user),
            crate::invoice_repository::builder::auth_uid(),
            json(before),
            json(after),
            Expr::val(reason),
        ])
        .returning(Query::returning().expr(Expr::val(1_i32)))
        .take();
    state_write_for(insert, "course.attendance_recorded", uuid(session), None)
}
pub(super) async fn audit(
    db: &mut PgConnection,
    session: &str,
    user: &str,
    before: String,
    after: String,
    reason: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&audit_query(session, user, before, after, reason));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn ensure_query(run: &str) -> WithQuery {
    let insert = Query::insert()
        .into_table(("private", "att_ready_settings"))
        .columns(["course_run_id"])
        .values_panic([uuid(run)])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning_col("course_run_id")
        .take();
    state_write(insert, "course.readiness_changed", None)
}
pub(super) async fn ensure(db: &mut PgConnection, run: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&ensure_query(run));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn confirm_query(version: i32, next: i32, schedule: &str, staff: String, at: String) -> WithQuery {
    let now = Expr::val(at).cast_as("text").cast_as("timestamptz");
    let update = Query::update()
        .table(("private", "att_ready_settings"))
        .value("version", next)
        .value("confirmed_schedule", schedule)
        .value("confirmed_staffing", staff)
        .value(
            "confirmed_by",
            crate::invoice_repository::builder::auth_uid(),
        )
        .value("confirmed_at", now.clone())
        .value("updated_at", now)
        .and_where(Expr::col("version").eq(version))
        .returning_col("course_run_id")
        .take();
    state_write(update, "course.readiness_changed", None)
}
pub(super) async fn confirm(
    db: &mut PgConnection,
    version: i32,
    next: i32,
    schedule: &str,
    staff: String,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&confirm_query(
        version,
        next,
        schedule,
        staff,
        super::period::write_time(),
    ));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
#[derive(Clone, Copy)]
pub(super) enum Resource<'a> {
    Import {
        audience: &'a str,
        category: &'a str,
    },
    Evidence,
    Plan {
        audience: &'a str,
        category: &'a str,
    },
}
fn resource_query(run: &str, version: &str, scope: Resource<'_>) -> WithQuery {
    let mut insert = Query::insert();
    match scope {
        Resource::Evidence => insert
            .into_table(("private", "filing_resources"))
            .columns(["run_id", "version_id", "audience", "category", "created_by"])
            .values_panic([
                uuid(run),
                uuid(version),
                Expr::val("client"),
                Expr::val("report"),
                crate::invoice_repository::builder::auth_uid(),
            ]),
        Resource::Plan { audience, category } | Resource::Import { audience, category } => insert
            .into_table((
                "private",
                if matches!(scope, Resource::Import { .. }) {
                    "import_resources"
                } else {
                    "plan_cat_resources"
                },
            ))
            .columns([
                "run_id",
                "version_id",
                "audience",
                "category",
                "created_by",
                "ownership_kind",
            ])
            .values_panic([
                uuid(run),
                uuid(version),
                Expr::val(audience),
                Expr::val(category),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val("staff"),
            ]),
    };
    insert.returning(Query::returning().columns(["run_id", "id"]));
    state_write_for(
        insert,
        "course.resources_changed",
        Expr::col("run_id"),
        Some(Query::select().expr(text("id")).take()),
    )
}
pub(super) async fn resource(
    db: &mut PgConnection,
    run: &str,
    version: &str,
    scope: Resource<'_>,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&resource_query(run, version, scope));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
pub fn course_state_statements(table: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 6]> = LazyLock::new(|| {
        [
            audit_query("", "", String::new(), String::new(), ""),
            ensure_query(""),
            confirm_query(0, 1, "", String::new(), String::new()),
            resource_query("", "", Resource::Evidence),
            resource_query(
                "",
                "",
                Resource::Plan {
                    audience: "",
                    category: "",
                },
            ),
            resource_query(
                "",
                "",
                Resource::Import {
                    audience: "",
                    category: "",
                },
            ),
        ]
        .map(wire)
    });
    static LIST: LazyLock<[&str; 6]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    match table {
        "course_attendance_audit" => &LIST[..1],
        "course_readiness_settings" => &LIST[1..3],
        "course_resources" => &LIST[3..],
        _ => &[],
    }
}
#[test]
fn signed_shapes_are_independent_of_values() {
    let resources = course_state_statements("course_resources");
    assert_eq!(
        resources[0],
        wire(resource_query("run", "file", Resource::Evidence))
    );
    assert_eq!(
        resources[1],
        wire(resource_query(
            "run",
            "file",
            Resource::Plan {
                audience: "all",
                category: "report"
            }
        ))
    );
    assert_ne!(resources[0], resources[1]);
    assert_eq!(
        course_state_statements("course_attendance_audit")[0],
        wire(audit_query(
            "session",
            "user",
            "{}".into(),
            "{}".into(),
            "correction"
        ))
    );
    assert_eq!(
        course_state_statements("course_readiness_settings")[1],
        wire(confirm_query(
            4,
            5,
            "schedule",
            "staff".into(),
            "now".into()
        ))
    );
}
