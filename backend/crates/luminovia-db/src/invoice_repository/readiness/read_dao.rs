//! Queries for the readiness checklist. The schema is a capability chosen by
//! the server. It is part of every scope-dependent cache key.
use super::{DENIED, Facts, PgConnection, PgRow, Result, Timestamp, Value};
use crate::invoice_repository::{
    MAX_PAYMENTS,
    builder::{statement, text, uuid, uuid_set},
    period::{final_end, visit_limited},
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement, UnionType};

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub(super) enum Source {
    Exam,
    Papers,
    Settings,
    Tasks,
    Jobs,
    Documents,
    Prepared(Facts),
    People(Facts),
    Allocations(Facts),
    Delivery(Facts),
    Overrides(Facts),
    Staffing(Facts),
    Contacts(Facts),
}

impl Facts {
    fn schema(self) -> &'static str {
        match self {
            Self::Account => "private",
            Self::Alerts => "portal_alerts",
        }
    }
}

fn base(
    scope: Facts,
    table: &'static str,
    key: &'static str,
    ids: &[impl AsRef<str>],
) -> SelectStatement {
    Query::select()
        .from((scope.schema(), table))
        .and_where(uuid_set(key, ids))
        .take()
}

fn contact_rows(scope: Facts, ids: &[impl AsRef<str>]) -> SelectStatement {
    base(scope, "start_contacts", "run_id", ids)
        .expr(text("id"))
        .columns(["name", "email", "phone"])
        .expr(text("own_id"))
        .expr(text("configured"))
        .expr(text("default_id"))
        .expr_as(text("run_id"), "batch_id")
        .take()
}

fn staffing(scope: Facts, ids: &[String]) -> SelectStatement {
    let absent = || Expr::val(None::<String>).cast_as("text");
    let part = |table, kind: &'static str, slot: Expr, job: Expr, person: Expr| {
        base(scope, table, "run_id", ids)
            .expr_as(Expr::val(kind).cast_as("text"), "kind")
            .expr_as(slot, "session_id")
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .expr_as(job, "job_id")
            .expr_as(person, "person")
            .expr_as(text("run_id"), "batch_id")
            .take()
    };
    part("training_slots", "session", text("id"), absent(), absent())
        .union(
            UnionType::All,
            part(
                "training_staff_slots",
                "position",
                text("course_session_id"),
                text("job_id"),
                absent(),
            ),
        )
        .union(
            UnionType::All,
            part(
                "training_allocations",
                "assignment",
                absent(),
                text("job_id"),
                text("lecturer_id"),
            ),
        )
        .take()
}

impl Source {
    pub(super) async fn load_page(
        self,
        db: &mut PgConnection,
        ids: &[String],
        limit: usize,
    ) -> Result<Vec<PgRow>> {
        let runs = |scope, table| base(scope, table, "run_id", ids);
        let courses = |table| base(Facts::Account, table, "course_run_id", ids);
        let run_id = || text("run_id");
        let course_id = || text("course_run_id");
        let mut query = match self {
            Self::Papers => {
                use crate::invoice_repository::exam_papers::{Scope, dao};
                return dao::rows(db, Scope::Training, ids, limit as u64).await;
            }
            Self::Exam => runs(Facts::Account, "training_exam_settings")
                .columns([
                    "written",
                    "required",
                    "timed",
                    "without_exam_version",
                    "version",
                ])
                .expr_as(run_id(), "batch_id")
                .take(),
            Self::Settings => courses("start_settings")
                .columns([
                    "version",
                    "materials_required",
                    "customer_required",
                    "contact_required",
                    "agreement_required",
                    "instructions_required",
                    "instructions",
                    "instruction_version",
                    "meeting_url",
                ])
                .expr_as(text("preparation_deadline"), "preparation_deadline")
                .columns(["confirmed_schedule", "confirmed_staffing"])
                .expr_as(course_id(), "batch_id")
                .take(),
            Self::Tasks => courses("start_tasks")
                .expr_as(text("id"), "id")
                .columns(["title", "required"])
                .expr_as(text("responsible_user_id"), "responsible_user_id")
                .column("responsible_name")
                .expr_as(text("due_at"), "due_at")
                .expr_as(text("completed_at"), "completed_at")
                .expr_as(text("archived_at"), "archived_at")
                .column("version")
                .expr_as(course_id(), "batch_id")
                .order_by(("start_tasks", "due_at"), Order::Asc)
                .order_by("created_at", Order::Asc)
                .order_by(("start_tasks", "id"), Order::Asc)
                .take(),
            Self::Jobs => courses("start_jobs")
                .expr(text("id"))
                .column("title")
                .expr_as(course_id(), "batch_id")
                .order_by("created_at", Order::Asc)
                .order_by(("start_jobs", "id"), Order::Asc)
                .take(),
            Self::Documents => courses("start_job_files")
                .expr(text("id"))
                .column("name")
                .expr(text("job_id"))
                .expr_as(course_id(), "batch_id")
                .and_where(Expr::col("clean_version"))
                .order_by("created_at", Order::Desc)
                .order_by(("start_job_files", "id"), Order::Asc)
                .take(),
            Self::Prepared(scope) => runs(scope, "training_prepared")
                .expr(text("lecturer_id"))
                .expr(text("teaching_day"))
                .column("schedule_key")
                .expr_as(run_id(), "batch_id")
                .take(),
            Self::People(scope) => {
                let ids: Vec<_> = ids.to_vec();
                let projection = |field| Expr::col(("p", field)).cast_as("text");
                Query::select()
                    .expr_as(projection("id"), "id")
                    .columns([
                        ("p", "display_name"),
                        ("p", "acknowledged"),
                        ("p", "has_file"),
                        ("p", "revision"),
                    ])
                    .expr_as(projection("file_id"), "file_id")
                    .columns([("p", "file_name"), ("c", "access_key")])
                    .expr_as(projection("run_id"), "batch_id")
                    .from_as((scope.schema(), "start_people"), "p")
                    .join_as(
                        JoinType::LeftJoin,
                        (scope.schema(), "training_access_checks"),
                        "c",
                        Expr::col(("c", "run_id"))
                            .equals(("p", "run_id"))
                            .and(Expr::col(("c", "lecturer_id")).equals(("p", "id"))),
                    )
                    .and_where(Expr::col(("p", "run_id")).eq(
                        sea_query::extension::postgres::PgFunc::any(
                            Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
                        ),
                    ))
                    .order_by(("p", "display_name"), Order::Asc)
                    .order_by(("p", "id"), Order::Asc)
                    .take()
            }
            Self::Allocations(scope) => runs(scope, "start_allocations")
                .expr(text("lecturer_id"))
                .expr(text("id"))
                .expr(text("starts_at"))
                .expr(text("ends_at"))
                .column("time_zone")
                .expr_as(run_id(), "batch_id")
                .take(),
            Self::Delivery(scope) => runs(scope, "start_delivery")
                .columns([
                    "time_zone",
                    "delivery_type",
                    "venue",
                    "meeting_url",
                    "url",
                    "company_platform",
                ])
                .expr(text("defaults"))
                .column("overrides_enabled")
                .expr_as(run_id(), "batch_id")
                .take(),
            Self::Overrides(scope) => runs(scope, "start_delivery_slots")
                .expr(text("id"))
                .expr(text("config"))
                .expr_as(run_id(), "batch_id")
                .take(),
            Self::Staffing(scope) => staffing(scope, ids),
            Self::Contacts(scope) => contact_rows(scope, ids),
        };
        let (sql, args) = statement(query.limit(limit as u64));
        Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
    }
}

pub(super) async fn windows(
    db: &mut PgConnection,
    keys: &[&str],
    visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        base(Facts::Account, "start_run_times", "course_run_id", keys)
            .expr_as(text("course_run_id"), "course_run_id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    visit_limited(db, sqlx::query_with(sql, args), visit).await
}

pub(super) async fn contacts(
    db: &mut PgConnection,
    runs: &[&str],
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(&contact_rows(Facts::Account, runs));
    let mut stream = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<(String, String, bool, bool, String)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["display_name", "manager", "lecturer", "time_zone"])
            .from(("private", "start_actor")),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn alert(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("t", "organisation_id")).cast_as("text"))
            .expr(Expr::col(("t", "starts_at")).cast_as("text"))
            .expr_as(
                Expr::col(("t", "preparation_deadline")).cast_as("text"),
                "preparation_deadline",
            )
            .columns([
                ("s", "confirmed_schedule"),
                ("s", "confirmed_staffing"),
                ("e", "written"),
                ("e", "required"),
                ("e", "timed"),
                ("e", "without_exam_version"),
                ("e", "version"),
            ])
            .from_as(("portal_alerts", "target"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("portal_alerts", "training_exam_settings"),
                "e",
                Expr::col(("e", "run_id")).equals(("t", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("portal_alerts", "start_settings"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("t", "id")),
            )
            .and_where(Expr::col(("t", "id")).eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn end(db: &mut PgConnection, key: &str) -> Result<Option<Timestamp>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("ends_at"))
            .from(("portal_alerts", "training_slots"))
            .and_where(Expr::col("run_id").eq(uuid(key))),
    );
    final_end(db, sqlx::query_with(sql, args)).await
}
pub(super) async fn lock(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "start_lock_profile"))
            .lock_shared(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn target(db: &mut PgConnection, key: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select().expr(
            Func::cust("set_config")
                .arg(Expr::val("luminovia.start_run"))
                .arg(Expr::val(key.to_owned()))
                .arg(Expr::val(true)),
        ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn audit(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    details: Value,
) -> Result<()> {
    crate::invoice_repository::journal_dao::START_LOCK_AUDIT
        .record(db, action, key, &details)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staffing_keeps_a_single_bound_for_all_three_sources() {
        let ids = vec!["run-a".to_owned(), "run-b".to_owned()];
        for (scope, schema, other) in [
            (Facts::Alerts, "portal_alerts", "private"),
            (Facts::Account, "private", "portal_alerts"),
        ] {
            let (query, _) = statement(staffing(scope, &ids).limit(4097));
            let sql = &query.0;
            assert_eq!(sql.matches("UNION ALL").count(), 2);
            assert_eq!(sql.matches("LIMIT").count(), 1);
            assert!(sql.rfind("LIMIT") > sql.rfind("UNION ALL"));
            assert_eq!(sql.matches(schema).count(), 3);
            assert!(!sql.contains(other));
            assert!(!sql.contains("run-a"));
            let (single, _) = statement(staffing(scope, &ids[..1]).limit(1));
            assert_eq!(sql, &single.0);
        }
    }

    #[test]
    fn account_and_worker_never_share_cached_rows() {
        let mut keys = std::collections::HashSet::new();
        for scope in [Facts::Alerts, Facts::Account] {
            for source in [
                Source::Prepared(scope),
                Source::People(scope),
                Source::Allocations(scope),
                Source::Delivery(scope),
                Source::Overrides(scope),
                Source::Staffing(scope),
                Source::Contacts(scope),
            ] {
                assert!(keys.insert(source));
            }
        }
        assert_eq!(keys.len(), 14);
    }
}
