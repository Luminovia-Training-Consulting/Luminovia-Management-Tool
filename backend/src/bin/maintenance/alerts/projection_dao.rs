//! Read-only facts for the course-start worker. Every projection is rooted
//! in the restricted alert target, directly or via another scoped view.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn staff() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("portal_alerts", "target"))
                .take(),
        ))
        .and_where(crate::training_dao::permission("courses.manage"))
        .take()
}

pub(super) fn start_allocations() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "run_id"),
            ("a", "lecturer_id"),
            ("a", "id"),
            ("a", "starts_at"),
            ("a", "ends_at"),
            ("t", "time_zone"),
        ])
        .from_as(("portal_alerts", "training_allocations"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("portal_alerts", "target"),
            "t",
            Expr::col(("t", "id")).equals(("a", "run_id")),
        )
        .take()
}

pub(super) fn start_delivery() -> SelectStatement {
    crate::training_dao::Scope::Alerts.run()
        .columns([
            ("r", "time_zone"),
            ("r", "delivery_type"),
            ("r", "venue"),
            ("s", "meeting_url"),
            ("l", "url"),
            ("l", "company_platform"),
            ("d", "defaults"),
            ("d", "overrides_enabled"),
        ])
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_readiness_settings"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_meeting_links"),
            "l",
            Expr::col(("l", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("r", "id")),
        )
        .take()
}

pub(super) fn start_delivery_slots() -> SelectStatement {
    Query::select()
        .columns([("d", "run_id"), ("s", "id"), ("o", "config")])
        .from_as(("portal_alerts", "start_delivery"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("d", "run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("s", "id")),
        )
        .and_where(Expr::col(("d", "defaults")).is_not_null())
        .take()
}

pub(super) fn start_settings() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "course_run_id"),
            ("s", "confirmed_schedule"),
            ("s", "confirmed_staffing"),
        ])
        .from_as(("private", "course_readiness_settings"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("portal_alerts", "target"),
            "t",
            Expr::col(("t", "id")).equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn start_people() -> SelectStatement {
    let people = Query::select()
        .distinct()
        .columns(["run_id", "lecturer_id"])
        .from(("portal_alerts", "training_allocations"))
        .take();
    let outline = Query::select()
        .expr(Expr::val(1))
        .from_as(("portal_alerts", "training_outlines"), "o")
        .and_where(Expr::col(("o", "run_id")).equals(("x", "run_id")))
        .and_where(Expr::col(("o", "lecturer_id")).equals(("x", "lecturer_id")))
        .take();
    Query::select()
        .column(("x", "run_id"))
        .expr_as(Expr::col(("x", "lecturer_id")), "id")
        .expr_as(Expr::val("").cast_as("text"), "display_name")
        .expr_as(Expr::val(false), "acknowledged")
        .expr_as(Expr::exists(outline), "has_file")
        .expr_as(Expr::val(None::<i32>).cast_as("integer"), "revision")
        .expr_as(Expr::val(None::<String>).cast_as("uuid"), "file_id")
        .expr_as(Expr::val(None::<String>).cast_as("text"), "file_name")
        .from_subquery(people, "x")
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn people_are_distinct_per_run_and_outlines_are_personal() {
        let sql = start_people().to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#"DISTINCT "run_id", "lecturer_id""#));
        assert!(
            sql.contains(
                r#""o"."run_id" = "x"."run_id" AND "o"."lecturer_id" = "x"."lecturer_id""#
            )
        );
        assert!(!sql.contains("object_path"));
    }

    #[test]
    fn optional_overrides_do_not_drop_sessions_or_mix_runs() {
        let sql = start_delivery_slots().to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#""s"."course_run_id" = "d"."run_id" LEFT JOIN"#));
        assert!(sql.contains(r#""o"."course_session_id" = "s"."id""#));
        assert!(sql.contains(r#""d"."defaults" IS NOT NULL"#));
    }
}

#[test]
fn staff_requires_an_active_target_and_course_permission() {
    use sea_query::PostgresQueryBuilder;
    let staff = staff().to_string(PostgresQueryBuilder);
    assert!(staff.contains(r#""p"."active" AND EXISTS(SELECT 1 FROM "portal_alerts"."target")"#));
    assert!(staff.contains(r#""x"."permission" = 'courses.manage'"#));
}
