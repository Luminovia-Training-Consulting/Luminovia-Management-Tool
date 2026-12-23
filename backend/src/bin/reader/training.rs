//! Management-only inputs. Filter each data domain by its own permission.
use super::Projection;
use crate::training_dao::Scope::Readiness;
mod availability {
    //! Fixed availability and finance projections for training management.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    use crate::reader_scope::grant;

    fn actor_flag(flag: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "training_actor"))
                .and_where(Expr::col(flag))
                .take(),
        )
    }

    pub(super) fn training_actor() -> SelectStatement {
        Query::select()
            .columns([("a", "time_zone"), ("a", "gross")])
            .expr_as(grant("courses.manage"), "courses")
            .expr_as(grant("availability.read_shared"), "capacity")
            .from_as(("private", "analytics_actor"), "a")
            .and_where(Expr::col(("a", "jobs")))
            .take()
    }

    pub(super) fn training_shares() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "user_id"),
                ("p", "display_name"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("s", "kind"),
            ])
            .from_as(("public", "lecturer_availability"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("s", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(Expr::col(("s", "share_with_management")))
            .and_where(actor_flag("capacity"))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "user_roles"), "u")
                    .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                    .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                    .take(),
            ))
            .take()
    }

    pub(super) fn training_booked() -> SelectStatement {
        Query::select()
            .columns([("s", "lecturer_id"), ("s", "starts_at"), ("s", "ends_at")])
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("s", "claim_id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .and_where(Expr::col(("s", "released_at")).is_null())
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "training_shares"), "a")
                    .and_where(Expr::col(("a", "user_id")).equals(("s", "lecturer_id")))
                    .and_where(Expr::col(("a", "kind")).eq("available"))
                    .and_where(Expr::col(("a", "starts_at")).lt(Expr::col(("s", "ends_at"))))
                    .and_where(Expr::col(("a", "ends_at")).gt(Expr::col(("s", "starts_at"))))
                    .take(),
            ))
            .take()
    }

    pub(super) fn training_receivables() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "number"),
                ("i", "total_amount"),
                ("i", "currency"),
                ("i", "issued_on"),
                ("i", "due_on"),
                ("i", "organisation_id"),
                ("o", "name"),
            ])
            .from_as(("private", "settlement_invoices"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("i", "organisation_id")),
            )
            .and_where(Expr::col(("i", "gross")))
            .and_where(actor_flag("gross"))
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;
        #[test]
        fn projections_keep_authorization_and_overlap_predicates() {
            let render = |q: SelectStatement| q.to_string(PostgresQueryBuilder);
            let actor = render(training_actor());
            assert!(actor.contains(r#""permission" = 'courses.manage'"#));
            assert!(actor.contains(r#""permission" = 'availability.read_shared'"#));
            assert!(actor.contains(r#"WHERE "a"."jobs""#));
            let shares = render(training_shares());
            assert!(shares.contains(r#""s"."share_with_management""#));
            assert!(shares.contains(r#""private"."training_actor" WHERE "capacity""#));
            assert!(shares.contains(r#""u"."role" IN ('lecturer', 'senior_lecturer')"#));
            let booked = render(training_booked());
            assert!(booked.contains(r#""s"."released_at" IS NULL"#));
            assert!(booked.contains(
                r#""a"."starts_at" < "s"."ends_at" AND "a"."ends_at" > "s"."starts_at""#
            ));
            let receivables = render(training_receivables());
            assert!(receivables.contains(r#"WHERE "i"."gross""#));
            assert!(receivables.contains(r#""private"."training_actor" WHERE "gross""#));
        }
    }
}
mod operations {
    //! Management operations are always narrowed to the actor's training runs.
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn training_positions() -> SelectStatement {
        let cover = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "partial_teaching_replacements"),
                "h",
                Expr::col(("h", "replacement_claim_id")).equals(("c", "id")),
            )
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .take();
        Query::select()
            .column(("j", "id"))
            .expr_as(Expr::col(("j", "course_run_id")), "run_id")
            .columns([
                ("j", "capacity"),
                ("s", "course_session_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .expr_as(Expr::exists(cover), "cover")
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_sessions"),
                "s",
                Expr::col(("s", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "training_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
            .take()
    }

    pub(super) fn training_receipts() -> SelectStatement {
        Query::select()
            .columns([("a", "run_id"), ("a", "issue"), ("a", "fingerprint")])
            .from_as(("private", "training_control_acknowledgements"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "training_runs"),
                "r",
                Expr::col(("r", "id")).equals(("a", "run_id")),
            )
            .and_where(Expr::col(("a", "actor_id")).eq(Func::cust("auth.uid")))
            .take()
    }

    pub(super) fn training_escalations() -> SelectStatement {
        Query::select()
            .columns([
                ("e", "run_id"),
                ("e", "issue"),
                ("e", "fingerprint"),
                ("t", "id"),
                ("t", "state"),
                ("t", "due_at"),
                ("t", "created_at"),
                ("t", "display_name"),
            ])
            .from_as(("private", "training_control_escalations"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "training_runs"),
                "r",
                Expr::col(("r", "id")).equals(("e", "run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "work_visible"),
                "t",
                Expr::col(("t", "id"))
                    .equals(("e", "task_id"))
                    .and(Expr::col(("t", "scope")).eq("operations")),
            )
            .and_where(Expr::col(("t", "state")).is_in(["open", "doing", "done"]))
            .take()
    }

    pub(super) fn training_overrides() -> SelectStatement {
        Query::select()
            .columns([("s", "run_id"), ("s", "id"), ("o", "config")])
            .from_as(("private", "training_slots"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "training_session_delivery"),
                "o",
                Expr::col(("o", "course_session_id")).equals(("s", "id")),
            )
            .take()
    }

    #[test]
    fn cover_is_correlated_to_the_position_without_multiplying_slots() {
        let sql = training_positions().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains("EXISTS(") && sql.contains(r#""c"."job_id" = "j"."id""#));
        assert!(sql.contains("replacement_claim_id") && sql.contains("training_runs"));
    }
}
mod visibility {
    //! Course management and lecturer readiness use different access rules.
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn course() -> SelectStatement {
        Query::select()
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .take()
    }

    fn exists(table: &'static str, filter: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", table))
                .and_where(filter)
                .take(),
        )
    }

    fn lecturer() -> Expr {
        exists(
            "reader_roles",
            Expr::col("role").is_in(["lecturer", "senior_lecturer"]),
        )
    }

    fn confirmed() -> Expr {
        Expr::col(("c", "job_id"))
            .equals(("j", "id"))
            .and(Expr::col(("c", "lecturer_id")).eq(Func::cust("auth.uid")))
            .and(Expr::col(("c", "status")).eq("confirmed"))
    }

    pub(super) fn training_runs() -> SelectStatement {
        let offered = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
            .take();
        course()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("o", "name"),
                ("r", "template_id"),
                ("t", "title"),
                ("r", "time_zone"),
                ("r", "venue"),
                ("r", "delivery_type"),
            ])
            .and_where(exists("training_actor", Expr::col("courses")))
            .and_where(Expr::col(("r", "published")).or(Expr::exists(offered)))
            .take()
    }

    pub(super) fn training_topics() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([("t", "id"), ("t", "label_de"), ("t", "label_en")])
            .from_as(("private", "training_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_template_topics"),
                "l",
                Expr::col(("l", "template_id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "topics"),
                "t",
                Expr::col(("t", "id")).equals(("l", "topic_id")),
            )
            .take()
    }

    pub(super) fn readiness_runs() -> SelectStatement {
        let operational = Query::select()
            .column("operational")
            .from(("private", "reader_identity"))
            .take();
        let assigned = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                confirmed(),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .take();
        let customer = exists("reader_customer_runs", Expr::col("id").equals(("r", "id")));
        let manage = exists(
            "reader_grants",
            Expr::col("permission").eq("courses.manage"),
        );
        let company_member = exists(
            "dashboard_memberships",
            Expr::col("organisation_id").equals(("r", "organisation_id")),
        )
        .and(exists(
            "installation_identity",
            Expr::col("edition").eq("internal"),
        ));
        course()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("t", "title"),
                ("r", "time_zone"),
                ("r", "venue"),
                ("r", "delivery_type"),
            ])
            .expr_as(
                Expr::case(customer, Expr::col(("o", "name"))).finally(Expr::val(None::<String>)),
                "organisation_name",
            )
            .and_where(Expr::SubQuery(None, Box::new(operational.into())))
            .and_where(
                manage
                    .or(lecturer().and(Expr::exists(assigned)))
                    .or(company_member),
            )
            .take()
    }

    pub(super) fn readiness_next_jobs() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("j", "id")), "job_id")
            .expr_as(Expr::col(("r", "id")), "run_id")
            .column(("s", "ends_at"))
            .from_as(("private", "readiness_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                confirmed(),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("s", "released_at")).is_null()),
            )
            .and_where(lecturer())
            .and_where(exists(
                "reader_visible_jobs",
                Expr::col("id").equals(("j", "id")),
            ))
            .and_where(exists(
                "installation_identity",
                Expr::col("edition").eq("internal"),
            ))
            .take()
    }

    #[test]
    fn readiness_distinguishes_course_access_from_customer_access() {
        let runs = readiness_runs().to_string(sea_query::PostgresQueryBuilder);
        for marker in [
            "reader_customer_runs",
            "reader_identity",
            "senior_lecturer",
            "auth.uid()",
            "confirmed",
            "courses.manage",
            "CASE WHEN",
        ] {
            assert!(runs.contains(marker), "{marker}");
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("training_actor", availability::training_actor()),
    built_view!("training_shares", availability::training_shares()),
    built_view!("training_booked", availability::training_booked()),
    built_view!("training_receivables", availability::training_receivables()),
    built_view!("training_runs", visibility::training_runs()),
    built_view!("training_topics", visibility::training_topics()),
    built_view!("readiness_runs", visibility::readiness_runs()),
    built_view!("readiness_next_jobs", visibility::readiness_next_jobs()),
    built_view!("training_slots", Readiness.training_slots()),
    built_view!("training_positions", operations::training_positions()),
    built_view!("training_allocations", Readiness.training_allocations()),
    built_view!("training_staff_slots", Readiness.training_staff_slots()),
    built_view!("training_receipts", operations::training_receipts()),
    built_view!("training_escalations", operations::training_escalations()),
    built_view!("training_exam_settings", Readiness.exam_settings()),
    built_view!(
        "training_paper_versions",
        crate::exam_papers::versions(crate::exam_papers::Scope::Readiness)
    ),
    built_view!("training_overrides", operations::training_overrides()),
    built_view!("training_contacts", Readiness.start_contacts()),
    built_view!("training_prepared", Readiness.training_prepared()),
    built_view!("training_access_checks", Readiness.training_access_checks()),
    built_view!(
        "training_outlines",
        crate::outline_dao::training_outlines(Readiness)
    ),
];
