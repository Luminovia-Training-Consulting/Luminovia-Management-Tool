use super::{Projection, commands::Commands};

mod dates {
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    pub(super) fn handoff_dates() -> SelectStatement {
        Query::select()
            .columns([
                ("t", "id"),
                ("t", "starts_at"),
                ("t", "ends_at"),
                ("t", "released_at"),
            ])
            .expr_as(
                Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
                "mode",
            )
            .column(("d", "overrides_enabled"))
            .expr_as(
                Expr::col(("ov", "config")).binary(PgBinOper::CastJsonField, "mode"),
                "override_mode",
            )
            .from_as(("private", "release_target"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "t",
                Expr::col(("t", "claim_id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "job_sessions"),
                "s",
                Expr::col(("s", "job_id"))
                    .equals(("a", "job_id"))
                    .and(Expr::col(("s", "starts_at")).equals(("t", "starts_at")))
                    .and(Expr::col(("s", "ends_at")).equals(("t", "ends_at"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("a", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_session_delivery"),
                "ov",
                Expr::col(("ov", "course_session_id")).equals(("s", "course_session_id")),
            )
            .take()
    }
    pub(super) fn handoff_parties() -> SelectStatement {
        let proposer = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).equals(("p", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "rp",
                Expr::col(("rp", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("p", "id")).equals(("s", "proposed_by")))
            .and_where(Expr::col(("p", "active")).eq(true))
            .and_where(Expr::col(("rp", "permission")).eq("jobs.manage"))
            .take();
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "job_id"),
                ("s", "original_claim_id"),
                ("s", "target_user_id"),
                ("s", "proposed_by"),
                ("c", "lecturer_id"),
            ])
            .expr_as(Expr::exists(proposer), "proposer_can_manage")
            .from_as(("private", "job_substitutions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "handoff_history"),
                "h",
                Expr::col(("h", "id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("s", "original_claim_id")),
            )
            .take()
    }
}
mod history {
    //! Role-aware handoff history and typed source facts.
    use crate::{commands::path, reader_scope::grant};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn handoff_history() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "job_id"),
                ("s", "original_claim_id"),
                ("s", "target_user_id"),
            ])
            .expr_as(Expr::col(("target", "display_name")), "target_name")
            .expr_as(Expr::col(("proposer", "display_name")), "proposer_name")
            .expr_as(
                Expr::col(("s", "target_user_id")).equals(("a", "id")),
                "recipient",
            )
            .expr_as(
                Expr::col(("s", "proposed_by")).equals(("a", "id")),
                "proposer",
            )
            .expr_as(
                Expr::col(("c", "lecturer_id")).equals(("a", "id")),
                "original",
            )
            .column(("a", "manager"))
            .expr_as(Expr::col(("s", "pricing_context")).is_not_null(), "priced")
            .columns([
                ("s", "reason"),
                ("s", "status"),
                ("s", "expires_at"),
                ("s", "created_at"),
                ("s", "accepted_claim_id"),
            ])
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_customer_jobs"), "j")
                        .and_where(Expr::col(("j", "id")).equals(("s", "job_id")))
                        .take(),
                ),
                "released",
            )
            .expr_as(grant("finance.gross.read"), "gross")
            .from_as(("private", "job_substitutions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("s", "original_claim_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "market_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "target",
                Expr::col(("target", "id")).equals(("s", "target_user_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "proposer",
                Expr::col(("proposer", "id")).equals(("s", "proposed_by")),
            )
            .and_where(
                Expr::col(("s", "target_user_id"))
                    .equals(("a", "id"))
                    .or(Expr::col(("s", "proposed_by")).equals(("a", "id")))
                    .or(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                    .or(Expr::col(("a", "manager"))),
            )
            .take()
    }
    pub(super) fn handoff_quotes() -> SelectStatement {
        Query::select()
            .columns([("s", "id"), ("s", "quote"), ("s", "quote_hash")])
            .from_as(("private", "job_substitutions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "handoff_history"),
                "h",
                Expr::col(("h", "id")).equals(("s", "id")),
            )
            .and_where(can_read_quote())
            .take()
    }
    pub(super) fn handoff_terms() -> SelectStatement {
        let terms = Expr::col(("s", "quote")).sub(
            Expr::val("{amount,total_amount,currency,rate_unit,terms,terms_version}")
                .cast_as("text[]"),
        );
        Query::select()
            .column(("s", "id"))
            .expr_as(terms, "terms")
            .from_as(("private", "job_substitutions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "handoff_history"),
                "h",
                Expr::col(("h", "id")).equals(("s", "id")),
            )
            .and_where(can_read_quote().not())
            .take()
    }
    pub(super) fn handoff_source() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "lecturer_id"),
                ("c", "status"),
                ("c", "currency"),
                ("c", "rate_unit"),
                ("c", "amount"),
                ("c", "total_amount"),
                ("c", "terms"),
                ("c", "terms_version"),
            ])
            .columns([
                ("j", "title"),
                ("j", "customer_name"),
                ("j", "location"),
                ("j", "delivery_type"),
                ("j", "time_zone"),
            ])
            .expr_as(Expr::col(("j", "status")), "job_status")
            .columns([
                ("j", "capacity"),
                ("j", "lifecycle_version"),
                ("j", "requires_contract"),
                ("j", "company_internal"),
                ("r", "organisation_id"),
                ("r", "own_lecturers_only"),
                ("r", "archived_at"),
                ("o", "pricing_mode"),
            ])
            .expr_as(Expr::col(("o", "organisation_id")), "customer")
            .columns([("o", "gross_amount"), ("o", "gross_total_amount")])
            .expr_as(Expr::col(("o", "currency")), "gross_currency")
            .columns([
                ("o", "platform_percent"),
                ("o", "platform_total_amount"),
                ("o", "regular_percent"),
                ("o", "senior_percent"),
                ("o", "policy_version"),
                ("o", "platform_percent_override"),
                ("o", "platform_share_fixed_total"),
                ("o", "platform_share_per_teaching_day"),
                ("o", "training_components"),
                ("o", "training_creation_preset"),
            ])
            .expr_as(Expr::col(("l", "claim_id")), "ledger")
            .expr_as(Expr::col(("l", "organisation_id")), "booked_customer")
            .expr_as(Expr::col(("l", "currency")), "booked_currency")
            .expr_as(Expr::col(("l", "gross_amount")), "booked_rate")
            .expr_as(Expr::col(("l", "gross_total_amount")), "booked_total")
            .expr_as(Expr::col(("l", "platform_percent")), "booked_percent")
            .expr_as(Expr::col(("l", "platform_total_amount")), "booked_platform")
            .expr_as(Expr::col(("l", "lecturer_net_amount")), "booked_net")
            .expr_as(Expr::col(("l", "lecturer_net_total_amount")), "booked_fee")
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
            .from_as(("private", "release_target"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("o", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "claim_revenue_ledger"),
                "l",
                Expr::col(("l", "claim_id")).equals(("c", "id")),
            )
            .and_where(path().is_in([
                "/rpc/request_replacement",
                "/rpc/claim_replacement",
                "/rpc/substitution_candidates",
                "/rpc/propose_job_substitution",
                "/rpc/respond_job_substitution",
            ]))
            .take()
    }

    fn can_read_quote() -> Expr {
        Expr::col(("h", "gross")).or(Expr::col(("h", "recipient")).and(Expr::col(("h", "priced"))))
    }
}
mod waiting {
    //! A lecturer's own waitlist entries and matching context.
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn waiting_own() -> SelectStatement {
        let visible = Expr::col(("v", "id")).is_not_null();
        let exempt = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "lecturer_takeover_exemptions"), "x")
                .and_where(Expr::col(("x", "lecturer_id")).eq(uid()))
                .take(),
        );
        Query::select()
            .columns([
                ("w", "job_id"),
                ("w", "joined_at"),
                ("j", "title"),
                ("j", "status"),
            ])
            .expr_as(visible, "visible")
            .column(("r", "teaching_language"))
            .expr_as(Expr::col(("p", "teaching_languages")), "languages")
            .expr_as(Expr::col(("m", "teaching_languages")), "required")
            .expr_as(
                Expr::col(("m", "qualification_topics")).cast_as("text[]"),
                "qualifications",
            )
            .expr_as(Expr::col(("m", "document_evidence_required")), "evidence")
            .expr_as(exempt, "exempt")
            .from_as(("private", "job_waitlist"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_teacher_jobs"),
                "u",
                Expr::col(("u", "id")).equals(("w", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("w", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "reader_visible_jobs"),
                "v",
                Expr::col(("v", "id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "lecturer_matching_preferences"),
                "p",
                Expr::col(("p", "user_id")).equals(("w", "user_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_matching_requirements"),
                "m",
                Expr::col(("m", "job_id")).equals(("w", "job_id")),
            )
            .and_where(Expr::col(("w", "user_id")).eq(uid()))
            .take()
    }

    pub(super) fn waiting_subjects() -> SelectStatement {
        Query::select()
            .columns([("s", "job_id"), ("s", "topic_id")])
            .from_as(("private", "waiting_own"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_requirements"),
                "s",
                Expr::col(("s", "job_id")).equals(("w", "job_id")),
            )
            .take()
    }

    pub(super) fn waiting_times() -> SelectStatement {
        Query::select()
            .columns([("t", "job_id"), ("t", "ends_at")])
            .from_as(("private", "waiting_own"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_sessions"),
                "t",
                Expr::col(("t", "job_id")).equals(("w", "job_id")),
            )
            .take()
    }
}
mod write_handoff {
    use crate::commands::{Commands, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let close_gate = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "release_target"))
                .take(),
        );
        let notice_target = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "handoff_close_pending"), "x")
            .and_where(Expr::col(("x", "id")).equals(("notifications", "resource_id")))
            .and_where(Expr::col(("x", "target_user_id")).equals(("notifications", "user_id")))
            .take();
        let market_paths = [
            "/rpc/respond_job_substitution",
            "/rpc/report_assignment_sick_day",
        ];
        let market_ids = Query::select()
            .column("id")
            .from(("private", "handoff_close_market"))
            .take();
        c.install_built(
            "handoff_close_",
            close_gate,
            &[
                (
                    "pending",
                    "id,status,resolved_at,target_user_id",
                    "private.job_substitutions",
                    Expr::col("original_claim_id").eq(target_key("id")),
                    "select,update(status,resolved_at)",
                ),
                (
                    "notice",
                    "user_id,kind,resource_id,id,created_at",
                    "public.notifications",
                    Expr::col("kind")
                        .eq("substitution_closed")
                        .and(Expr::exists(notice_target)),
                    "select,insert(user_id,kind,resource_id)",
                ),
                (
                    "market",
                    "id,status,version",
                    "private.replacement_offers",
                    Expr::col("original_claim_id")
                        .eq(target_key("id"))
                        .and(path().is_in(market_paths)),
                    "select,update(status,version)",
                ),
                (
                    "events",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").eq("replacement.superseded_by_directed_handover"))
                        .and(Expr::col("resource_id").in_subquery(market_ids)),
                    "insert",
                ),
            ],
        )?;

        let handoff_gate = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "market_actor"))
                .take(),
        )
        .and(path().is_in([
            "/rpc/request_replacement",
            "/rpc/claim_replacement",
            "/rpc/propose_job_substitution",
            "/rpc/respond_job_substitution",
        ]));
        let offer_visible = Expr::col("proposed_by")
            .eq(uid())
            .or(Expr::col("target_user_id").eq(uid()))
            .or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "release_claims_v2"), "c")
                    .and_where(
                        Expr::col(("c", "id")).equals(("job_substitutions", "original_claim_id")),
                    )
                    .take(),
            ))
            .or(scalar_field("market_actor", "manager"));
        let notice_party = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "handoff_parties"), "p")
            .and_where(Expr::col(("p", "id")).equals(("notifications", "resource_id")))
            .and_where(Expr::col(("notifications", "user_id")).is_in([
                Expr::col(("p", "target_user_id")),
                Expr::col(("p", "proposed_by")),
                Expr::col(("p", "lecturer_id")),
            ]))
            .take();
        c.install_built("handoff_write_", handoff_gate, &[
        ("people", "id,active", "public.profiles", Expr::val(true), "select,update(id)"),
        ("offers", "id,job_id,original_claim_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,pricing_context,status,expires_at,accepted_claim_id,accept_request_id,resolved_at", "private.job_substitutions", offer_visible, "select,update(status,resolved_at,accepted_claim_id,accept_request_id)"),
        ("new", "id,job_id,original_claim_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,pricing_context,expires_at", "private.job_substitutions", Expr::col("proposed_by").eq(uid()).and(Expr::col("original_claim_id").eq(target_key("id"))).and(Expr::col("job_id").eq(target_key("job_id"))), "insert,select(id)"),
        ("jobs", "id", "public.jobs", member("id", "handoff_parties", "job_id").or(Expr::col("id").eq(target_key("job_id"))), "select,update(id)"),
        ("claims", "id,status,lecturer_id,job_id", "public.job_claims", member("id", "handoff_parties", "original_claim_id").or(Expr::col("id").eq(target_key("id"))).or(Expr::col("lecturer_id").eq(uid())), "select,update(id)"),
        ("notices", "user_id,kind,resource_id,id,created_at", "public.notifications", Expr::col("kind").is_in(["substitution_proposed", "substitution_closed"]).and(Expr::exists(notice_party)), "select,insert(user_id,kind,resource_id)"),
        ("audit", "actor_id,action,resource_id,details", "public.audit_events", Expr::col("actor_id").eq(uid()).and(Expr::col("action").is_in(["assignment.substitution_proposed", "assignment.substitution_accepted", "assignment.substitution_decline", "assignment.substitution_withdraw"])), "insert"),
        ("waiting", "user_id,job_id", "private.job_waitlist", Expr::col("user_id").eq(uid()).and(Expr::col("job_id").eq(target_key("job_id"))), "select,delete"),
    ])?;
        Ok(())
    }

    fn target_key(field: &'static str) -> Expr {
        scalar_field("release_target", field)
    }
}
mod write_waiting {
    use crate::commands::{Commands, path, uid};
    use sea_query::{Expr, ExprTrait};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "waiting_",
            Expr::exists(
                sea_query::Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "market_actor"))
                    .take(),
            )
            .and(path().eq("/rpc/set_job_waitlist")),
            &[
                (
                    "actor",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "interests",
                    "user_id,job_id",
                    "private.job_waitlist",
                    Expr::col("user_id").eq(uid()),
                    "select,delete",
                ),
                (
                    "notices",
                    "user_id,kind,resource_id",
                    "public.notifications",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(Expr::col("kind").eq("job_waitlist_available")),
                    "select,delete",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("waiting_own", waiting::waiting_own()),
    built_view!("waiting_subjects", waiting::waiting_subjects()),
    built_view!("waiting_times", waiting::waiting_times()),
    built_view!("handoff_history", history::handoff_history()),
    built_view!("handoff_quotes", history::handoff_quotes()),
    built_view!("handoff_terms", history::handoff_terms()),
    built_view!("handoff_source", history::handoff_source()),
    built_view!("handoff_dates", dates::handoff_dates()),
    built_view!("handoff_parties", dates::handoff_parties()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write_handoff::commands(c)?;
    write_waiting::commands(c)
}
#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn handoff_terms_are_disjoint_from_quotes_and_strip_pricing_fields() {
        let quotes = history::handoff_quotes().to_string(PostgresQueryBuilder);
        let terms = history::handoff_terms().to_string(PostgresQueryBuilder);
        let (_, quote_gate) = quotes.split_once(" WHERE ").unwrap();
        let (_, terms_gate) = terms.split_once(" WHERE ").unwrap();
        assert!(quote_gate.contains(r#""h"."gross""#));
        assert!(quote_gate.contains(r#""h"."recipient" AND "h"."priced""#));
        assert!(terms_gate.starts_with("NOT "));
        assert!(terms.contains(
            "CAST('{amount,total_amount,currency,rate_unit,terms,terms_version}' AS text[])"
        ));
        assert!(quotes.contains("quote_hash"));
        assert!(!terms.contains("quote_hash"));
    }

    #[test]
    fn handoff_notifications_are_bound_to_actual_parties() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("handoff_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        let (_, notice) = sql
            .split_once("create or replace view private.handoff_write_notices ")
            .unwrap();
        let (definition, _) = notice.split_once(';').unwrap();
        assert!(definition.contains(r#""p"."id" = "notifications"."resource_id""#));
        for field in [
            r#""p"."target_user_id""#,
            r#""p"."proposed_by""#,
            r#""p"."lecturer_id""#,
        ] {
            assert!(definition.contains(field));
        }
    }
}
