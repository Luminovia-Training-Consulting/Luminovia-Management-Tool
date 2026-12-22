//! Change case facts. Limit access by claim and requester before pagination.
//! Scheduled groups expose consent state, never another instructor's fee.
use super::{Projection, commands::Commands};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use std::io::{self, Write};

mod details {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn change_details() -> SelectStatement {
        let corrected = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "assignment_amendments"), "a")
                .and_where(Expr::col(("a", "change_id")).equals(("r", "id")))
                .and_where(Expr::col(("a", "approval_mode")).eq("staff_correction"))
                .take(),
        );
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "claim_id"),
                ("r", "status"),
                ("r", "created_at"),
                ("r", "reason"),
                ("r", "requires_coordination"),
            ])
            .expr_as(Expr::col(("r", "shared_schedule_group_id")), "group_id")
            .expr_as(
                Expr::col(("r", "company_review_patch")).is_not_null(),
                "review",
            )
            .expr_as(
                Expr::col(("r", "original")).binary(
                    sea_query::extension::postgres::PgBinOper::CastJsonField,
                    Expr::val("course_run_id"),
                ),
                "run_id",
            )
            .columns([
                ("r", "original"),
                ("r", "proposed"),
                ("r", "version"),
                ("r", "requester_id"),
                ("r", "lecturer_id"),
                ("r", "staff_direct"),
                ("r", "company_review_price"),
                ("r", "company_review_patch"),
                ("r", "manager_approved_by"),
                ("r", "manager_approved_at"),
                ("r", "lecturer_approved_at"),
                ("r", "updated_at"),
                ("r", "applied_at"),
                ("r", "requested_by_customer"),
            ])
            .expr_as(corrected, "corrected")
            .from_as(("private", "assignment_change_requests"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "change_visible"),
                "v",
                Expr::col(("v", "id")).equals(("r", "id")),
            )
            .take()
    }

    pub(super) fn change_events() -> SelectStatement {
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "change_id"),
                ("e", "action"),
                ("e", "created_at"),
                ("e", "actor_id"),
                ("e", "note"),
                ("p", "display_name"),
            ])
            .from_as(("private", "assignment_change_events"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "change_visible"),
                "v",
                Expr::col(("v", "id")).equals(("e", "change_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("e", "actor_id")),
            )
            .take()
    }
}
mod schedule {
    //! Typed run, offer, and schedule change facts.
    use crate::commands::distinct;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    pub(super) fn change_courses() -> SelectStatement {
        let enrolled = Expr::exists(
            one("public", "course_enrolments", "e")
                .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
                .take(),
        );
        let mut query = Query::select()
            .columns([("r", "id"), ("r", "archived_at")])
            .expr_as(enrolled, "enrolled")
            .from_as(("public", "course_runs"), "r")
            .and_where(Expr::exists(
                one("private", "change_claims", "c")
                    .and_where(Expr::col(("c", "course_run_id")).equals(("r", "id")))
                    .take(),
            ))
            .to_owned();
        super::schedule_facts(&mut query);
        query.take()
    }

    pub(super) fn change_offer_facts() -> SelectStatement {
        let issued = Expr::exists(
            one("private", "course_run_job_requests", "q")
                .and_where(Expr::col(("q", "job_id")).equals(("j", "id")))
                .take(),
        );
        let mut query = Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([
                ("j", "id"),
                ("j", "status"),
                ("j", "capacity"),
                ("j", "lifecycle_version"),
                ("j", "terms_version"),
            ])
            .expr_as(issued, "issued")
            .from_as(("private", "change_courses"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "client_course_requests"),
                "request",
                Expr::col(("request", "job_id")).equals(("j", "id")),
            )
            .to_owned();
        super::request_facts(&mut query);
        query.take()
    }

    pub(super) fn change_staffing() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("j", "id")), "job_id")
            .column(("c", "id"))
            .from_as(("private", "change_offer_facts"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take()
    }

    pub(super) fn change_slots() -> SelectStatement {
        let attendance = |table, field| {
            Expr::exists(
                one("private", table, "t")
                    .and_where(Expr::col(("t", field)).equals(("s", "id")))
                    .take(),
            )
        };
        let delivery = Expr::exists(
            one("private", "training_session_delivery", "t")
                .and_where(Expr::col(("t", "course_session_id")).equals(("s", "id")))
                .take(),
        );
        let foreign_job = Expr::exists(
            one("public", "job_sessions", "t")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "id")).equals(("t", "job_id")),
                )
                .and_where(Expr::col(("t", "course_session_id")).equals(("s", "id")))
                .and_where(distinct(
                    Expr::col(("j", "course_run_id")),
                    Expr::col(("s", "course_run_id")),
                ))
                .take(),
        );
        Query::select()
            .columns([
                ("s", "course_run_id"),
                ("s", "id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .expr_as(attendance("course_attendance", "session_id"), "attendance")
            .expr_as(
                attendance("course_attendance_audit", "session_id"),
                "history",
            )
            .expr_as(
                attendance("course_attendance_evidence", "session_id"),
                "evidence",
            )
            .expr_as(delivery, "delivery")
            .expr_as(foreign_job, "foreign_job")
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "change_courses"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }

    pub(super) fn change_offer_slots() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "job_id"),
                ("s", "id"),
                ("s", "course_session_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .from_as(("public", "job_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "change_offer_facts"),
                "j",
                Expr::col(("j", "id")).equals(("s", "job_id")),
            )
            .take()
    }

    pub(super) fn change_offer_terms() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("j", "course_run_id")), "run_id")
            .columns([
                ("j", "rate_unit"),
                ("j", "time_zone"),
                ("j", "status"),
                ("j", "claim_deadline"),
            ])
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "change_courses"),
                "c",
                Expr::col(("c", "id")).equals(("j", "course_run_id")),
            )
            .take()
    }

    pub(super) fn change_pinned() -> SelectStatement {
        let protected = |table: &'static str| {
            Expr::exists(
                one("private", table, "t")
                    .and_where(Expr::col(("t", "session_id")).equals(("x", "id")))
                    .take(),
            )
        };
        Query::select()
            .expr_as(Expr::col(("j", "course_run_id")), "run_id")
            .columns([("x", "starts_at"), ("x", "ends_at")])
            .from_as(("public", "assignment_sessions"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("x", "claim_id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "change_courses"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .and_where(Expr::col(("x", "released_at")).is_null())
            .and_where(protected("delivery_records").or(protected("teaching_timesheets")))
            .take()
    }

    #[test]
    fn change_schedule_facts_preserve_run_scope_and_protection_flags() {
        use sea_query::PostgresQueryBuilder;
        let courses = change_courses().to_string(PostgresQueryBuilder);
        let offers = change_offer_facts().to_string(PostgresQueryBuilder);
        let staffing = change_staffing().to_string(PostgresQueryBuilder);
        let slots = change_slots().to_string(PostgresQueryBuilder);
        let offer_slots = change_offer_slots().to_string(PostgresQueryBuilder);
        let terms = change_offer_terms().to_string(PostgresQueryBuilder);
        let pinned = change_pinned().to_string(PostgresQueryBuilder);
        assert!(
            courses.contains("course_completion_records") && courses.contains("course_enrolments")
        );
        assert!(offers.contains("request_kind_matches") && offers.contains("request_run_matches"));
        assert!(
            offers.contains("course_run_job_requests") && offers.contains("client_course_requests")
        );
        assert!(staffing.contains("confirmed") && staffing.contains("change_offer_facts"));
        for field in [
            "attendance",
            "history",
            "evidence",
            "delivery",
            "foreign_job",
        ] {
            assert!(slots.contains(field), "missing slot fact {field}");
        }
        assert!(slots.contains(r#""t"."course_session_id" = "s"."id""#));
        assert!(
            offer_slots.contains("course_session_id") && offer_slots.contains("change_offer_facts")
        );
        assert!(terms.contains("claim_deadline") && terms.contains("change_courses"));
        assert!(pinned.contains("released_at") && pinned.contains("teaching_timesheets"));
    }
}
mod scope {
    use crate::{
        commands::distinct,
        reader_scope::{any_role, grant},
    };
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{
        Asterisk, Expr, ExprTrait, Func,
        JoinType::{CrossJoin, InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    fn col(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }

    pub(super) fn change_actor() -> SelectStatement {
        Query::select()
            .column(("a", Asterisk))
            .expr_as(grant("finance.manage"), "finance")
            .expr_as(grant("finance.gross.read"), "gross")
            .expr_as(any_role(&["admin", "management"]), "correction")
            .expr_as(any_role(&["owner"]), "owner")
            .from_as(("private", "market_actor"), "a")
            .and_where(col("a", "manager").or(col("a", "teacher")))
            .take()
    }

    pub(super) fn change_claims() -> SelectStatement {
        let staff = col("a", "manager")
            .or(col("a", "teacher").and(col("c", "lecturer_id").equals(("a", "id"))));
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "lecturer_id"),
                ("c", "status"),
                ("c", "created_at"),
                ("j", "course_run_id"),
            ])
            .expr_as(staff.clone(), "staff")
            .expr_as(col("m", "organisation_id"), "customer_id")
            .expr_as(col("l", "claim_id").is_not_null(), "commissioned")
            .from_as(("public", "job_claims"), "c")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                col("j", "id").equals(("c", "job_id")),
            )
            .join_as(CrossJoin, ("private", "change_actor"), "a", Expr::val(true))
            .join_as(
                LeftJoin,
                ("public", "course_runs"),
                "r",
                col("r", "id").equals(("j", "course_run_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "claim_revenue_ledger"),
                "l",
                col("l", "claim_id").equals(("c", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "dashboard_memberships"),
                "m",
                col("m", "organisation_id").eq(Func::coalesce([
                    col("l", "organisation_id"),
                    col("r", "organisation_id"),
                ])),
            )
            .and_where(staff)
            .take()
    }

    pub(super) fn change_visible() -> SelectStatement {
        let requester = col("r", "requester_id").equals(("a", "id"));
        let company_review = col("r", "company_review_patch").is_not_null();
        let review_visible = company_review.clone().and(
            col("a", "manager")
                .and(col("a", "owner").or(col("a", "correction")))
                .or(requester
                    .clone()
                    .and(col("r", "company_review_organisation_id").equals(("c", "customer_id")))),
        );
        let regular_visible = col("r", "company_review_patch").is_null().and(
            requester.clone().or(col("c", "staff").and(
                col("r", "requires_coordination")
                    .not()
                    .or(col("r", "shared_schedule_group_id").is_not_null())
                    .or(col("r", "status").ne("draft").and(col("a", "manager"))),
            )),
        );
        let original = |key| col("r", "original").binary(PgBinOper::CastJsonField, key);
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "claim_id"),
                ("r", "status"),
                ("r", "created_at"),
                ("r", "reason"),
                ("r", "requires_coordination"),
            ])
            .expr_as(col("r", "shared_schedule_group_id"), "group_id")
            .expr_as(company_review, "review")
            .expr_as(original("job_id"), "job_id")
            .expr_as(original("title"), "title")
            .expr_as(original("time_zone"), "time_zone")
            .expr_as(original("course_run_id"), "run_id")
            .expr_as(
                col("r", "proposed").binary(PgBinOper::CastJsonField, "cancel"),
                "cancel",
            )
            .expr_as(col("c", "job_id"), "current_job")
            .column(("c", "staff"))
            .expr_as(col("p", "display_name"), "lecturer_name")
            .from_as(("private", "assignment_change_requests"), "r")
            .join_as(
                InnerJoin,
                ("private", "change_claims"),
                "c",
                col("c", "id").equals(("r", "claim_id")),
            )
            .join_as(CrossJoin, ("private", "change_actor"), "a", Expr::val(true))
            .join_as(
                LeftJoin,
                ("public", "profiles"),
                "p",
                col("p", "id")
                    .equals(("r", "lecturer_id"))
                    .and(col("c", "staff")),
            )
            .and_where(col("c", "staff"))
            .and_where(review_visible.or(regular_visible))
            .take()
    }

    pub(super) fn change_group() -> SelectStatement {
        let is_changed = |field| {
            distinct(
                col("r", "original").binary(PgBinOper::GetJsonField, field),
                col("r", "proposed").binary(PgBinOper::GetJsonField, field),
            )
        };
        let commissioned = Query::select()
            .expr(1)
            .from_as(("private", "claim_revenue_ledger"), "l")
            .and_where(col("l", "claim_id").equals(("r", "claim_id")))
            .take();
        let visible_group = Query::select()
            .expr(1)
            .from_as(("private", "change_visible"), "v")
            .and_where(col("v", "group_id").equals(("r", "shared_schedule_group_id")))
            .take();
        Query::select()
            .expr_as(col("r", "shared_schedule_group_id"), "group_id")
            .columns([
                ("r", "status"),
                ("r", "id"),
                ("r", "shared_schedule_offer_hash"),
            ])
            .expr_as(
                col("r", "original").binary(PgBinOper::CastJsonField, "course_run_id"),
                "run_id",
            )
            .expr_as(
                is_changed("amount")
                    .or(is_changed("total_amount"))
                    .or(is_changed("rate_unit")),
                "repriced",
            )
            .expr_as(Expr::exists(commissioned), "commissioned")
            .from_as(("private", "assignment_change_requests"), "r")
            .and_where(Expr::exists(visible_group))
            .take()
    }

    #[test]
    fn visibility_keeps_company_patch_and_shared_group_fences() {
        let visible = change_visible().to_string(sea_query::PostgresQueryBuilder);
        assert!(visible.contains(r#""r"."company_review_organisation_id" = "c"."customer_id""#));
        assert!(visible.contains(r#""r"."shared_schedule_group_id" IS NOT NULL"#));
        let group = change_group().to_string(sea_query::PostgresQueryBuilder);
        assert_eq!(group.matches("IS DISTINCT FROM").count(), 3);
        assert!(group.contains(r#""v"."group_id" = "r"."shared_schedule_group_id""#));
    }
}
#[path = "changes/source.rs"]
mod source;
mod write {
    use crate::commands::{Commands, member, path, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let claim = setting_uuid("luminovia.amend_claim");
        let permission = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "change_actor"))
                .take(),
        )
        .and(path().is_in([
            "/rpc/save_assignment_change",
            "/rpc/assignment_change_action",
            "/rpc/submit_company_assignment_change",
            "/rpc/decide_company_assignment_change",
        ]));
        let company = Expr::col("id")
            .in_subquery(
                Query::select()
                    .column("customer_id")
                    .from(("private", "change_claims"))
                    .and_where(Expr::col("id").eq(claim.clone()))
                    .take(),
            )
            .and(Expr::col("archived_at").is_null());
        let claims = Expr::col("id")
            .eq(claim.clone())
            .and(member("id", "change_claims", "id"));
        let other = member("lecturer_id", "amend_claims", "lecturer_id")
            .and(member("claim_id", "amend_claims", "id").not())
            .and(Expr::col("released_at").is_null());
        let requests = Expr::col("requester_id")
            .eq(uid())
            .and(Expr::col("company_review_patch").is_null())
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "amend_claims"), "c")
                    .and_where(
                        Expr::col(("c", "id")).equals(("assignment_change_requests", "claim_id")),
                    )
                    .and_where(
                        Expr::col(("c", "lecturer_id"))
                            .equals(("assignment_change_requests", "lecturer_id")),
                    )
                    .take(),
            ));
        let definitions = [
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                company,
                "select,update(id)",
            ),
            (
                "claims",
                "id,job_id,lecturer_id",
                "public.job_claims",
                claims,
                "select,update(id)",
            ),
            (
                "agreements",
                "id,parent_contract_id,version,effective_from,expires_at,status,revoked_at",
                "public.contracts",
                member("user_id", "amend_claims", "lecturer_id"),
                "select",
            ),
            (
                "other",
                "starts_at,ends_at",
                "public.assignment_sessions",
                other,
                "select",
            ),
            (
                "calendar",
                "starts_at,ends_at",
                "public.personal_events",
                member("user_id", "amend_claims", "lecturer_id"),
                "select",
            ),
            (
                "blocked",
                "starts_at,ends_at",
                "public.lecturer_availability",
                member("user_id", "amend_claims", "lecturer_id")
                    .and(Expr::col("kind").eq("unavailable")),
                "select",
            ),
            (
                "requests",
                "id,claim_id,requester_id,lecturer_id,reason,status,version,original,proposed,source_hash,manager_approved_by,manager_approved_at,lecturer_approved_at,created_at,updated_at,applied_at,requested_by_customer,shared_schedule_group_id,shared_schedule_offer_hash,requires_coordination,staff_direct,company_review_patch,company_review_organisation_id,company_review_price",
                "private.assignment_change_requests",
                requests,
                "select,insert(claim_id,requester_id,lecturer_id,reason,original,proposed,source_hash,requested_by_customer,requires_coordination),update(reason,proposed,requires_coordination,version,updated_at)",
            ),
            (
                "events",
                "change_id,actor_id,action,previous_version,snapshot",
                "private.assignment_change_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("saved"))
                    .and(member("change_id", "amend_requests", "id")),
                "insert",
            ),
            (
                "operations",
                "actor_id,request_id,payload,result",
                "private.assignment_change_operations",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
        ];
        c.install_built("amend_", permission, &definitions)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn assignment_change_writes_keep_routes_and_correlated_request_gates() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("reader_fixture"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for route in [
                "/rpc/save_assignment_change",
                "/rpc/assignment_change_action",
                "/rpc/submit_company_assignment_change",
                "/rpc/decide_company_assignment_change",
            ] {
                assert!(sql.contains(route));
            }
            assert!(sql.contains("luminovia.amend_claim"));
            assert!(sql.contains("amend_claims"));
            assert!(sql.contains("company_review_patch"));
            assert!(sql.contains("assignment_change_requests"));
            assert!(sql.contains("assignment_change_events"));
            assert!(
                sql.contains("update(reason,proposed,requires_coordination,version,updated_at)")
            );
        }
    }
}
// Both projections scope the course alias r independently. Return only
// presence flags, never learner identities, attempts or uploaded files.
pub(super) fn schedule_facts(query: &mut SelectStatement) -> &mut SelectStatement {
    let enrolment = |status| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_enrolments"), "e")
                .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("e", "status")).eq(status))
                .take(),
        )
    };
    let premium = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_premium_settings"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("s", "organisation_id")),
            )
            .and_where(Expr::col(("o", "id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .and_where(Expr::col(("s", "enabled")))
            .and_where(Expr::col(("s", "activation")))
            .take(),
    );
    let run = |relation, foreign_key| {
        Query::select()
            .expr(1)
            .from_as(("private", relation), "s")
            .and_where(Expr::col(("s", foreign_key)).equals(("r", "id")))
            .take()
    };
    query
        .expr_as(enrolment("completed"), "completed")
        .expr_as(enrolment("enrolled"), "active")
        .expr_as(premium, "premium")
        .expr_as(
            Expr::exists(run("course_completion_records", "run_id")),
            "certificates",
        )
        .expr_as(
            Expr::exists(run("course_quiz_attempts", "run_id")),
            "attempts",
        )
        .expr_as(
            Expr::exists(run("course_exam_documents", "run_id")),
            "documents",
        )
        .expr_as(
            Expr::exists(
                run("course_exam_settings", "run_id")
                    .and_where(Expr::col(("s", "required")))
                    .take(),
            ),
            "exam",
        )
        .expr_as(
            Expr::exists(
                run("course_readiness_settings", "course_run_id")
                    .and_where(Expr::col(("s", "confirmed_at")).is_not_null())
                    .take(),
            ),
            "ready",
        )
}

// A non-null client_course_requests.job_id is unique. The reader exposes
// comparisons only, never creation options, foreign run IDs or prices.
// Keep SQL NULL for incomplete metadata so the Rust rule can fail closed.
pub(super) fn request_facts(query: &mut SelectStatement) -> &mut SelectStatement {
    let option =
        |key| Expr::col(("request", "creation_options")).binary(PgBinOper::CastJsonField, key);
    query
        .expr_as(Expr::col(("request", "job_id")).is_not_null(), "requested")
        .expr_as(option("kind").eq("course_run_job"), "request_kind_matches")
        .expr_as(
            option("course_run_id").eq(Expr::col(("j", "course_run_id")).cast_as("text")),
            "request_run_matches",
        )
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("change_actor", scope::change_actor()),
    built_view!("change_claims", scope::change_claims()),
    built_view!("change_visible", scope::change_visible()),
    built_view!("change_group", scope::change_group()),
    built_view!("change_courses", schedule::change_courses()),
    built_view!("change_offer_facts", schedule::change_offer_facts()),
    built_view!("change_staffing", schedule::change_staffing()),
    built_view!("change_slots", schedule::change_slots()),
    built_view!("change_offer_slots", schedule::change_offer_slots()),
    built_view!("change_versions", source::change_versions()),
    built_view!("change_source_v4", source::change_source_v4()),
    built_view!("change_allocations", source::change_allocations()),
    built_view!("change_source_times", source::change_source_times()),
    built_view!("change_details", details::change_details()),
    built_view!("change_events", details::change_events()),
    built_view!("change_offer_terms", schedule::change_offer_terms()),
    built_view!("change_pinned", schedule::change_pinned()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn shared_facts_keep_distinct_aliases_and_nullable_request_checks() {
    let mut query = Query::select();
    let sql = request_facts(&mut query).to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("request_kind_matches") && sql.contains("request_run_matches"));
    assert!(sql.contains("course_run_job"));
    assert!(!sql.contains("COALESCE"));
    let mut query = Query::select();
    let sql = schedule_facts(&mut query).to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(sql.matches("EXISTS").count(), 8);
    assert!(sql.contains(r#""o"."id" = "r"."organisation_id""#));
    assert!(sql.contains("confirmed_at"));
}
