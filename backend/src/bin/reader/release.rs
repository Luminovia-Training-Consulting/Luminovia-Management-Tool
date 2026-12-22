//! Release operations bind an authorized claim. Existing access from course
//! enrolment and explicit chat membership is independent of that claim.
use super::{Projection, commands::Commands};

mod claims {
    //! Claim and withdrawal read projections used by assignment release flows.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn release_claims_v2() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "lecturer_id"),
                ("c", "status"),
            ])
            .expr_as(Expr::col(("c", "lecturer_id")).equals(("a", "id")), "own")
            .column(("j", "title"))
            .column(("j", "course_run_id"))
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "invoice_items"), "i")
                        .and_where(Expr::col(("i", "claim_id")).equals(("c", "id")))
                        .take(),
                ),
                "invoiced",
            )
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "emergency_assignment_days"), "e")
                        .and_where(Expr::col(("e", "source_claim_id")).equals(("c", "id")))
                        .take(),
                ),
                "emergency",
            )
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "market_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "manager"))
                    .or(Expr::col(("a", "id")).equals(("c", "lecturer_id")))
                    .or(Expr::col(("c", "id")).in_subquery(
                        Query::select()
                            .column("id")
                            .from(("private", "decision_target"))
                            .take(),
                    ))
                    .or(crate::commands::path()
                        .eq("/rpc/claim_replacement")
                        .and(Expr::col(("a", "teacher")).and(super::target::replacement())))
                    .or(crate::commands::path()
                        .eq("/rpc/respond_job_substitution")
                        .and(super::target::substitution())),
            )
            .take()
    }
    pub(super) fn release_session_times() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("c", "id")), "claim_id")
            .column(("s", "starts_at"))
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "release_claims_v2"),
                "c",
                Expr::col(("c", "id")).equals(("s", "claim_id")),
            )
            .take()
    }
    pub(super) fn release_items_v2() -> SelectStatement {
        Query::select()
            .columns([
                ("w", "id"),
                ("w", "claim_id"),
                ("w", "lecturer_id"),
                ("w", "reason"),
                ("w", "review_reason"),
                ("w", "status"),
                ("w", "created_at"),
                ("w", "resolved_at"),
            ])
            .columns([("c", "job_id"), ("c", "title")])
            .expr_as(Expr::col(("c", "status")), "claim_status")
            .columns([
                ("c", "invoiced"),
                ("c", "own"),
                ("c", "emergency"),
                ("p", "display_name"),
            ])
            .from_as(("private", "assignment_withdrawals"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("private", "release_claims_v2"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("w", "claim_id"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("w", "lecturer_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("w", "lecturer_id")),
            )
            .take()
    }
    pub(super) fn release_facts() -> SelectStatement {
        Query::select()
            .column(("c", "id"))
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "jobs"), "j")
                        .join_as(
                            JoinType::InnerJoin,
                            ("public", "job_claims"),
                            "a",
                            Expr::col(("a", "job_id")).equals(("j", "id")),
                        )
                        .and_where(Expr::col(("j", "course_run_id")).equals(("c", "course_run_id")))
                        .and_where(Expr::col(("a", "lecturer_id")).equals(("c", "lecturer_id")))
                        .and_where(Expr::col(("a", "status")).eq("confirmed"))
                        .take(),
                ),
                "teaches",
            )
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "course_enrolments"), "e")
                        .and_where(Expr::col(("e", "course_run_id")).equals(("c", "course_run_id")))
                        .and_where(Expr::col(("e", "user_id")).equals(("c", "lecturer_id")))
                        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
                        .take(),
                ),
                "enrolled",
            )
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "jobs"), "j")
                        .and_where(Expr::col(("j", "course_run_id")).equals(("c", "course_run_id")))
                        .and_where(Expr::col(("j", "status")).eq("draft"))
                        .and_where(Expr::col(("j", "id")).ne(Expr::col(("c", "job_id"))))
                        .take(),
                ),
                "other_draft",
            )
            .from_as(("private", "release_target"), "c")
            .take()
    }
}
mod decision {
    //! Company decision facts and the finance review scope.
    use crate::commands::{path, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    pub(super) fn decision_target() -> SelectStatement {
        let billed = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "invoice_items"), "x")
                .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
                .take(),
        );
        let emergency = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "emergency_assignment_days"), "e")
                .and_where(Expr::col(("e", "source_claim_id")).equals(("c", "id")))
                .take(),
        );
        let owners = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_job_owners"), "o")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "dashboard_memberships"),
                    "m",
                    Expr::col(("m", "organisation_id")).equals(("o", "organisation_id")),
                )
                .and_where(Expr::col(("o", "job_id")).equals(("c", "job_id")))
                .take(),
        );
        let finance = finance();
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "lecturer_id"),
                ("c", "status"),
            ])
            .expr_as(Expr::col(("c", "lecturer_id")).eq(uid()), "own")
            .expr_as(billed, "billed")
            .expr_as(emergency, "emergency")
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.release_id")))
            .and_where(
                (path()
                    .is_in([
                        "/rpc/decide_company_lecturer",
                        "/rpc/release_company_rejection",
                    ])
                    .and(owners))
                .or(path()
                    .eq("/rpc/resolve_company_invoice_rejection")
                    .and(finance)),
            )
            .take()
    }

    pub(super) fn decision_pending() -> SelectStatement {
        let finance = finance();
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("j", "title"),
                ("p", "display_name"),
                ("d", "decided_at"),
            ])
            .from_as(("private", "company_lecturer_decisions"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("d", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .and_where(Expr::col(("d", "decision")).eq("review_required"))
            .and_where(finance)
            .take()
    }

    pub(super) fn decision_invoices() -> SelectStatement {
        let paid = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "payment_records"), "p")
                .and_where(Expr::col(("p", "invoice_id")).equals(("i", "id")))
                .and_where(Expr::col(("p", "voided_at")).is_null())
                .take(),
        );
        Query::select()
            .columns([
                ("x", "claim_id"),
                ("i", "id"),
                ("i", "number"),
                ("i", "status"),
                ("i", "created_at"),
                ("x", "active"),
            ])
            .expr_as(paid, "paid")
            .from_as(("public", "invoice_items"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "decision_pending"),
                "d",
                Expr::col(("d", "id")).equals(("x", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id")).equals(("x", "invoice_id")),
            )
            .take()
    }

    pub(super) fn decision_sessions() -> SelectStatement {
        Query::select()
            .column(("s", "starts_at"))
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "decision_target"),
                "t",
                Expr::col(("t", "id")).equals(("s", "claim_id")),
            )
            .and_where(Expr::col(("s", "released_at")).is_null())
            .take()
    }

    fn finance() -> Expr {
        Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column("finance")
                    .from(("private", "analytics_actor"))
                    .take()
                    .into(),
            ),
        )
    }
}
mod handover {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn manager() -> Expr {
        crate::commands::scalar_field("market_actor", "manager")
    }
    pub(super) fn release_managers() -> SelectStatement {
        let target = Query::select()
            .expr(Expr::val(1))
            .from(("private", "release_target"))
            .take();
        crate::reader_scope::job_managers(target)
    }
    pub(super) fn release_successors() -> SelectStatement {
        let roles = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]))
            .take();
        Query::select()
            .expr_as(Expr::col(("r", "id")), "room_id")
            .columns([("c", "lecturer_id"), ("c", "created_at"), ("c", "id")])
            .from_as(("private", "release_target"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "job_id"))
                    .equals(("a", "job_id"))
                    .and(Expr::col(("r", "kind")).eq("lecturer_course")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("m", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("a", "job_id"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("m", "user_id")))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active")).eq(true)),
            )
            .and_where(Expr::exists(roles))
            .take()
    }
    pub(super) fn handover_claims() -> SelectStatement {
        let billed = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "accounting_customer_items"), "x")
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .take();
        let occupied = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "other")
            .and_where(Expr::col(("other", "job_id")).equals(("c", "job_id")))
            .and_where(Expr::col(("other", "status")).eq("confirmed"))
            .and_where(Expr::col(("other", "id")).ne(Expr::col(("c", "id"))))
            .take();
        let block = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "training_block_imports"), "b")
            .and_where(Expr::col(("b", "job_id")).equals(("c", "job_id")))
            .take();
        let courses = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("courses.manage"))
            .take();
        let staff = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["admin", "management"]))
            .take();
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "lecturer_id"),
                ("c", "status"),
                ("c", "invoiced"),
                ("c", "emergency"),
            ])
            .expr_as(Expr::col(("j", "status")), "job_status")
            .expr_as(Expr::exists(billed), "billed")
            .expr_as(Expr::exists(occupied), "occupied")
            .expr_as(Expr::exists(block), "block")
            .expr_as(Expr::exists(courses), "courses")
            .expr_as(Expr::exists(staff), "staff")
            .from_as(("private", "release_claims_v2"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(manager())
            .take()
    }
    pub(super) fn handover_sessions() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("s", "released_at"),
            ])
            .from_as(("private", "handover_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id")).equals(("c", "id")),
            )
            .take()
    }
    pub(super) fn handover_blocks() -> SelectStatement {
        Query::select()
            .columns(["job_id", "provisional", "authorized_publication"])
            .from(("private", "training_block_imports"))
            .and_where(manager())
            .take()
    }
    pub(super) fn handover_training_ends() -> SelectStatement {
        let reserved = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "training_block_responses"), "r")
            .and_where(Expr::col(("r", "job_id")).equals(("b", "job_id")))
            .and_where(Expr::col(("r", "lecturer_id")).equals(("q", "lecturer_id")))
            .and_where(Expr::col(("r", "response")).eq("reserved"))
            .take();
        let active = Query::select()
            .column(("x", "ends_at"))
            .from_as(("private", "training_block_imports"), "other")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("other", "job_id"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("q", "lecturer_id")))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "x",
                Expr::col(("x", "claim_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("x", "released_at")).is_null()),
            )
            .and_where(Expr::col(("other", "job_id")).ne(Expr::col(("b", "job_id"))))
            .and_where(Expr::col(("other", "organisation_id")).equals(("b", "organisation_id")))
            .and_where(Expr::col(("other", "module_key")).equals(("b", "module_key")))
            .take();
        Query::select()
            .columns([("b", "job_id"), ("q", "lecturer_id"), ("q", "state")])
            .expr_as(Expr::exists(reserved), "reserved")
            .expr(Expr::col(("s", "ends_at")))
            .from_as(("private", "training_block_imports"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("private", "training_module_qualifications"),
                "q",
                Expr::col(("q", "organisation_id"))
                    .equals(("b", "organisation_id"))
                    .and(Expr::col(("q", "module_key")).equals(("b", "module_key"))),
            )
            .join_lateral(JoinType::LeftJoin, active, "s", Expr::val(true))
            .and_where(manager())
            .take()
    }
}
mod target {
    use crate::commands::{path, setting_uuid};
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgFunc,
    };

    pub(super) fn replacement() -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "replacement_offers"), "o")
                .and_where(Expr::col(("o", "original_claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("o", "status")).eq("open"))
                .and_where(Expr::col(("o", "id")).eq(setting_uuid("luminovia.replacement_id")))
                .and_where(Expr::col(("o", "mode")).eq("open").or(
                    Expr::col(("a", "id")).eq(PgFunc::any(Expr::col(("o", "invited_user_ids")))),
                ))
                .take(),
        )
    }

    pub(super) fn substitution() -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "job_substitutions"), "sub")
                .and_where(Expr::col(("sub", "original_claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("sub", "target_user_id")).equals(("a", "id")))
                .and_where(Expr::col(("sub", "id")).eq(setting_uuid("luminovia.substitution_id")))
                .and_where(Expr::col(("sub", "status")).is_in(["pending", "accepting"]))
                .take(),
        )
    }

    pub(super) fn release_target() -> SelectStatement {
        let claim = || Expr::col(("c", "id"));
        let manager = || Expr::col(("a", "manager"));
        let teacher = || Expr::col(("a", "teacher"));
        let own = || Expr::col(("c", "own"));
        let can_delegate = || manager().or(teacher().and(own()));
        let decision = claim().in_subquery(
            Query::select()
                .column("id")
                .from(("private", "decision_target"))
                .take(),
        );
        let permitted = decision
            .or(path()
                .eq("/rpc/claim_replacement")
                .and(teacher())
                .and(replacement()))
            .or(path()
                .is_in([
                    "/rpc/request_replacement",
                    "/rpc/propose_job_substitution",
                    "/rpc/substitution_candidates",
                ])
                .and(can_delegate()))
            .or(path()
                .eq("/rpc/respond_job_substitution")
                .and(teacher())
                .and(substitution()))
            .or(path()
                .is_in([
                    "/rpc/request_assignment_withdrawal",
                    "/rpc/report_assignment_sick_day",
                ])
                .and(own())
                .and(teacher()))
            .or(path().eq("/rpc/cancel_job_assignment").and(can_delegate()))
            .or(manager().and(path().is_in([
                "/rpc/review_assignment_withdrawal",
                "/rpc/replace_job_lecturer",
                "/rpc/assignment_change_action",
            ])));
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "lecturer_id"),
                ("c", "course_run_id"),
            ])
            .from_as(("private", "release_claims_v2"), "c")
            .join_as(
                JoinType::CrossJoin,
                ("private", "market_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(claim().eq(setting_uuid("luminovia.release_id")))
            .and_where(permitted)
            .take()
    }
}
mod write_decision {
    use crate::commands::{Commands, path, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let target = Query::select()
            .column("id")
            .from(("private", "decision_target"))
            .take();
        let decision_gate = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "decision_target"))
                .take(),
        );
        let rejection_claims = Query::select()
            .column(("c", "id"))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "decision_target"),
                "d",
                Expr::col(("d", "job_id"))
                    .equals(("c", "job_id"))
                    .and(Expr::col(("d", "lecturer_id")).equals(("c", "lecturer_id"))),
            )
            .take();
        let invoice_ids = Query::select()
            .column(("i", "id"))
            .from_as(("private", "decision_invoices"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "decision_target"),
                "d",
                Expr::col(("d", "id")).equals(("i", "claim_id")),
            )
            .take();
        let actions = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("result").in_subquery(target.clone()));
        let audit = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("resource_id").in_subquery(target.clone()))
            .and(Expr::col("action").is_in([
                "company.lecturer_rejection_released",
                "company.lecturer_rejection_finance_review",
                "company.lecturer_accepted",
                "company.lecturer_rejected",
                "company.rejection_finance_resolved",
            ]));
        c.install_built("decision_write_", decision_gate, &[
        ("profiles", "id", "public.profiles", Expr::col("id").eq(uid()).and(Expr::col("active")), "select,update(id)"),
        ("items", "claim_id,decision,decided_by,decided_at", "private.company_lecturer_decisions", Expr::col("claim_id").in_subquery(target.clone()), "select,insert(claim_id,decision,decided_by),update(decision,decided_by,decided_at)"),
        ("rejections", "claim_id,rejection_released_at,rejection_released_by", "private.company_lecturer_decisions", path().eq("/rpc/release_company_rejection").and(Expr::col("decision").eq("rejected")).and(Expr::col("claim_id").in_subquery(rejection_claims)), "select,update(rejection_released_at,rejection_released_by)"),
        ("invoices", "id", "public.invoices", path().eq("/rpc/resolve_company_invoice_rejection").and(Expr::col("id").in_subquery(invoice_ids)), "select,update(id)"),
        ("reviews", "claim_id,reviewer_id,note", "private.company_rejection_finance_resolutions", path().eq("/rpc/resolve_company_invoice_rejection").and(Expr::col("claim_id").in_subquery(target.clone())), "select(claim_id),insert"),
        ("actions", "actor_id,request_id,payload,result", "private.job_lifecycle_requests", actions, "insert"),
        ("audit", "actor_id,action,resource_id,details", "public.audit_events", audit, "insert"),
    ])?;

        let market = scalar(
            Query::select()
                .column("manager")
                .from(("private", "market_actor"))
                .take(),
        )
        .and(path().eq("/rpc/replace_job_lecturer"));
        let release_target = Query::select()
            .column("job_id")
            .from(("private", "release_target"))
            .take();
        let teacher = Query::select()
            .column("teacher")
            .from(("private", "allocation_scope"))
            .take();
        c.install_built(
            "handover_write_",
            market,
            &[
                (
                    "blocks",
                    "job_id,authorized_publication",
                    "private.training_block_imports",
                    Expr::col("job_id").eq(scalar(release_target)),
                    "select,update(authorized_publication)",
                ),
                (
                    "approvals",
                    "job_id,lecturer_id,request_id,approved_by,reason",
                    "private.training_block_assignment_approvals",
                    Expr::col("job_id")
                        .eq(scalar(
                            Query::select()
                                .column("job_id")
                                .from(("private", "release_target"))
                                .take(),
                        ))
                        .and(Expr::col("lecturer_id").eq(scalar(teacher)))
                        .and(Expr::col("approved_by").eq(uid())),
                    "insert",
                ),
            ],
        )?;
        Ok(())
    }

    fn scalar(query: SelectStatement) -> Expr {
        Expr::SubQuery(None, Box::new(query.into()))
    }
}
mod write_release {
    use crate::commands::{Commands, member, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn target(field: &'static str) -> Expr {
        crate::commands::scalar_field("release_target", field)
    }

    fn room_scope(kind: &'static str, field: &'static str) -> Expr {
        Expr::col(field)
            .eq(target(field))
            .and(Expr::col("kind").eq(kind))
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let actor_gate = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "market_actor"))
                .and_where(Expr::col("teacher").or(Expr::col("manager")))
                .take(),
        );
        c.install_built(
            "release_write_",
            actor_gate,
            &[
                (
                    "commands",
                    "actor_id,request_id,payload,withdrawal_id",
                    "private.assignment_withdrawal_commands",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
                (
                    "actions",
                    "actor_id,request_id,payload,result",
                    "private.job_lifecycle_requests",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
            ],
        )?;

        // Keep the original retirement hook active for inconsistent historical rows.
        let pending = |table, key| {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", table), "pending")
                    .and_where(Expr::col(("pending", key)).equals(("t", "id")))
                    .and_where(Expr::col(("pending", "status")).eq("pending"))
                    .take(),
            )
        };
        let retired = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "release_target"), "t")
            .and_where(pending("assignment_withdrawals", "claim_id").not())
            .and_where(pending("job_substitutions", "original_claim_id").not())
            .take();
        c.guard("release_retired", Expr::exists(retired))?;

        let has_target = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "release_target"))
                .take(),
        );
        let claim = || Expr::col("claim_id").eq(target("id"));
        let lecturer = || Expr::col("user_id").eq(target("lecturer_id"));
        let room = || member("room_id", "release_write_rooms", "id");
        let notice = |kind, field| {
            Expr::col("kind")
                .eq(kind)
                .and(Expr::col("resource_id").eq(target(field)))
        };
        c.install_built("release_write_", has_target, &[
        ("claims", "id,status", "public.job_claims", Expr::col("id").eq(target("id")), "select,update(status)"),
        ("jobs", "id,status,capacity,lifecycle_version,claim_deadline", "public.jobs", Expr::col("id").eq(target("job_id")), "select,update(capacity,status,lifecycle_version,claim_deadline)"),
        ("slots", "claim_id,released_at", "public.assignment_sessions", claim(), "select,update(released_at)"),
        ("events", "claim_id,actor_id,event_type", "public.claim_events", Expr::col("actor_id").eq(uid()).and(claim()).and(Expr::col("event_type").is_in(["cancelled", "substituted_out", "emergency_day_released"])), "insert"),
        ("items", "id,claim_id,lecturer_id,status,reason,review_reason,reviewed_by,resolved_at", "private.assignment_withdrawals", claim().and(Expr::col("lecturer_id").eq(target("lecturer_id"))), "select,insert(claim_id,lecturer_id,status,reason,resolved_at),update(status,review_reason,reviewed_by,resolved_at)"),
        ("audit", "actor_id,action,resource_id,details", "public.audit_events", Expr::col("actor_id").eq(uid()).and(Expr::col("action").is_in([
            "claim.cancelled", "assignment.emergency_day_released", "assignment.withdrawal_pending",
            "assignment.withdrawal_approved", "assignment.withdrawal_rejected", "assignment.withdrawal_withdrawn",
            "job.reopened_after_assignment_release", "assignment.lecturer_replaced",
        ])), "insert"),
        ("notices", "user_id,kind,resource_id,read_at,created_at,id", "public.notifications",
            notice("job_reopened", "job_id").or(notice("claim_cancelled", "id")).or(Expr::col("kind").is_in([
                "assignment_withdrawal_requested", "assignment_withdrawal_withdrawn", "assignment_withdrawal_approved", "assignment_withdrawal_rejected",
            ]).and(member("resource_id", "release_write_items", "id"))), "select,insert(user_id,kind,resource_id),update(read_at,created_at)"),
        ("runs", "id", "public.course_runs", Expr::col("id").eq(target("course_run_id")), "select,update(id)"),
        ("rooms", "id,owner_id,kind", "public.chat_rooms", room_scope("lecturer_course", "job_id").or(room_scope("participant_course", "course_run_id")), "select,update(owner_id)"),
        ("members", "room_id,user_id,removed_at", "public.chat_members", room().and(lecturer()), "select,update(removed_at)"),
        ("origins", "room_id,user_id,assignment,manual,unknown", "private.participant_chat_origins", room().and(lecturer()), "select,update(assignment)"),
    ])
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("decision_target", decision::decision_target()),
    built_view!("decision_pending", decision::decision_pending()),
    built_view!("decision_invoices", decision::decision_invoices()),
    built_view!("decision_sessions", decision::decision_sessions()),
    built_view!("release_claims_v2", claims::release_claims_v2()),
    built_view!("release_session_times", claims::release_session_times()),
    built_view!("release_items_v2", claims::release_items_v2()),
    built_view!("release_target", target::release_target()),
    built_view!("release_facts", claims::release_facts()),
    built_view!("release_managers", handover::release_managers()),
    built_view!("release_successors", handover::release_successors()),
    built_view!("handover_claims", handover::handover_claims()),
    built_view!("handover_sessions", handover::handover_sessions()),
    built_view!("handover_blocks", handover::handover_blocks()),
    built_view!("handover_training_ends", handover::handover_training_ends()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write_decision::commands(c)?;
    write_release::commands(c)
}
#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn release_target_keeps_request_pins_and_actor_restrictions() {
        let sql = target::release_target().to_string(PostgresQueryBuilder);
        for condition in [
            "'luminovia.release_id'",
            "'luminovia.replacement_id'",
            "'luminovia.substitution_id'",
            r#""a"."id" = ANY("o"."invited_user_ids")"#,
            r#""sub"."target_user_id" = "a"."id""#,
            r#""sub"."status" IN ('pending', 'accepting')"#,
            r#""a"."teacher" AND "c"."own""#,
        ] {
            assert!(sql.contains(condition), "{condition} missing from {sql}");
        }
    }

    #[test]
    fn retirement_and_withdrawal_writes_keep_the_lecturer_guard() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("release_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        let (_, items) = sql
            .split_once("create or replace view private.release_write_items ")
            .unwrap();
        let (definition, _) = items.split_once(';').unwrap();
        assert!(
            definition.contains(r#""claim_id" = (SELECT "id" FROM "private"."release_target")"#)
        );
        assert!(
            definition.contains(
                r#""lecturer_id" = (SELECT "lecturer_id" FROM "private"."release_target")"#
            )
        );
        assert!(sql.contains(r#""pending"."claim_id" = "t"."id""#));
        assert!(sql.contains(r#""pending"."original_claim_id" = "t"."id""#));
    }
}
