//! Typed alert-window views used to constrain the provisioning login.
use super::{HORIZON, LOOKBACK, PREPARATION_LEAD, START_LEAD};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn exists(schema: &'static str, table: &'static str, alias: &'static str, predicate: Expr) -> Expr {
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
    let due_soon = Expr::col(("s", "starts_at"))
        .lte(now().add(interval(START_LEAD)))
        .or(Expr::col(("c", "preparation_deadline")).lte(now().add(interval(PREPARATION_LEAD))));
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
                Expr::col(("p", "checked_at")).eq(Func::cust("pg_catalog.transaction_timestamp")),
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
    assert!(alerts_sql.contains("course_start_escalated") && alerts_sql.contains("created_here"));
    assert!(
        notices()
            .to_string(PostgresQueryBuilder)
            .contains("created_here")
    );
}
