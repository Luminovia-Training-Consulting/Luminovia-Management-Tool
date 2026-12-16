use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn course_run(
    db: &mut PgConnection,
    job: &str,
) -> Result<Option<Option<String>>, sqlx::Error> {
    let (query, values) = statement(
        Query::select()
            .expr(text("run"))
            .from(("private", "discovery_navigation"))
            .and_where(
                Expr::col("id").eq(Expr::val(job.to_owned()).cast_as("text").cast_as("uuid")),
            ),
    );
    sqlx::query_scalar_with(query, values)
        .fetch_optional(db)
        .await
}

pub(super) async fn rooms(
    db: &mut PgConnection,
    job: &str,
    limit: i64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as("select r.id::text,r.kind from private.discovery_rooms r
     join private.dispatch_scope a on a.id=$1::text::uuid and a.visible cross join private.reader_installation i
     where (r.kind='lecturer_course' and r.job_id=a.id) or (i.enabled and r.kind='participant_course' and r.course_run_id=a.course_run_id)
     order by r.kind,r.id limit $2").bind(job).bind(limit).fetch_all(db).await
}

pub(super) async fn can_manage_courses(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select exists(select from private.reader_grants where permission='courses.manage')",
    )
    .fetch_one(db)
    .await
}

pub(super) async fn choices(
    db: &mut PgConnection,
    courses: bool,
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let query = if courses {
        "select id::text,title,customer_name,course_run_id::text,time_zone,created_at::text from private.discovery_courses a order by a.created_at desc,a.course_run_id desc,a.job_created,a.id limit $1"
    } else {
        "select id::text,title,customer_name,course_run_id::text,time_zone,created_at::text from private.discovery_picker a order by a.created_at desc,a.id desc limit $1"
    };
    sqlx::query(query).bind(limit).fetch_all(db).await
}

pub(super) async fn times(
    db: &mut PgConnection,
    courses: bool,
    keys: &[&str],
    limit: i64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let query = if courses {
        "select course_run_id::text,starts_at::text from private.discovery_course_times where course_run_id=any($1::text[]::uuid[]) limit $2"
    } else {
        "select job_id::text,starts_at::text from private.discovery_times where job_id=any($1::text[]::uuid[]) limit $2"
    };
    sqlx::query_as(query)
        .bind(keys)
        .bind(limit)
        .fetch_all(db)
        .await
}
