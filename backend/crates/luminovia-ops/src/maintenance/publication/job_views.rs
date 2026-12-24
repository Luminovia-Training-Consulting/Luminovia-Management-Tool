//! One dependency order for fresh installs and paused-scheduler refreshes.
//! The private job projection is consumed only through narrower views.
use super::provision::{Access, view};
use sea_query::SelectStatement;
use std::io::{self, Write};

mod authority;
mod candidates {
    use sea_query::{
        BinOper, CommonTableExpression, Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement, UnionType, WithClause,
    };

    fn ancestry() -> SelectStatement {
        let mut seed = Query::select()
            .column("id")
            .from(("portal_publication", "job"))
            .take();
        let recursive = Query::select()
            .column(("c", "job_id"))
            .from_as("ancestry", "a")
            .join_as(
                InnerJoin,
                ("private", "emergency_assignment_days"),
                "e",
                Expr::col(("e", "job_id")).eq(Expr::col(("a", "id"))),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).eq(Expr::col(("e", "source_claim_id"))),
            )
            .take();
        seed.union(UnionType::Distinct, recursive).take()
    }
    fn blocked_orgs() -> SelectStatement {
        let mut seed = Query::select()
            .column("organisation_id")
            .from(("portal_publication", "job"))
            .take();
        let commission = Query::select()
            .column(("o", "organisation_id"))
            .from_as(("private", "job_commission_offers"), "o")
            .join_as(
                InnerJoin,
                ("portal_publication", "job"),
                "j",
                Expr::col(("j", "id")).eq(Expr::col(("o", "job_id"))),
            )
            .take();
        let clients = Query::select()
            .column(("r", "organisation_id"))
            .from_as("ancestry", "a")
            .join_as(
                InnerJoin,
                ("private", "client_course_requests"),
                "r",
                Expr::col(("r", "job_id")).eq(Expr::col(("a", "id"))),
            )
            .take();
        seed.union(UnionType::Distinct, commission)
            .union(UnionType::Distinct, clients)
            .take()
    }

    fn overlaps(table: &'static str, field: &'static str, additional: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", table), "w")
                .and_where(Expr::col(("w", field)).equals(("p", "id")))
                .and_where(additional)
                .and_where(Expr::col(("w", "starts_at")).lt(Expr::col(("s", "ends_at"))))
                .and_where(Expr::col(("s", "starts_at")).lt(Expr::col(("w", "ends_at"))))
                .take(),
        )
    }

    pub(super) fn candidates() -> SelectStatement {
        let mut ancestry_cte = CommonTableExpression::new()
            .table_name("ancestry")
            .query(ancestry())
            .to_owned();
        ancestry_cte.columns(["id"]);
        let mut blocked_cte = CommonTableExpression::new()
            .table_name("blocked_orgs")
            .query(blocked_orgs())
            .to_owned();
        blocked_cte.columns(["id"]);

        let senior = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "r")
                .and_where(Expr::col(("r", "user_id")).eq(Expr::col(("p", "id"))))
                .and_where(Expr::col(("r", "role")).eq("senior_lecturer"))
                .take(),
        );
        let exempt = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "lecturer_takeover_exemptions"), "e")
                .and_where(Expr::col(("e", "lecturer_id")).eq(Expr::col(("p", "id"))))
                .take(),
        );
        let cv = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "documents"), "d")
                .join_as(
                    InnerJoin,
                    ("public", "document_versions"),
                    "v",
                    Expr::col(("v", "id"))
                        .eq(Expr::col(("d", "current_version_id")))
                        .and(Expr::col(("v", "document_id")).eq(Expr::col(("d", "id"))))
                        .and(Expr::col(("v", "status")).eq("clean")),
                )
                .and_where(Expr::col(("d", "owner_id")).eq(Expr::col(("p", "id"))))
                .and_where(Expr::col(("d", "kind")).eq("cv"))
                .and_where(Expr::col(("d", "scope")).eq("personal"))
                .and_where(Expr::col(("d", "deleted_at")).is_null())
                .and_where(Expr::col(("d", "status")).eq("clean"))
                .take(),
        );

        let role = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "r")
                .and_where(Expr::col(("r", "user_id")).eq(Expr::col(("p", "id"))))
                .and_where(Expr::col(("r", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        let invitation = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "job_publication_invitees"), "i")
                .and_where(Expr::col(("i", "job_id")).eq(Expr::col(("j", "id"))))
                .and_where(Expr::col(("i", "lecturer_id")).eq(Expr::col(("p", "id"))))
                .and_where(Expr::col(("i", "cancelled_at")).is_null())
                .take(),
        );
        let confirmed_claim = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "job_claims"), "a")
                .and_where(Expr::col(("a", "job_id")).eq(Expr::col(("j", "id"))))
                .and_where(Expr::col(("a", "lecturer_id")).eq(Expr::col(("p", "id"))))
                .and_where(Expr::col(("a", "status")).eq("confirmed"))
                .take(),
        );
        let own_lecturer = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturers"), "l")
                .and_where(Expr::col(("l", "lecturer_id")).eq(Expr::col(("p", "id"))))
                .and_where(
                    Expr::col(("l", "organisation_id")).eq(Expr::col(("j", "organisation_id"))),
                )
                .take(),
        );
        let course_ok = Expr::col(("j", "course_run_id"))
            .is_null()
            .or(Expr::col(("j", "company_internal"))
                .or(Expr::col(("j", "own_lecturers_only")))
                .not())
            .or(own_lecturer);
        let blocked = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturer_blocks"), "b")
                .join_as(
                    InnerJoin,
                    "blocked_orgs",
                    "o",
                    Expr::col(("o", "id")).eq(Expr::col(("b", "organisation_id"))),
                )
                .and_where(Expr::col(("b", "blocked")))
                .and_where(Expr::col(("b", "lecturer_id")).eq(Expr::col(("p", "id"))))
                .take(),
        );
        let unavailable = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("portal_publication", "slots"), "s")
                .and_where(
                    overlaps("personal_events", "user_id", Expr::val(true))
                        .or(overlaps(
                            "assignment_sessions",
                            "lecturer_id",
                            Expr::col(("w", "released_at")).is_null(),
                        ))
                        .or(overlaps(
                            "lecturer_availability",
                            "user_id",
                            Expr::col(("w", "kind")).eq("unavailable"),
                        )),
                )
                .take(),
        );

        let other_creator = Expr::col(("p", "id")).binary(
            BinOper::Custom("IS DISTINCT FROM"),
            Expr::col(("j", "created_by")),
        );
        let profile =
            Expr::col(("p", "active")).and(Expr::col(("j", "stage")).eq("open").or(other_creator));
        Query::select()
            .column(("p", "id"))
            .expr_as(senior, "senior")
            .columns([
                ("c", "mode"),
                ("c", "percent"),
                ("c", "daily_rate"),
                ("c", "currency"),
            ])
            .expr_as(exempt, "exempt")
            .expr_as(Expr::col(("prefs", "teaching_languages")), "languages")
            .expr_as(Expr::col(("m", "teaching_languages")), "required")
            .expr_as(
                Expr::col(("m", "qualification_topics")).cast_as("text[]"),
                "qualifications",
            )
            .expr_as(Expr::col(("m", "document_evidence_required")), "evidence")
            .column(("j", "teaching_language"))
            .expr_as(cv, "cv")
            .from_as(("portal_publication", "job"), "j")
            .join_as(InnerJoin, ("public", "profiles"), "p", profile)
            .join_as(
                LeftJoin,
                ("private", "lecturer_compensation"),
                "c",
                Expr::col(("c", "user_id")).eq(Expr::col(("p", "id"))),
            )
            .join_as(
                LeftJoin,
                ("private", "lecturer_matching_preferences"),
                "prefs",
                Expr::col(("prefs", "user_id")).eq(Expr::col(("p", "id"))),
            )
            .join_as(
                LeftJoin,
                ("private", "job_matching_requirements"),
                "m",
                Expr::col(("m", "job_id")).eq(Expr::col(("j", "id"))),
            )
            .and_where(Expr::col(("j", "stage")).eq("close").or(invitation))
            .and_where(role)
            .and_where(Expr::not(confirmed_claim))
            .and_where(course_ok)
            .and_where(Expr::not(blocked))
            .and_where(unavailable.not())
            .with_cte(
                WithClause::new()
                    .recursive(true)
                    .cte(ancestry_cte)
                    .cte(blocked_cte)
                    .to_owned(),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn candidates_keep_recursive_ancestry_and_eligibility_fences() {
            let sql = candidates().to_string(PostgresQueryBuilder);
            assert!(sql.starts_with("WITH RECURSIVE"));
            assert!(sql.contains("UNION"));
            assert!(sql.contains("blocked_orgs"));
            assert!(sql.contains("lecturer_availability"));
            assert!(sql.contains("assignment_sessions"));
            assert!(sql.contains("IS DISTINCT FROM"));
            assert!(sql.contains("qualification_topics"));
        }
    }
}
mod evidence {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn contract_facts() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "user_id"),
                ("c", "id"),
                ("c", "parent_contract_id"),
                ("c", "version"),
                ("c", "status"),
                ("c", "effective_from"),
                ("c", "expires_at"),
            ])
            .expr_as(Expr::col(("c", "revoked_at")).is_not_null(), "revoked")
            .from_as(("public", "contracts"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("portal_publication", "candidates"),
                "p",
                Expr::col(("p", "id")).equals(("c", "user_id")),
            )
            .and_where(Expr::col(("p", "cv")))
            .and_where(Expr::col(("p", "exempt")).not())
            .take()
    }

    pub(super) fn credentials() -> SelectStatement {
        let attested = Query::select()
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
            .take();
        Query::select()
            .columns([
                ("t", "user_id"),
                ("t", "topic_id"),
                ("t", "verified"),
                ("t", "valid_until"),
            ])
            .expr_as(Expr::exists(attested), "evidence")
            .from_as(("public", "lecturer_topics"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("portal_publication", "candidates"),
                "p",
                Expr::col(("p", "id")).equals(("t", "user_id")),
            )
            .take()
    }

    pub(super) fn notices() -> SelectStatement {
        Query::select()
            .columns([("n", "user_id"), ("n", "kind"), ("n", "resource_id")])
            .from_as(("public", "notifications"), "n")
            .and_where(Expr::col(("n", "kind")).eq("job_matching"))
            .and_where(
                Expr::col(("n", "resource_id")).in_subquery(
                    Query::select()
                        .column("id")
                        .from(("portal_publication", "job"))
                        .and_where(Expr::col("stage").eq("close"))
                        .and_where(Expr::col("status").eq("published"))
                        .take(),
                ),
            )
            .and_where(
                Expr::col(("n", "user_id")).in_subquery(
                    Query::select()
                        .column("id")
                        .from(("portal_publication", "candidates"))
                        .take(),
                ),
            )
            .take()
    }

    #[test]
    fn credential_facts_bind_attestation_hash_and_document_owner() {
        let sql = credentials().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains(r#""a"."evidence_id" = "s"."evidence_id""#));
        assert!(sql.contains(r#""v"."sha256" = "e"."sha256""#));
        assert!(sql.contains(r#""d"."owner_id" = "t"."user_id""#));
    }
}
mod offer {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType};

    fn evidence() -> SelectStatement {
        let mut resources = Query::select()
            .columns([("r", "category"), ("v", "sha256")])
            .from_as(("private", "course_resources"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("r", "version_id"))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "deleted_at")).is_null())
                    .and(Expr::col(("d", "kind")).eq("material")),
            )
            .and_where(Expr::col(("r", "run_id")).equals(("j", "course_run_id")))
            .and_where(Expr::col(("r", "removed_at")).is_null())
            .and_where(Expr::col(("r", "audience")).is_in(["staff", "all"]))
            .take();
        let documents = Query::select()
            .expr_as(Expr::col(("d", "kind")).cast_as("text"), "category")
            .column(("v", "sha256"))
            .from_as(("public", "documents"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("d", "current_version_id"))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .and_where(Expr::col(("d", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("d", "scope")).eq("job_before"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .take();
        resources.union(UnionType::All, documents).take()
    }

    fn material_pin() -> Expr {
        let value = Func::cust("pg_catalog.current_setting")
            .arg("luminovia.publication_materials")
            .arg(true);
        Expr::from(Func::cust("NULLIF").arg(value).arg("")).cast_as("uuid")
    }

    fn permitted_proof() -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("portal_publication", "permitted"))
                .and_where(Expr::col("id").equals(("j", "actor")))
                .take(),
        )
    }

    fn reviewed_plan() -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "job_publication_plans"), "p")
                .and_where(Expr::col(("p", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("p", "reviewed_by")).equals(("j", "actor")))
                .and_where(Expr::col(("p", "state")).is_in(["active", "released"]))
                .take(),
        )
    }

    fn course_permission() -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "role_permissions"), "p")
                .and_where(Expr::col(("p", "permission")).eq("courses.manage"))
                .and_where(
                    Expr::col(("p", "role")).in_subquery(
                        Query::select()
                            .column("role")
                            .from(("portal_publication", "roles"))
                            .take(),
                    ),
                )
                .take(),
        )
    }

    fn lecturer_roster() -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_lecturers"), "l")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "profiles"),
                    "p",
                    Expr::col(("p", "id"))
                        .equals(("l", "lecturer_id"))
                        .and(Expr::col(("p", "active"))),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "user_roles"),
                    "u",
                    Expr::col(("u", "user_id"))
                        .equals(("p", "id"))
                        .and(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"])),
                )
                .and_where(Expr::col(("l", "organisation_id")).equals(("j", "organisation_id")))
                .take(),
        )
    }

    pub(super) fn offer() -> SelectStatement {
        let proof = Query::select()
            .columns([("proof", "category"), ("proof", "sha256")])
            .from_subquery(evidence(), "proof")
            .and_where(material_pin().equals(("j", "id")))
            .and_where(Expr::col(("j", "stage")).eq("open"))
            .and_where(Expr::col(("j", "status")).eq("draft"))
            .and_where(Expr::col(("j", "archived_at")).is_null())
            .and_where(Expr::col(("j", "template_id")).is_not_null())
            .and_where(permitted_proof())
            .and_where(reviewed_plan())
            .and_where(course_permission())
            .take();

        Query::select()
            .columns([
                ("j", "status"),
                ("j", "lifecycle_version"),
                ("j", "company_internal"),
            ])
            .expr_as(Expr::col(("j", "capacity")).cast_as("integer"), "capacity")
            .expr_as(Expr::col(("j", "course_run_id")).is_not_null(), "linked")
            .expr_as(
                Expr::val(Option::<bool>::None).cast_as("boolean"),
                "company_origin",
            )
            .expr_as(
                Expr::col(("j", "archived_at"))
                    .is_null()
                    .and(Expr::col(("j", "template_id")).is_not_null())
                    .and(course_permission()),
                "course_access",
            )
            .columns([("j", "description")])
            .expr_as(Expr::col(("t", "description")), "template_description")
            .columns([("t", "syllabus")])
            .expr_as(
                Expr::val(Option::<bool>::None).cast_as("boolean"),
                "building_block",
            )
            .expr_as(
                Expr::val(Option::<bool>::None).cast_as("boolean"),
                "material",
            )
            .expr_as(lecturer_roster(), "roster")
            .columns([
                ("j", "time_zone"),
                ("j", "rate_unit"),
                ("j", "delivery_type"),
            ])
            .expr_as(Expr::col(("j", "amount")).cast_as("text"), "amount")
            .expr_as(
                Expr::col(("j", "total_amount")).cast_as("text"),
                "total_amount",
            )
            .columns([("j", "currency")])
            .columns([("o", "pricing_mode")])
            .expr_as(
                Expr::col(("o", "gross_amount")).cast_as("text"),
                "gross_amount",
            )
            .expr_as(
                Expr::col(("o", "gross_total_amount")).cast_as("text"),
                "gross_total_amount",
            )
            .expr_as(
                Expr::col(("o", "regular_percent")).cast_as("text"),
                "regular_percent",
            )
            .expr_as(
                Expr::col(("o", "senior_percent")).cast_as("text"),
                "senior_percent",
            )
            .expr_as(
                Expr::col(("o", "platform_percent_override")).cast_as("text"),
                "platform_percent_override",
            )
            .expr_as(
                Expr::col(("o", "platform_share_fixed_total")).cast_as("text"),
                "platform_share_fixed_total",
            )
            .expr_as(
                Expr::col(("o", "platform_share_per_teaching_day")).cast_as("text"),
                "platform_share_per_teaching_day",
            )
            .expr_as(
                Expr::col(("o", "training_components")).cast_as("text"),
                "training_components",
            )
            .expr_as(
                Expr::col(("j", "claim_deadline")).cast_as("text"),
                "deadline",
            )
            .expr_as(
                Func::cust("pg_catalog.clock_timestamp").cast_as("text"),
                "observed",
            )
            .columns([("j", "creation_origin")])
            .expr_as(
                Expr::col(("t", "building_block_id")).is_not_null(),
                "has_block",
            )
            .expr_as(
                Expr::col(("t", "building_block_source_id")).is_not_null(),
                "has_source",
            )
            .columns([("proof", "category"), ("proof", "sha256")])
            .from_as(("portal_publication", "job"), "j")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("j", "template_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("o", "job_id")).equals(("j", "id")),
            )
            .join_lateral(JoinType::LeftJoin, proof, "proof", Expr::val(true))
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn publication_offer_keeps_nullable_facts_and_actor_pinned_proof() {
            let sql = offer().to_string(PostgresQueryBuilder);
            assert!(sql.contains("company_origin"));
            assert!(sql.contains("building_block"));
            assert!(sql.contains("publication_materials"));
            assert!(sql.contains("job_before"));
            assert!(sql.contains("job_publication_plans"));
            assert!(sql.contains("courses.manage"));
            assert!(sql.contains("LEFT JOIN LATERAL"));
        }
    }
}
mod slots {
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{CrossJoin, InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    pub(super) fn slots() -> SelectStatement {
        Query::select()
            .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
            .expr_as(
                Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
                "mode",
            )
            .column(("d", "overrides_enabled"))
            .expr_as(
                Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
                "override_mode",
            )
            .from_as(("public", "job_sessions"), "s")
            .join_as(
                InnerJoin,
                ("portal_publication", "job"),
                "j",
                Expr::col(("j", "id")).equals(("s", "job_id")),
            )
            .join_as(
                LeftJoin,
                ("public", "course_sessions"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("s", "course_session_id"))
                    .and(Expr::col(("c", "course_run_id")).equals(("j", "course_run_id"))),
            )
            .join_as(
                LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("c", "course_run_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "training_session_delivery"),
                "o",
                Expr::col(("o", "course_session_id")).equals(("c", "id")),
            )
            .take()
    }

    pub(super) fn claims() -> SelectStatement {
        Query::select()
            .column(("c", "status"))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                InnerJoin,
                ("portal_publication", "job"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .take()
    }

    pub(super) fn topics() -> SelectStatement {
        let required = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "job_requirements"), "r")
                .and_where(Expr::col(("r", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("r", "topic_id")).equals(("t", "id")))
                .take(),
        );
        Query::select()
            .columns([("t", "id"), ("t", "parent_id")])
            .expr_as(Expr::col(("t", "archived_at")).is_null(), "active")
            .expr_as(required, "required")
            .from_as(("public", "topics"), "t")
            .join_as(
                CrossJoin,
                ("portal_publication", "job"),
                "j",
                Expr::val(true),
            )
            .take()
    }

    #[test]
    fn slot_metadata_checks_both_session_and_course() {
        let sql = slots().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains(r#""c"."id" = "s"."course_session_id""#));
        assert!(sql.contains(r#""c"."course_run_id" = "j"."course_run_id""#));
        assert!(sql.contains(r#"AS "override_mode""#));
    }
}
type Definition = (&'static str, fn() -> SelectStatement, Access);
const VIEWS: &[Definition] = &[
    ("plan", authority::plan, Access::State),
    ("permitted", authority::permitted, Access::Read),
    ("publish", authority::publish, Access::Publish),
    ("receipts", authority::receipts, Access::Receipt),
    ("job", authority::job, Access::Internal),
    ("offer", offer::offer, Access::Read),
    ("slots", slots::slots, Access::Read),
    ("claims", slots::claims, Access::Read),
    ("topics", slots::topics, Access::Read),
    ("candidates", candidates::candidates, Access::Read),
    ("contract_facts", evidence::contract_facts, Access::Read),
    ("credentials", evidence::credentials, Access::Read),
    ("notices", evidence::notices, Access::Insert),
];

pub(super) fn remove(w: &mut impl Write) -> io::Result<()> {
    for (name, _, _) in VIEWS.iter().rev() {
        writeln!(w, "drop view if exists portal_publication.{name} restrict;")?;
    }
    Ok(())
}

pub(super) fn install(w: &mut impl Write) -> io::Result<()> {
    for &(name, build, access) in VIEWS {
        view(w, name, build(), access)?;
    }
    Ok(())
}

#[test]
fn publication_writer_can_only_change_checked_rows() {
    let mut output = Vec::new();
    install(&mut output).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert_eq!(sql.matches(" with local check option;").count(), 4);
    assert!(!sql.contains("grant select on portal_publication.job "));
    for (name, rights) in [
        ("plan", "select,update(state)"),
        ("publish", "select,update(status,lifecycle_version)"),
        ("receipts", "select(payload),insert"),
        ("notices", "insert"),
    ] {
        let (_, definition) = sql
            .split_once(&format!("create view portal_publication.{name} "))
            .unwrap();
        let body = definition.split_once(";\n").unwrap().0;
        assert!(body.ends_with(" with local check option"), "{name}");
        assert!(sql.contains(&format!(
            "grant {rights} on portal_publication.{name} to luminovia_publication;"
        )));
    }
}
