use super::Projection;
use crate::commands::uid;
use crate::reader_scope::grant;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

mod credentials {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn notice_credentials() -> SelectStatement {
        let evidence = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "qualification_states"), "s")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "qualification_events"),
                    "a",
                    Expr::col(("a", "user_id"))
                        .equals(("s", "user_id"))
                        .and(Expr::col(("a", "topic_id")).equals(("s", "topic_id")))
                        .and(Expr::col(("a", "version")).equals(("s", "version")))
                        .and(Expr::col(("a", "evidence_id")).equals(("s", "evidence_id")))
                        .and(Expr::col(("a", "action")).eq("attest"))
                        .and(Expr::col(("a", "verified")))
                        .and(Expr::col(("a", "basis")).eq("document_evidence")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "qualification_evidence"),
                    "e",
                    Expr::col(("e", "id"))
                        .equals(("s", "evidence_id"))
                        .and(Expr::col(("e", "withdrawn_at")).is_null()),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "v",
                    Expr::col(("v", "id"))
                        .equals(("e", "document_version_id"))
                        .and(Expr::col(("v", "status")).eq("clean"))
                        .and(Expr::col(("v", "sha256")).equals(("e", "sha256"))),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "documents"),
                    "d",
                    Expr::col(("d", "id"))
                        .equals(("v", "document_id"))
                        .and(Expr::col(("d", "deleted_at")).is_null())
                        .and(Expr::col(("d", "owner_id")).equals(("t", "user_id")))
                        .and(Expr::col(("d", "kind")).eq("certificate"))
                        .and(Expr::col(("d", "scope")).eq("personal")),
                )
                .and_where(Expr::col(("s", "user_id")).equals(("t", "user_id")))
                .and_where(Expr::col(("s", "topic_id")).equals(("t", "topic_id")))
                .take(),
        );
        Query::select()
            .columns([("t", "topic_id"), ("t", "verified"), ("t", "valid_until")])
            .expr_as(evidence, "evidence")
            .from_as(("public", "lecturer_topics"), "t")
            .and_where(Expr::col(("t", "user_id")).eq(crate::commands::uid()))
            .take()
    }

    #[test]
    fn credential_evidence_pins_attestation_version_hash_and_document_owner() {
        let sql = notice_credentials().to_string(sea_query::PostgresQueryBuilder);
        for marker in [
            r#""a"."version" = "s"."version""#,
            r#""a"."evidence_id" = "s"."evidence_id""#,
            r#""v"."sha256" = "e"."sha256""#,
            r#""d"."owner_id" = "t"."user_id""#,
            "'attest'",
            "'document_evidence'",
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
    }
}
#[path = "assignments/jobs.rs"]
mod jobs;
mod offers {
    //! Offer notifications and their candidate schedule and requirement facts.
    use crate::{commands::uid, reader_scope};
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    pub(super) fn notice_offers() -> SelectStatement {
        let exempt = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "lecturer_takeover_exemptions"), "x")
                .and_where(Expr::col(("x", "lecturer_id")).eq(uid()))
                .take(),
        );
        let company_lecturer = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturers"), "t")
                .and_where(Expr::col(("t", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("t", "lecturer_id")).eq(uid()))
                .take(),
        );
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "title"),
                ("j", "status"),
                ("j", "claim_deadline"),
                ("j", "urgent_reopened_at"),
            ])
            .expr_as(Expr::col(("r", "id")), "run_id")
            .column(("r", "teaching_language"))
            .expr_as(Expr::col(("p", "teaching_languages")), "languages")
            .expr_as(Expr::col(("m", "teaching_languages")), "required")
            .expr_as(
                Expr::col(("m", "qualification_topics")).cast_as("text[]"),
                "qualifications",
            )
            .expr_as(Expr::col(("m", "document_evidence_required")), "evidence")
            .expr_as(exempt, "exempt")
            .from_as(("private", "notice_jobs"), "j")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "job",
                Expr::col(("job", "id")).equals(("j", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "course_offer_mail_publications"),
                "b",
                Expr::col(("b", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("b", "portal_notice"))),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("j", "course_run_id"))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("private", "notification_preferences"),
                "u",
                Expr::col(("u", "user_id"))
                    .eq(uid())
                    .and(Expr::col(("u", "job_updates"))),
            )
            .join_as(
                LeftJoin,
                ("private", "lecturer_matching_preferences"),
                "p",
                Expr::col(("p", "user_id")).equals(("u", "user_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "job_matching_requirements"),
                "m",
                Expr::col(("m", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "unblocked")))
            .and_where(reader_scope::teaching_role())
            .and_where(
                Expr::col(("job", "company_internal"))
                    .or(Expr::col(("r", "own_lecturers_only")))
                    .not()
                    .or(company_lecturer),
            )
            .take()
    }

    pub(super) fn notice_offer_slots() -> SelectStatement {
        Query::select()
            .column(("j", "id"))
            .expr_as(Expr::col(("s", "course_session_id")), "slot")
            .columns([("s", "starts_at"), ("s", "ends_at")])
            .from_as(("private", "notice_offers"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_sessions"),
                "s",
                Expr::col(("s", "job_id")).equals(("j", "id")),
            )
            .take()
    }

    pub(super) fn notice_offer_plan() -> SelectStatement {
        Query::select()
            .column(("j", "id"))
            .expr_as(Expr::col(("c", "id")), "slot")
            .columns([("c", "starts_at"), ("c", "ends_at")])
            .from_as(("private", "notice_offers"), "j")
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "c",
                Expr::col(("c", "course_run_id")).equals(("j", "run_id")),
            )
            .take()
    }

    pub(super) fn notice_offer_requirements() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("req", "job_id")), "id")
            .column(("req", "topic_id"))
            .from_as(("private", "notice_offers"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_requirements"),
                "req",
                Expr::col(("req", "job_id")).equals(("j", "id")),
            )
            .take()
    }

    pub(super) fn notice_taxonomy() -> SelectStatement {
        let offers = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "notice_offers"))
                .take(),
        );
        let operational = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_identity"))
                .and_where(Expr::col("operational"))
                .take(),
        );
        Query::select()
            .columns(["id", "parent_id", "archived_at"])
            .from(("public", "topics"))
            .and_where(offers.or(operational))
            .take()
    }

    #[test]
    fn offer_views_keep_publication_teaching_and_schedule_scope() {
        use sea_query::PostgresQueryBuilder;
        let offers = notice_offers().to_string(PostgresQueryBuilder);
        let slots = notice_offer_slots().to_string(PostgresQueryBuilder);
        let plan = notice_offer_plan().to_string(PostgresQueryBuilder);
        let requirements = notice_offer_requirements().to_string(PostgresQueryBuilder);
        let taxonomy = notice_taxonomy().to_string(PostgresQueryBuilder);
        assert!(offers.contains("portal_notice"));
        assert!(offers.contains("reader_roles"));
        assert!(offers.contains("company_lecturers"));
        assert!(offers.contains("qualification_topics"));
        assert!(slots.contains("course_session_id"));
        assert!(plan.contains("course_run_id"));
        assert!(requirements.contains("job_requirements"));
        assert!(taxonomy.contains("notice_offers"));
        assert!(
            taxonomy.contains(
                r#"EXISTS(SELECT 1 FROM "private"."reader_identity" WHERE "operational")"#
            )
        );
    }
}
mod removal {
    use crate::commands::uid;
    use crate::reader_scope::grant;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn notice_removal_keys() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("e", "resource_id")), "claim_id")
            .columns([("e", "id"), ("e", "created_at")])
            .from_as(("public", "audit_events"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("e", "resource_id")),
            )
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("cancelled"))
            .and_where(Expr::col(("e", "action")).eq("claim.cancelled"))
            .and_where(
                Expr::from(
                    Func::cust("NULLIF")
                        .arg(Func::cust("pg_catalog.btrim").arg(
                            Expr::col(("e", "details")).binary(PgBinOper::CastJsonField, "reason"),
                        ))
                        .arg(""),
                )
                .is_not_null(),
            )
            .take()
    }

    pub(super) fn notice_removal_details() -> SelectStatement {
        let newer = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "notice_removal_keys"), "newer")
            .and_where(Expr::col(("newer", "claim_id")).equals(("k", "claim_id")))
            .and_where(
                Expr::tuple([
                    Expr::col(("newer", "created_at")),
                    Expr::col(("newer", "id")),
                ])
                .gt(Expr::tuple([
                    Expr::col(("k", "created_at")),
                    Expr::col(("k", "id")),
                ])),
            )
            .take();
        Query::select()
            .columns([("k", "claim_id"), ("k", "id")])
            .expr_as(
                Expr::col(("e", "details")).binary(PgBinOper::CastJsonField, "reason"),
                "reason",
            )
            .expr_as(Expr::col(("e", "actor_id")).ne(uid()), "appealable")
            .from_as(("private", "notice_removal_keys"), "k")
            .join_as(
                JoinType::InnerJoin,
                ("public", "audit_events"),
                "e",
                Expr::col(("e", "id")).equals(("k", "id")),
            )
            .and_where(Expr::exists(newer).not())
            .take()
    }

    pub(super) fn notice_appeals() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("a", "claim_id")), "id")
            .column(("j", "title"))
            .from_as(("private", "assignment_removal_appeals"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("a", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("a", "decision")).is_null())
            .and_where(grant("jobs.manage"))
            .take()
    }

    pub(super) fn notice_substitutions() -> SelectStatement {
        Query::select()
            .columns([("s", "id")])
            .expr_as(
                Expr::col(("s", "quote")).binary(PgBinOper::CastJsonField, "title"),
                "title",
            )
            .columns([("s", "expires_at"), ("s", "status")])
            .from_as(("private", "job_substitutions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("s", "original_claim_id")),
            )
            .and_where(
                uid()
                    .is_in([
                        Expr::col(("s", "target_user_id")),
                        Expr::col(("s", "proposed_by")),
                        Expr::col(("c", "lecturer_id")),
                    ])
                    .or(grant("jobs.manage")),
            )
            .take()
    }

    pub(super) fn notice_partial() -> SelectStatement {
        Query::select()
            .column(("s", "id"))
            .expr_as(Expr::col(("j", "id")), "job_id")
            .column(("j", "title"))
            .from_as(("private", "partial_teaching_replacements"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("s", "source_claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(
                Expr::col(("c", "lecturer_id"))
                    .eq(uid())
                    .or(grant("jobs.manage")),
            )
            .take()
    }

    pub(super) fn notice_withdrawals() -> SelectStatement {
        Query::select()
            .column(("w", "id"))
            .expr_as(Expr::col(("j", "id")), "job_id")
            .column(("j", "title"))
            .from_as(("private", "assignment_withdrawals"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("w", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "notice_jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(
                Expr::col(("w", "lecturer_id"))
                    .eq(uid())
                    .or(grant("jobs.manage")),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn assignment_notices_keep_latest_appeal_and_manager_scope() {
            let keys = notice_removal_keys().to_string(PostgresQueryBuilder);
            assert!(keys.contains("claim.cancelled"));
            assert!(keys.contains("btrim"));
            let details = notice_removal_details().to_string(PostgresQueryBuilder);
            assert!(details.contains(
            "(\"newer\".\"created_at\", \"newer\".\"id\") > (\"k\".\"created_at\", \"k\".\"id\")"
        ));
            assert!(
                notice_appeals()
                    .to_string(PostgresQueryBuilder)
                    .contains("jobs.manage")
            );
            assert!(
                notice_substitutions()
                    .to_string(PostgresQueryBuilder)
                    .contains("target_user_id")
            );
        }
    }
}
// An old receipt alone never grants access to the job or company.
pub(crate) const ASSIGNMENTS: &[Projection] = &[
    built_view!("notice_enquiries", notice_enquiries()),
    built_view!("notice_jobs", jobs::notice_jobs()),
    built_view!("notice_job_access", jobs::notice_job_access()),
    built_view!("notice_claim_facts", jobs::notice_claim_facts()),
    built_view!("notice_removal_keys", removal::notice_removal_keys()),
    built_view!("notice_removal_details", removal::notice_removal_details()),
    built_view!("notice_sessions", jobs::notice_sessions()),
    built_view!("notice_appeals", removal::notice_appeals()),
    built_view!("notice_substitutions", removal::notice_substitutions()),
    built_view!("notice_partial", removal::notice_partial()),
    built_view!("notice_withdrawals", removal::notice_withdrawals()),
    built_view!("notice_changes", notice_changes()),
    built_view!("notice_offers", offers::notice_offers()),
    built_view!("notice_offer_slots", offers::notice_offer_slots()),
    built_view!("notice_offer_plan", offers::notice_offer_plan()),
    built_view!(
        "notice_offer_requirements",
        offers::notice_offer_requirements()
    ),
    built_view!("notice_taxonomy", offers::notice_taxonomy()),
    built_view!("notice_credentials", credentials::notice_credentials()),
];

fn notice_enquiries() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("private", "website_enquiries"))
        .and_where(grant("organisations.manage"))
        .take()
}

fn notice_changes() -> SelectStatement {
    let patch_missing = || Expr::col(("r", "company_review_patch")).is_null();
    let requester = Expr::col(("r", "requester_id"))
        .eq(uid())
        .and(Expr::col(("m", "organisation_id")).is_not_null())
        .and(patch_missing().or(
            Expr::col(("r", "company_review_organisation_id")).equals(("m", "organisation_id")),
        ));
    let lecturer = patch_missing()
        .and(Expr::col(("c", "lecturer_id")).eq(uid()))
        .and(crate::reader_scope::teaching_role());
    let admin_role = Query::select()
        .expr(1)
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in(["admin", "owner", "management"]))
        .take();
    let manager = grant("jobs.manage").and(patch_missing().or(Expr::exists(admin_role)));
    Query::select()
        .column(("r", "id"))
        .expr_as(
            Expr::col(("r", "original")).binary(PgBinOper::CastJsonField, "title"),
            "title",
        )
        .from_as(("private", "assignment_change_requests"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("r", "claim_id")),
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
            "run",
            Expr::col(("run", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "notice_contacts"),
            "m",
            Expr::col(("m", "organisation_id")).eq(Func::coalesce([
                Expr::col(("l", "organisation_id")),
                Expr::col(("run", "organisation_id")),
            ])),
        )
        .and_where(requester.or(lecturer).or(manager))
        .take()
}

#[test]
fn notice_changes_preserve_company_scope_and_independent_manager_permission() {
    let sql = notice_changes().to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(
        sql.matches(r#""r"."company_review_patch" IS NULL"#).count(),
        3
    );
    for marker in [
        "COALESCE",
        "company_review_organisation_id",
        "senior_lecturer",
        "jobs.manage",
        "management",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
