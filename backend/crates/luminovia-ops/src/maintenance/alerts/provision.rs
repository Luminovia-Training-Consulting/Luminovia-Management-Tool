//! Print-only, single-use provisioning. Writable projections are restricted
//! to due work in the selected database and never confer base-table access.
use super::projection_dao;
use super::{HORIZON, LOGIN, LOOKBACK, PREPARATION_LEAD, START_LEAD};
use luminovia_db::training_dao::Scope;
mod window {
    //! Typed alert-window views used to constrain the provisioning login.
    use super::{HORIZON, LOOKBACK, PREPARATION_LEAD, START_LEAD};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn exists(
        schema: &'static str,
        table: &'static str,
        alias: &'static str,
        predicate: Expr,
    ) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as((schema, table), alias)
                .and_where(predicate)
                .take(),
        )
    }

    fn interval(hours: i64) -> Expr {
        Func::cust("pg_catalog.make_interval")
            .arg(0)
            .arg(0)
            .arg(0)
            .arg(0)
            .arg(hours)
            .into()
    }

    fn now() -> Expr {
        Func::cust("pg_catalog.now").into()
    }

    pub(super) fn windowed() -> SelectStatement {
        let first_session = Query::select()
            .column(("s", "starts_at"))
            .from_as(("public", "course_sessions"), "s")
            .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
            .order_by(("s", "starts_at"), sea_query::Order::Asc)
            .limit(1)
            .take();
        let published_or_job = Expr::col(("r", "published")).or(exists(
            "public",
            "jobs",
            "j",
            Expr::col(("j", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("j", "status")).is_in(["published", "filled"])),
        ));
        let within_window = Expr::col(("s", "starts_at"))
            .between(now().sub(interval(LOOKBACK)), now().add(interval(HORIZON)));
        let due_soon =
            Expr::col(("s", "starts_at"))
                .lte(now().add(interval(START_LEAD)))
                .or(Expr::col(("c", "preparation_deadline"))
                    .lte(now().add(interval(PREPARATION_LEAD))));
        Query::select()
            .column(("r", "id"))
            .column(("s", "starts_at"))
            .column(("c", "preparation_deadline"))
            .from_as(("public", "course_runs"), "r")
            .join_lateral(JoinType::InnerJoin, first_session, "s", Expr::val(true))
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_readiness_settings"),
                "c",
                Expr::col(("c", "course_run_id")).equals(("r", "id")),
            )
            .and_where(exists("portal_alerts", "cursor", "cur", Expr::val(true)))
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(published_or_job)
            .and_where(within_window)
            .and_where(due_soon)
            .take()
    }

    pub(super) fn runs() -> SelectStatement {
        Query::select()
            .column(("r", "id"))
            .expr_as(Expr::val(true), "lock_only")
            .from_as(("public", "course_runs"), "r")
            .and_where(exists(
                "portal_alerts",
                "windowed",
                "w",
                Expr::col(("w", "id")).equals(("r", "id")),
            ))
            .take()
    }

    pub(super) fn policies() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "course_run_id"),
                ("p", "responsible_user_id"),
                ("p", "backup_user_id"),
                ("p", "version"),
                ("p", "checked_at"),
            ])
            .from_as(("private", "course_start_policies"), "p")
            .and_where(exists(
                "portal_alerts",
                "windowed",
                "w",
                Expr::col(("w", "id")).equals(("p", "course_run_id")),
            ))
            .take()
    }

    pub(super) fn target() -> SelectStatement {
        let target_setting = Func::cust("pg_catalog.current_setting")
            .arg("luminovia.alert_target")
            .arg(true);
        let setting = Expr::case(
            target_setting.clone().eq(""),
            Expr::val(Option::<String>::None),
        )
        .finally(target_setting)
        .cast_as("uuid");
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "time_zone"),
                ("r", "venue"),
                ("r", "delivery_type"),
                ("w", "starts_at"),
                ("w", "preparation_deadline"),
            ])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("portal_alerts", "windowed"),
                "w",
                Expr::col(("w", "id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("portal_alerts", "policies"),
                "p",
                Expr::col(("p", "course_run_id")).equals(("r", "id")).and(
                    Expr::col(("p", "checked_at"))
                        .eq(Func::cust("pg_catalog.transaction_timestamp")),
                ),
            )
            .and_where(Expr::col(("r", "id")).eq(setting))
            .take()
    }

    pub(super) fn alerts() -> SelectStatement {
        let schedule_deadline = Func::cust("least")
            .arg(Expr::col(("t", "preparation_deadline")))
            .arg(Expr::col(("t", "starts_at")).sub(interval(PREPARATION_LEAD)));
        let valid_target = exists(
            "portal_alerts",
            "target",
            "t",
            Expr::col(("t", "id"))
                .equals(("a", "course_run_id"))
                .and(Expr::col(("a", "deadline")).eq(schedule_deadline))
                .and(
                    Expr::col(("a", "deadline"))
                        .lte(now())
                        .and(Expr::col(("a", "stage")).eq("course_start_escalated"))
                        .or(Expr::col(("a", "deadline"))
                            .gt(now())
                            .and(Expr::col(("a", "stage")).eq("course_start_due"))),
                ),
        );
        let created_here = Expr::col(("a", "xmin"))
            .eq(Expr::from(Func::cust("pg_catalog.pg_current_xact_id_if_assigned")).cast_as("xid"));
        Query::select()
            .columns([
                ("a", "id"),
                ("a", "course_run_id"),
                ("a", "deadline"),
                ("a", "stage"),
            ])
            .expr_as(created_here, "created_here")
            .from_as(("private", "course_start_alerts"), "a")
            .and_where(valid_target)
            .take()
    }

    pub(super) fn notices() -> SelectStatement {
        let created_alert = exists(
            "portal_alerts",
            "alerts",
            "a",
            Expr::col(("a", "created_here"))
                .and(Expr::col(("a", "id")).equals(("n", "resource_id")))
                .and(Expr::col(("a", "stage")).equals(("n", "kind"))),
        );
        let staff = exists(
            "portal_alerts",
            "staff",
            "s",
            Expr::col(("s", "id")).equals(("n", "user_id")),
        );
        Query::select()
            .columns([("n", "user_id"), ("n", "kind"), ("n", "resource_id")])
            .from_as(("public", "notifications"), "n")
            .and_where(created_alert)
            .and_where(staff)
            .take()
    }

    #[test]
    fn alert_window_views_preserve_time_and_write_scopes() {
        use sea_query::PostgresQueryBuilder;
        let window = windowed().to_string(PostgresQueryBuilder);
        assert!(window.contains("course_sessions") && window.contains("preparation_deadline"));
        assert!(window.contains("make_interval"));
        let target_sql = target().to_string(PostgresQueryBuilder);
        assert!(target_sql.contains("alert_target") && target_sql.contains("checked_at"));
        let alerts_sql = alerts().to_string(PostgresQueryBuilder);
        assert!(
            alerts_sql.contains("course_start_escalated") && alerts_sql.contains("created_here")
        );
        assert!(
            notices()
                .to_string(PostgresQueryBuilder)
                .contains("created_here")
        );
    }
}
use super::super::scheduler::{self, Access::*};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    let preflight = super::super::scheduler::cron_install(LOGIN);
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
{preflight};
create schema portal_alerts;
revoke all on schema portal_alerts from public,anon,authenticated,service_role;
grant usage on schema portal_alerts to {LOGIN};
create table portal_alerts.schedule(singleton boolean primary key default true check(singleton),
 enabled boolean not null default false,last_slot bigint not null default -1);
revoke all on portal_alerts.schedule from public,anon,authenticated,service_role,{LOGIN};
insert into portal_alerts.schedule default values;"#
    )?;
    let enabled = Expr::exists(
        Query::select()
            .expr(1)
            .from(("portal_alerts", "schedule"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("enabled"))
            .take(),
    );
    let identity = Query::select()
        .expr_as(
            scheduler::trusted("portal_alerts", LOGIN).and(enabled),
            "ready",
        )
        .from(("private", "installation_identity"))
        .and_where(scheduler::current_installation(
            "luminovia.alert_installation",
        ))
        .take();
    let cursor = Query::select()
        .column("last_slot")
        .from(("portal_alerts", "schedule"))
        .and_where(Expr::col("enabled"))
        .and_where(scheduler::ready("portal_alerts"))
        .take();
    let legacy = scheduler::legacy(
        "marker",
        [(
            "portal-course-start-alerts".into(),
            "send_course_start_alerts",
        )],
    );
    let scope = Scope::Alerts;
    for (name, query, access) in [
        ("legacy", legacy, Legacy),
        ("identity", identity, Read),
        ("cursor", cursor, Cursor),
        ("windowed", window::windowed(), Read),
        ("runs", window::runs(), Lock),
        ("policies", window::policies(), AlertPolicy),
        ("target", window::target(), Read),
        ("staff", projection_dao::staff(), Read),
        ("alerts", window::alerts(), AlertEvent),
        ("notices", window::notices(), Insert),
        ("training_slots", scope.training_slots(), Read),
        ("training_staff_slots", scope.training_staff_slots(), Read),
        ("training_allocations", scope.training_allocations(), Read),
        ("start_contacts", scope.start_contacts(), Read),
        (
            "training_access_checks",
            scope.training_access_checks(),
            Read,
        ),
        ("training_prepared", scope.training_prepared(), Read),
        (
            "training_outlines",
            luminovia_db::outline_dao::training_outlines(scope),
            Internal,
        ),
        ("training_exam_settings", scope.exam_settings(), Read),
        (
            "training_paper_versions",
            luminovia_db::exam_papers::versions(luminovia_db::exam_papers::Scope::Alerts),
            Read,
        ),
        (
            "start_allocations",
            projection_dao::start_allocations(),
            Read,
        ),
        ("start_delivery", projection_dao::start_delivery(), Read),
        (
            "start_delivery_slots",
            projection_dao::start_delivery_slots(),
            Read,
        ),
        ("start_settings", projection_dao::start_settings(), Read),
        ("start_people", projection_dao::start_people(), Read),
    ] {
        scheduler::view(w, "portal_alerts", LOGIN, name, query, access)?;
    }
    writeln!(w, "commit;")
}
