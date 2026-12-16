use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn course_run(
    db: &mut PgConnection,
    job: &str,
) -> Result<Option<Option<String>>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("run"))
            .from(("private", "discovery_navigation"))
            .and_where(Expr::col("id").eq(uuid(job))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn rooms(
    db: &mut PgConnection,
    job: &str,
    limit: u64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let lecturers = Expr::col(("r", "kind"))
        .eq("lecturer_course")
        .and(Expr::col(("r", "job_id")).equals(("a", "id")));
    let participants = Expr::col(("reader_installation", "enabled"))
        .and(Expr::col(("r", "kind")).eq("participant_course"))
        .and(Expr::col(("r", "course_run_id")).equals(("a", "course_run_id")));
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("r", "id")).cast_as("text"))
            .column(("r", "kind"))
            .from_as(("private", "discovery_rooms"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id"))
                    .eq(uuid(job))
                    .and(Expr::col(("a", "visible"))),
            )
            .cross_join(("private", "reader_installation"))
            .and_where(lecturers.or(participants))
            .order_by(("r", "kind"), Order::Asc)
            .order_by(("r", "id"), Order::Asc)
            .limit(limit),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn can_manage_courses(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("permission")
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("courses.manage"))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn choices(
    db: &mut PgConnection,
    courses: bool,
    limit: u64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(text("id"))
        .columns(["title", "customer_name"])
        .expr(text("course_run_id"))
        .column("time_zone")
        .expr(text("created_at"))
        .from((
            "private",
            if courses {
                "discovery_courses"
            } else {
                "discovery_picker"
            },
        ))
        .order_by("created_at", Order::Desc);
    if courses {
        q.order_by("course_run_id", Order::Desc)
            .order_by("job_created", Order::Asc)
            .order_by("id", Order::Asc);
    } else {
        q.order_by("id", Order::Desc);
    }
    let (sql, args) = statement(q.limit(limit));
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn times(
    db: &mut PgConnection,
    courses: bool,
    keys: &[&str],
    limit: u64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    if keys.is_empty() {
        return Ok(vec![]);
    }
    let (key, table) = if courses {
        ("course_run_id", "discovery_course_times")
    } else {
        ("job_id", "discovery_times")
    };
    // Only the visible page and its pinned selection can enter this query.
    let (sql, args) = statement(
        Query::select()
            .expr(text(key))
            .expr(text("starts_at"))
            .from(("private", table))
            .and_where(Expr::col(key).is_in(keys.iter().map(|id| uuid(id))))
            .limit(limit),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
