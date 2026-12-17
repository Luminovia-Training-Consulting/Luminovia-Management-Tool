//! Role and contact projections for the scoped course alert login.

use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn permission(name: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "x",
                Expr::col(("x", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("x", "permission")).eq(name))
            .take(),
    )
}

fn role(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(predicate)
            .take(),
    )
}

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
        .and_where(permission("courses.manage"))
        .take()
}

pub(super) fn training_allocations() -> SelectStatement {
    let teacher = role(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]));
    let admin = role(Expr::col(("u", "role")).eq("admin")).and(permission("jobs.manage"));

    Query::select()
        .expr_as(Expr::col(("j", "course_run_id")), "run_id")
        .expr_as(Expr::col(("j", "id")), "job_id")
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .columns([
            ("c", "lecturer_id"),
            ("s", "id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .expr_as(teacher.clone(), "teacher")
        .from_as(("portal_alerts", "target"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("j", "status")).ne("archived")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("s", "released_at")).is_null()),
        )
        .and_where(teacher.or(admin))
        .take()
}

pub(super) fn start_contacts() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([("c", "id"), ("c", "name"), ("c", "email"), ("c", "phone")])
        .expr_as(Expr::col(("w", "contact_id")), "own_id")
        .expr_as(Expr::col(("d", "organisation_id")), "configured")
        .expr_as(Expr::col(("d", "contact_id")), "default_id")
        .from_as(("portal_alerts", "target"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisation_contacts"),
            "c",
            Expr::col(("c", "organisation_id"))
                .equals(("o", "id"))
                .and(Expr::col(("c", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_workspace_settings"),
            "w",
            Expr::col(("w", "run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_dispatch_settings"),
            "d",
            Expr::col(("d", "organisation_id")).equals(("o", "id")),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn assignment_scope_keeps_both_lecturer_roles_and_checks_admin_permission() {
        let sql = training_allocations().to_string(PostgresQueryBuilder);
        for guard in [
            r#""j"."status" <> 'archived'"#,
            r#""c"."status" = 'confirmed'"#,
            r#""p"."id" = "c"."lecturer_id" AND "p"."active""#,
            r#""s"."claim_id" = "c"."id" AND "s"."released_at" IS NULL"#,
            r#""u"."role" IN ('lecturer', 'senior_lecturer')) OR (EXISTS("#,
            r#""u"."role" = 'admin') AND EXISTS("#,
            r#""u"."user_id" = "p"."id" AND "x"."permission" = 'jobs.manage'"#,
        ] {
            assert!(sql.contains(guard), "missing assignment guard {guard}");
        }
        let staff = staff().to_string(PostgresQueryBuilder);
        assert!(
            staff.contains(r#""p"."active" AND EXISTS(SELECT 1 FROM "portal_alerts"."target")"#)
        );
        assert!(staff.contains(r#""x"."permission" = 'courses.manage'"#));
    }

    #[test]
    fn contact_defaults_cannot_reintroduce_archived_people_or_companies() {
        let sql = start_contacts().to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#""o"."id" = "r"."organisation_id" AND "o"."archived_at" IS NULL"#));
        assert!(sql.contains(r#""c"."organisation_id" = "o"."id" AND "c"."archived_at" IS NULL"#));
        assert!(sql.contains(r#""w"."run_id" = "r"."id""#));
        assert!(sql.contains(r#""d"."organisation_id" = "o"."id""#));
    }
}
