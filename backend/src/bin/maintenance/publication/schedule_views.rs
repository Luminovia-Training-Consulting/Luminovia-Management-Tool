//! Scope each publication to the authenticated scheduler, installation and
//! transaction. Never expose a second scheduler while legacy cron is active.
use super::LOGIN;
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};

fn setting(name: &'static str) -> Expr {
    Func::cust("pg_catalog.current_setting")
        .args([Expr::val(name), Expr::val(true)])
        .into()
}
fn parameter(name: &'static str, ty: &'static str) -> Expr {
    Expr::from(Func::cust("NULLIF").args([setting(name), Expr::val("")])).cast_as(ty)
}
fn session() -> Expr {
    Expr::custom_keyword("SESSION_USER")
}
fn clock() -> Expr {
    Func::cust("pg_catalog.clock_timestamp").into()
}
fn scalar(view: &'static str, field: &'static str) -> Expr {
    subquery(
        Query::select()
            .column(field)
            .from(("portal_publication", view))
            .take(),
    )
}
fn scheduled(family: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("portal_publication", "schedule"))
            .and_where(Expr::col("family").eq(family))
            .take(),
    )
}
pub(super) fn legacy() -> SelectStatement {
    let calls = |routine: &'static str| {
        Expr::from(
            Func::cust("pg_catalog.strpos")
                .args([Func::lower(Expr::col("command")).into(), Expr::val(routine)]),
        )
        .gt(0)
    };
    Query::select()
        .distinct()
        .expr_as(true, "marker")
        .from(("cron", "job"))
        .and_where(Expr::col("active"))
        .and_where(Expr::col("database").eq(Func::cust("pg_catalog.current_database")))
        .and_where(
            Expr::col("jobname")
                .is_in([
                    "portal-job-publication",
                    "portal-course-curriculum-publication",
                ])
                .or(calls("run_scheduled_job_publications"))
                .or(calls("run_scheduled_course_publications")),
        )
        .take()
}
pub(super) fn identity() -> SelectStatement {
    let owner = Query::select()
        .column("relowner")
        .from(("pg_catalog", "pg_class"))
        .and_where(Expr::col("oid").eq(Expr::val("portal_publication.legacy").cast_as("regclass")))
        .take();
    let trusted = Expr::exists(
        Query::select()
            .expr(1)
            .from(("pg_catalog", "pg_roles"))
            .and_where(Expr::col("rolsuper"))
            .and_where(Expr::col("oid").eq(subquery(owner)))
            .take(),
    );
    let ready = session()
        .eq(Expr::val(LOGIN).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq(session()))
        .and(setting("role").eq("none"))
        .and(setting("session_replication_role").eq("origin"))
        .and(
            Expr::from(Func::cust("pg_catalog.current_database")).eq(setting("cron.database_name")),
        )
        .and(trusted)
        .and(
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("portal_publication", "legacy"))
                    .take(),
            )
            .not(),
        )
        .and(
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("portal_publication", "schedule"))
                    .and_where(Expr::col("enabled").not())
                    .take(),
            )
            .not(),
        )
        .and(scheduled("job"))
        .and(scheduled("course"));
    Query::select()
        .expr_as(Expr::col("edition").eq("internal"), "internal")
        .expr_as(ready, "ready")
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(
            Expr::col("installation_id")
                .eq(parameter("luminovia.publication_installation", "uuid")),
        )
        .take()
}
pub(super) fn cursor() -> SelectStatement {
    Query::select()
        .columns(["family", "last_slot"])
        .from(("portal_publication", "schedule"))
        .and_where(Expr::col("family").eq(setting("luminovia.publication_family")))
        .and_where(Expr::col("enabled"))
        .and_where(scalar("identity", "ready"))
        .take()
}
pub(super) fn scope() -> SelectStatement {
    Query::select()
        .column("family")
        .expr_as(scalar("identity", "internal"), "internal")
        .expr_as(parameter("luminovia.publication_target", "uuid"), "target")
        .expr_as(
            parameter("luminovia.publication_published", "int"),
            "published",
        )
        .expr_as(parameter("luminovia.publication_draft", "int"), "draft")
        .expr_as(setting("luminovia.publication_stage"), "stage")
        .from(("portal_publication", "cursor"))
        .and_where(
            Expr::col("family")
                .eq("course")
                .or(scalar("identity", "internal")),
        )
        .take()
}
pub(super) fn scoped(family: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("portal_publication", "scope"))
            .and_where(Expr::col("family").eq(family))
            .take(),
    )
}
pub(super) fn due_reviews() -> SelectStatement {
    Query::select()
        .columns(["run_id", "published_version", "draft_version", "publish_at"])
        .from(("private", "course_curriculum_reviews"))
        .and_where(Expr::col("state").eq("scheduled"))
        .and_where(Expr::col("publish_at").lte(clock()))
        .and_where(scoped("course"))
        .take()
}
pub(super) fn due_jobs() -> SelectStatement {
    Query::select()
        .columns([
            "job_id",
            "state",
            "reviewed_by",
            "opens_at",
            "selection_ends_at",
        ])
        .from(("private", "job_publication_plans"))
        .and_where(
            Expr::col("state")
                .eq("scheduled")
                .and(Expr::col("opens_at").lte(clock()))
                .or(Expr::col("state")
                    .eq("active")
                    .and(Expr::col("selection_ends_at").lte(clock()))),
        )
        .and_where(scoped("job"))
        .take()
}
fn in_transaction(alias: &'static str) -> Expr {
    Expr::col((alias, "xmin")).in_subquery(
        Query::select()
            .column("transactionid")
            .from(("pg_catalog", "pg_locks"))
            .and_where(Expr::col("locktype").eq("transactionid"))
            .and_where(Expr::col("mode").eq("ExclusiveLock"))
            .and_where(Expr::col("granted"))
            .and_where(Expr::col("pid").eq(Func::cust("pg_catalog.pg_backend_pid")))
            .take(),
    )
}
pub(super) fn target() -> SelectStatement {
    let base = || {
        Query::select()
            .column(("s", sea_query::Asterisk))
            .expr_as(Expr::col(("r", "organisation_id")), "company")
            .from_as(("portal_publication", "scope"), "s")
            .take()
    };
    let mut course = base();
    course
        .expr_as(Expr::col(("d", "scheduler_id")), "actor")
        .expr_as(Expr::val(None::<String>).cast_as("uuid"), "request_id")
        .join_as(
            InnerJoin,
            ("private", "course_curriculum_reviews"),
            "d",
            Expr::col(("d", "run_id"))
                .equals(("s", "target"))
                .and(Expr::col(("d", "published_version")).equals(("s", "published")))
                .and(Expr::col(("d", "draft_version")).equals(("s", "draft"))),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "target")),
        )
        .and_where(Expr::col(("s", "family")).eq("course"))
        .and_where(Expr::col(("d", "publish_at")).lte(clock()))
        .and_where(
            Expr::col(("d", "state"))
                .eq("scheduled")
                .or(Expr::col(("d", "state"))
                    .is_in(["published", "blocked"])
                    .and(in_transaction("d"))),
        );
    let stage = |value: &'static str| Expr::col(("s", "stage")).eq(value);
    let state = || Expr::col(("p", "state"));
    let job = base()
        .column(("p", "reviewed_by"))
        .column(("p", "worker_request_id"))
        .join_as(
            InnerJoin,
            ("private", "job_publication_plans"),
            "p",
            Expr::col(("p", "job_id")).equals(("s", "target")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("s", "target")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .and_where(Expr::col(("s", "family")).eq("job"))
        .and_where(
            stage("open")
                .and(Expr::col(("p", "opens_at")).lte(clock()))
                .and(state().eq("scheduled"))
                .or(stage("close")
                    .and(Expr::col(("p", "selection_ends_at")).lte(clock()))
                    .and(state().eq("active")))
                .or(in_transaction("p").and(
                    stage("open")
                        .and(state().is_in(["blocked", "active", "released"]))
                        .or(stage("close").and(state().is_in(["released", "expired"]))),
                )),
        )
        .take();
    course.union(UnionType::All, job).take()
}
fn subquery(query: SelectStatement) -> Expr {
    Expr::SubQuery(None, Box::new(query.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn legacy_cron_detection_covers_renamed_jobs_in_this_database() {
        let sql = legacy().to_string(PostgresQueryBuilder);
        for key in [
            "portal-job-publication",
            "portal-course-curriculum-publication",
            "run_scheduled_job_publications",
            "run_scheduled_course_publications",
            "pg_catalog.current_database()",
            r#""active""#,
        ] {
            assert!(sql.contains(key), "{key}");
        }
        let guard = identity().to_string(PostgresQueryBuilder);
        for marker in [
            "legacy",
            "rolsuper",
            "session_replication_role",
            "cron.database_name",
            "luminovia.publication_installation",
            "'job'",
            "'course'",
        ] {
            assert!(guard.contains(marker), "{marker}");
        }
    }

    #[test]
    fn changed_rows_stay_scoped_to_the_publishing_transaction() {
        let sql = target().to_string(PostgresQueryBuilder);
        for marker in [
            "pg_catalog.pg_backend_pid()",
            "ExclusiveLock",
            r#""xmin""#,
            r#""granted""#,
        ] {
            assert_eq!(sql.matches(marker).count(), 2, "{marker}");
        }
    }
}
