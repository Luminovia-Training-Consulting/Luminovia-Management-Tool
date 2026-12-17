//! Typed course series calendar and receipt facts.
use crate::{commands::path, reader_scope::grant};
use sea_query::extension::postgres::{PgBinOper, PgFunc};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn calendar_actor() -> SelectStatement {
    let active = Expr::col(("a", "internal")).or(Func::coalesce([
        Expr::col(("i", "expires_at")).gt(Func::cust("pg_catalog.statement_timestamp")),
        Expr::val(false),
    ]));
    Query::select()
        .columns([("a", "id"), ("a", "manager"), ("a", "internal")])
        .expr_as(active, "active")
        .expr_as(
            grant("jobs.manage").and(grant("finance.gross.read")),
            "offers",
        )
        .from_as(("private", "creator_actor"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(path().is_in([
            "/rpc/course_series_for_run",
            "/rpc/plan_course_series",
            "/rpc/revise_course_series",
            "/rpc/copy_training_course",
        ]))
        .and_where(
            Expr::col(("a", "internal")).or(Expr::col(("a", "manager"))
                .and(
                    Expr::col(("i", "starts_at")).lte(Func::cust("pg_catalog.statement_timestamp")),
                )
                .and(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
                .and(
                    Expr::col(("i", "expires_at"))
                        .gt(Func::cust("pg_catalog.statement_timestamp"))
                        .or(Expr::col(("i", "grace_until"))
                            .gt(Func::cust("pg_catalog.statement_timestamp"))),
                )),
        )
        .take()
}

pub(super) fn calendar_runs() -> SelectStatement {
    let organisation = Expr::exists(
        one("public", "organisations", "o")
            .and_where(Expr::col(("o", "id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .take(),
    );
    let membership = Expr::exists(
        one("private", "dashboard_memberships", "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    );
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id"), ("r", "time_zone")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::CrossJoin,
            ("private", "calendar_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "manager"))
                .and(Expr::col(("r", "organisation_id")).is_null())
                .or(organisation.and(Expr::col(("a", "manager")).or(membership))),
        )
        .take()
}

pub(super) fn calendar_receipt() -> SelectStatement {
    let single_run = super::uuid_array(Expr::col(("r", "id")));
    Query::select()
        .columns([
            ("q", "actor_id"),
            ("q", "request_id"),
            ("q", "organisation_id"),
            ("q", "time_zone"),
            ("q", "patterns"),
            ("q", "run_ids"),
        ])
        .from_as(("private", "course_series_requests"), "q")
        .join_as(
            JoinType::InnerJoin,
            ("private", "calendar_runs"),
            "r",
            Expr::col(("q", "run_ids")).binary(PgBinOper::Contains, single_run),
        )
        .and_where(super::text_pin(
            Expr::col(("r", "id")),
            "luminovia.series_anchor",
        ))
        .take()
}

pub(super) fn calendar_details() -> SelectStatement {
    let allocated = Expr::exists(
        one("public", "jobs", "j")
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .take(),
    );
    let enrolled = Expr::exists(
        one("public", "course_enrolments", "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .take(),
    );
    let owned = Expr::exists(
        one("public", "course_templates", "t")
            .and_where(Expr::col(("t", "id")).equals(("r", "template_id")))
            .and_where(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("t", "archived_at")).is_null())
            .take(),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "time_zone"),
            ("r", "published"),
        ])
        .expr_as(Expr::col(("r", "archived_at")).is_not_null(), "archived")
        .expr_as(allocated, "allocated")
        .expr_as(enrolled, "enrolled")
        .expr_as(owned, "owned")
        .columns([
            ("c", "class_id"),
            ("r", "delivery_type"),
            ("r", "venue"),
            ("d", "defaults"),
        ])
        .from_as(("private", "calendar_receipt"), "q")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).eq(PgFunc::any(Expr::col(("q", "run_ids")))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "calendar_runs"),
            "a",
            Expr::col(("a", "id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_class_assignments"),
            "c",
            Expr::col(("c", "course_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("r", "id")),
        )
        .and_where(
            Expr::col(("q", "actor_id"))
                .eq(crate::commands::uid())
                .or(crate::commands::scalar_field("calendar_actor", "manager")),
        )
        .take()
}

pub(super) fn calendar_history() -> SelectStatement {
    let linked = [
        ("public", "job_sessions", "course_session_id"),
        ("private", "course_attendance", "session_id"),
        ("private", "course_attendance_audit", "session_id"),
        ("private", "course_attendance_evidence", "session_id"),
        ("private", "training_session_delivery", "course_session_id"),
    ]
    .into_iter()
    .map(|(schema, table, column)| {
        Expr::exists(
            one(schema, table, "x")
                .and_where(Expr::col(("x", column)).equals(("s", "id")))
                .take(),
        )
    })
    .reduce(Expr::or)
    .expect("linked relation list is nonempty");
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "course_run_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .expr_as(linked, "linked")
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "calendar_details"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn calendar_recorded() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("c", "class_id"),
            ("r", "delivery_type"),
            ("r", "venue"),
            ("d", "defaults"),
            ("x", "config"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("private", "calendar_runs"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_class_assignments"),
            "c",
            Expr::col(("c", "course_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_session_delivery"),
            "x",
            Expr::col(("d", "overrides_enabled"))
                .and(Expr::col(("x", "course_session_id")).equals(("s", "id"))),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(Expr::col(("s", "ends_at")).gt(Func::cust("pg_catalog.statement_timestamp")))
        .and_where(super::text_pin(
            Expr::col(("r", "organisation_id")),
            "luminovia.series_org",
        ))
        .take()
}

#[test]
fn course_series_calendar_keeps_anchor_array_and_visibility_fences() {
    use sea_query::PostgresQueryBuilder;
    let actor = calendar_actor().to_string(PostgresQueryBuilder);
    let runs = calendar_runs().to_string(PostgresQueryBuilder);
    let receipt = calendar_receipt().to_string(PostgresQueryBuilder);
    let details = calendar_details().to_string(PostgresQueryBuilder);
    let history = calendar_history().to_string(PostgresQueryBuilder);
    let recorded = calendar_recorded().to_string(PostgresQueryBuilder);
    assert!(actor.contains("course_series_for_run") && actor.contains("grace_until"));
    assert!(runs.contains("dashboard_memberships") && runs.contains("archived_at"));
    assert!(receipt.contains("@>") && receipt.contains("series_anchor"));
    assert!(
        details.contains("ANY") && details.contains("allocated") && details.contains("defaults")
    );
    assert!(history.contains("course_attendance_audit") && history.contains("course_session_id"));
    assert!(recorded.contains("overrides_enabled") && recorded.contains("series_org"));
}
