//! Both consumers share the same columns and joins. The installation selects
//! a fixed scope. Callers cannot supply a schema, relation or predicate.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(crate) fn permission(name: &'static str) -> Expr {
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

#[derive(Clone, Copy)]
pub(crate) enum Scope {
    Alerts,
    #[allow(dead_code)] // Only the reader emits management views.
    Readiness,
}

impl Scope {
    fn relation(self) -> (&'static str, &'static str) {
        match self {
            Self::Alerts => ("portal_alerts", "target"),
            Self::Readiness => ("private", "readiness_runs"),
        }
    }
    pub(crate) fn run(self) -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .from_as(self.relation(), "r")
            .take()
    }

    pub(crate) fn training_slots(self) -> SelectStatement {
        self.run()
            .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("r", "id")),
            )
            .take()
    }

    pub(crate) fn training_staff_slots(self) -> SelectStatement {
        self.run()
            .expr_as(Expr::col(("j", "id")), "job_id")
            .columns([
                ("s", "course_session_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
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
                ("public", "job_sessions"),
                "s",
                Expr::col(("s", "job_id")).equals(("j", "id")),
            )
            .take()
    }

    pub(crate) fn training_access_checks(self) -> SelectStatement {
        self.run()
            .columns([("p", "lecturer_id"), ("p", "access_key")])
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_access_preparation"),
                "p",
                Expr::col(("p", "course_run_id")).equals(("r", "id")),
            )
            .take()
    }

    pub(crate) fn training_prepared(self) -> SelectStatement {
        self.run()
            .columns([
                ("p", "lecturer_id"),
                ("p", "teaching_day"),
                ("p", "schedule_key"),
            ])
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_prepared_days"),
                "p",
                Expr::col(("p", "course_run_id")).equals(("r", "id")),
            )
            .take()
    }

    pub(crate) fn training_allocations(self) -> SelectStatement {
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
            .from_as(self.relation(), "r")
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

    pub(crate) fn start_delivery_slots(self) -> SelectStatement {
        Query::select()
            .columns([("d", "run_id"), ("s", "id"), ("o", "config")])
            .from_as(
                (
                    match self {
                        Self::Alerts => "portal_alerts",
                        Self::Readiness => "private",
                    },
                    "start_delivery",
                ),
                "d",
            )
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

    pub(crate) fn start_contacts(self) -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([("c", "id"), ("c", "name"), ("c", "email"), ("c", "phone")])
            .expr_as(Expr::col(("w", "contact_id")), "own_id")
            .expr_as(Expr::col(("d", "organisation_id")), "configured")
            .expr_as(Expr::col(("d", "contact_id")), "default_id")
            .from_as(self.relation(), "r")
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

    pub(crate) fn exam_settings(self) -> SelectStatement {
        let present = |table: &'static str| {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", table), "t")
                    .and_where(Expr::col(("t", "run_id")).equals(("r", "id")))
                    .take(),
            )
        };
        let mut query = self.run();
        if matches!(self, Self::Readiness) {
            query.columns([
                ("r", "time_zone"),
                ("r", "venue"),
                ("r", "delivery_type"),
                ("s", "preparation_deadline"),
                ("s", "meeting_url"),
                ("s", "confirmed_schedule"),
                ("s", "confirmed_staffing"),
                ("l", "company_platform"),
                ("l", "url"),
                ("d", "defaults"),
                ("d", "overrides_enabled"),
            ]);
            for (relation, alias) in [
                ("course_readiness_settings", "s"),
                ("course_meeting_links", "l"),
                ("training_course_delivery", "d"),
            ] {
                query.join_as(
                    JoinType::LeftJoin,
                    ("private", relation),
                    alias,
                    Expr::col((alias, "course_run_id")).equals(("r", "id")),
                );
            }
        }
        query
            .columns([
                ("e", "required"),
                ("e", "without_exam_version"),
                ("e", "version"),
            ])
            .expr_as(present("course_text_exam_versions"), "written")
            .expr_as(present("course_timed_exams"), "timed")
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_exam_settings"),
                "e",
                Expr::col(("e", "run_id")).equals(("r", "id")),
            )
            .take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn assignment_scope_keeps_both_lecturer_roles_and_checks_admin_permission() {
        let sql = Scope::Alerts
            .training_allocations()
            .to_string(PostgresQueryBuilder);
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
    }

    #[test]
    fn contact_defaults_cannot_reintroduce_archived_people_or_companies() {
        let sql = Scope::Alerts
            .start_contacts()
            .to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#""o"."id" = "r"."organisation_id" AND "o"."archived_at" IS NULL"#));
        assert!(sql.contains(r#""c"."organisation_id" = "o"."id" AND "c"."archived_at" IS NULL"#));
        assert!(sql.contains(r#""w"."run_id" = "r"."id""#));
        assert!(sql.contains(r#""d"."organisation_id" = "o"."id""#));
    }
}
