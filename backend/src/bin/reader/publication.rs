//! Raw draft, schedule and candidate facts for the staff publication review.
//! This is an internal projection. The API returns no personal calendar data.
use super::Projection;
use sea_query::{Expr, Query};

fn access() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "publication_access"))
            .take(),
    )
}

mod blocks {
    use sea_query::{Expr, ExprTrait, Query, SelectStatement, UnionType};

    pub(super) fn publication_blocks() -> SelectStatement {
        Query::select()
            .columns(["organisation_id", "lecturer_id"])
            .from(("private", "company_lecturer_blocks"))
            .and_where(Expr::col("blocked").and(super::access()))
            .take()
    }

    pub(super) fn publication_contracts() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "user_id"),
                ("c", "parent_contract_id"),
                ("c", "version"),
                ("c", "effective_from"),
                ("c", "expires_at"),
                ("c", "status"),
                ("c", "revoked_at"),
            ])
            .from_as(("public", "contracts"), "c")
            .and_where(Expr::exists(
                Query::select()
                    .column("id")
                    .from_as(("private", "publication_people"), "t")
                    .and_where(Expr::col(("t", "id")).equals(("c", "user_id")))
                    .take(),
            ))
            .take()
    }

    pub(super) fn publication_busy() -> SelectStatement {
        let branch = |table: &'static str, column: &'static str, unavailable: bool| {
            let mut q = Query::select();
            q.expr_as(Expr::col(column), "lecturer_id")
                .columns(["starts_at", "ends_at"])
                .from(("public", table));
            if table == "assignment_sessions" {
                q.and_where(Expr::col("released_at").is_null());
            }
            if unavailable {
                q.and_where(Expr::col("kind").eq("unavailable"));
            }
            q.and_where(super::access()).take()
        };
        let mut q = branch("assignment_sessions", "lecturer_id", false);
        q.union(UnionType::All, branch("personal_events", "user_id", false));
        q.union(
            UnionType::All,
            branch("lecturer_availability", "user_id", true),
        );
        q
    }
}
mod identity {
    //! Access gate, source job facts, and draft selection for staff publication.
    use crate::commands::{path, uid};
    use crate::reader_scope::grant;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn publication_access() -> SelectStatement {
        let paths = path().is_in([
            "/rpc/job_publication_action",
            "/rpc/manual_assignment_candidates",
            "/rpc/job_publication_candidates",
            "/rpc/job_replacement_candidates",
            "/rpc/replace_job_lecturer",
            "/rpc/job_lifecycle",
            "/rpc/apply_job_direct_edit",
            "/rpc/decide_company_assignment_change",
            "/rpc/course_catalogue_json_apply",
            "/rpc/save_course_run",
        ]);
        let release_target = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "release_target"))
                .take(),
        );
        Query::select()
            .expr_as(uid(), "actor")
            .and_where(
                grant("courses.manage")
                    .or(paths)
                    .and(grant("jobs.manage"))
                    .or(release_target),
            )
            .take()
    }

    pub(super) fn publication_jobs() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "course_run_id"),
                ("j", "claim_deadline"),
                ("j", "lifecycle_version"),
                ("j", "company_internal"),
                ("j", "capacity"),
                ("j", "time_zone"),
                ("j", "rate_unit"),
                ("j", "delivery_type"),
                ("j", "amount"),
                ("j", "total_amount"),
                ("j", "currency"),
                ("j", "description"),
                ("r", "archived_at"),
                ("r", "own_lecturers_only"),
                ("r", "creation_origin"),
                ("r", "organisation_id"),
            ])
            .expr_as(Expr::col(("org", "id")), "active_company")
            .expr_as(Expr::col(("t", "description")), "template_description")
            .columns([
                ("t", "syllabus"),
                ("t", "building_block_id"),
                ("t", "building_block_source_id"),
                ("o", "pricing_mode"),
                ("o", "gross_amount"),
                ("o", "gross_total_amount"),
                ("o", "regular_percent"),
                ("o", "senior_percent"),
                ("o", "platform_percent_override"),
                ("o", "platform_share_fixed_total"),
                ("o", "platform_share_per_teaching_day"),
                ("o", "training_components"),
                ("j", "status"),
                ("j", "terms_version"),
                ("j", "urgent_reopened_at"),
                ("j", "created_by"),
                ("r", "template_id"),
            ])
            .expr_as(Expr::col(("p", "state")), "audience_state")
            .columns([("p", "audience"), ("p", "selection_ends_at")])
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "org",
                Expr::col(("org", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("org", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("o", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_publication_plans"),
                "p",
                Expr::col(("p", "job_id")).equals(("j", "id")),
            )
            .and_where(super::access())
            .take()
    }

    pub(super) fn publication_drafts() -> SelectStatement {
        let manager = grant("courses.manage");
        Query::select()
            .column(("j", sea_query::Asterisk))
            .from_as(("private", "publication_jobs"), "j")
            .and_where(Expr::col(("j", "status")).eq("draft"))
            .and_where(Expr::col(("j", "course_run_id")).is_not_null())
            .and_where(manager)
            .take()
    }
}
mod links {
    //! Publication relationships and eligible supporting material.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    pub(super) fn publication_links() -> SelectStatement {
        Query::select()
            .columns(["job_id", "organisation_id"])
            .from(("private", "reader_job_links"))
            .and_where(super::access())
            .take()
    }
    pub(super) fn publication_invited() -> SelectStatement {
        Query::select()
            .columns(["job_id", "lecturer_id"])
            .from(("private", "job_publication_invitees"))
            .and_where(Expr::col("cancelled_at").is_null())
            .and_where(super::access())
            .take()
    }
    pub(super) fn publication_subjects() -> SelectStatement {
        Query::select()
            .columns([("req", "job_id"), ("t", "user_id")])
            .from_as(("public", "job_requirements"), "req")
            .join_as(
                JoinType::InnerJoin,
                ("public", "lecturer_topics"),
                "t",
                Expr::col(("t", "topic_id")).equals(("req", "topic_id")),
            )
            .and_where(super::access())
            .take()
    }
    pub(super) fn publication_material() -> SelectStatement {
        Query::select()
            .expr(Expr::col(("j", "id")))
            .expr(Expr::col(("v", "sha256")))
            .from_as(("private", "publication_drafts"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_resources"),
                "r",
                Expr::col(("r", "run_id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("r", "version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id")).equals(("v", "document_id")),
            )
            .and_where(Expr::col(("r", "removed_at")).is_null())
            .and_where(Expr::col(("r", "audience")).is_in(["staff", "all"]))
            .and_where(Expr::col(("r", "category")).eq("material"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .union(
                UnionType::All,
                Query::select()
                    .expr(Expr::col(("j", "id")))
                    .expr(Expr::col(("v", "sha256")))
                    .from_as(("private", "publication_drafts"), "j")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "documents"),
                        "d",
                        Expr::col(("d", "job_id")).equals(("j", "id")),
                    )
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "document_versions"),
                        "v",
                        Expr::col(("v", "id")).equals(("d", "current_version_id")),
                    )
                    .and_where(Expr::col(("d", "scope")).eq("job_before"))
                    .and_where(Expr::col(("d", "kind")).eq("material"))
                    .and_where(Expr::col(("d", "deleted_at")).is_null())
                    .and_where(Expr::col(("d", "status")).eq("clean"))
                    .and_where(Expr::col(("v", "status")).eq("clean"))
                    .take(),
            )
            .take()
    }
}
mod people {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn publication_companies() -> SelectStatement {
        Query::select()
            .columns(["job_id", "organisation_id"])
            .from(("private", "client_course_requests"))
            .and_where(super::access())
            .and_where(Expr::col("job_id").is_not_null())
            .take()
    }

    pub(super) fn publication_people() -> SelectStatement {
        let senior = Query::select()
            .expr(Expr::val(1))
            .from(("public", "user_roles"))
            .and_where(Expr::col("user_id").equals(("p", "id")))
            .and_where(Expr::col("role").eq("senior_lecturer"))
            .take();
        let exemption = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lecturer_takeover_exemptions"), "e")
            .and_where(Expr::col(("e", "lecturer_id")).equals(("p", "id")))
            .take();
        let cv = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "documents"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("v", "id")).equals(("d", "current_version_id")))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .and_where(Expr::col(("d", "owner_id")).equals(("p", "id")))
            .and_where(Expr::col(("d", "kind")).eq("cv"))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .take();
        Query::select()
            .expr(Expr::col(("p", "id")))
            .expr_as(Expr::exists(senior), "senior")
            .columns([
                ("c", "mode"),
                ("c", "percent"),
                ("c", "daily_rate"),
                ("c", "currency"),
            ])
            .expr_as(Expr::exists(exemption), "exempt")
            .expr_as(Expr::exists(cv), "cv")
            .column(("p", "display_name"))
            .column(("p", "time_zone"))
            .expr_as(Expr::col(("c", "version")), "compensation_version")
            .columns([
                ("pref", "delivery_formats"),
                ("pref", "teaching_days"),
                ("pref", "teaching_start"),
                ("pref", "teaching_end"),
                ("pref", "urgent_cover"),
            ])
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::LeftJoin,
                ("private", "lecturer_compensation"),
                "c",
                Expr::col(("c", "user_id")).equals(("p", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "lecturer_matching_preferences"),
                "pref",
                Expr::col(("pref", "user_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("p", "active")))
            .and_where(crate::reader_scope::lecturer(("p", "id")))
            .and_where(super::access())
            .take()
    }

    pub(super) fn publication_roster() -> SelectStatement {
        Query::select()
            .columns(["organisation_id", "lecturer_id"])
            .from(("private", "company_lecturers"))
            .and_where(super::access())
            .take()
    }
}
mod slots {
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    pub(super) fn publication_slots() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "job_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .expr_as(
                Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
                "mode",
            )
            .columns([("d", "overrides_enabled")])
            .expr_as(
                Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
                "override_mode",
            )
            .from_as(("public", "job_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "publication_jobs"),
                "j",
                Expr::col(("j", "id")).equals(("s", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_sessions"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("s", "course_session_id"))
                    .and(Expr::col(("c", "course_run_id")).equals(("j", "course_run_id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("c", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_session_delivery"),
                "o",
                Expr::col(("o", "course_session_id")).equals(("c", "id")),
            )
            .take()
    }
    pub(super) fn publication_claims() -> SelectStatement {
        let jobs = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "publication_jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("c", "job_id")))
            .take();
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "lecturer_id"),
                ("c", "status"),
                ("d", "decision"),
                ("d", "rejection_released_at"),
            ])
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::LeftJoin,
                ("private", "company_lecturer_decisions"),
                "d",
                Expr::col(("d", "claim_id")).equals(("c", "id")),
            )
            .and_where(Expr::exists(jobs))
            .take()
    }
    pub(super) fn publication_sources() -> SelectStatement {
        Query::select()
            .columns([("e", "job_id"), ("c", "lecturer_id")])
            .expr_as(Expr::col(("c", "job_id")), "source")
            .from_as(("private", "emergency_assignment_days"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("e", "source_claim_id")),
            )
            .and_where(super::access())
            .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("publication_access", identity::publication_access()),
    built_view!("publication_jobs", identity::publication_jobs()),
    built_view!("publication_drafts", identity::publication_drafts()),
    built_view!("publication_links", links::publication_links()),
    built_view!("publication_invited", links::publication_invited()),
    built_view!("publication_subjects", links::publication_subjects()),
    built_view!("publication_material", links::publication_material()),
    built_view!("publication_slots", slots::publication_slots()),
    built_view!("publication_claims", slots::publication_claims()),
    built_view!("publication_sources", slots::publication_sources()),
    built_view!("publication_companies", people::publication_companies()),
    built_view!("publication_people", people::publication_people()),
    built_view!("publication_roster", people::publication_roster()),
    built_view!("publication_blocks", blocks::publication_blocks()),
    built_view!("publication_contracts", blocks::publication_contracts()),
    built_view!("publication_busy", blocks::publication_busy()),
];
#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn publication_access_retains_job_permission_and_release_exception() {
        let sql = identity::publication_access().to_string(PostgresQueryBuilder);
        for marker in [
            "'courses.manage'",
            "'jobs.manage'",
            "'/rpc/job_publication_action'",
            "'/rpc/save_course_run'",
            r#""private"."release_target""#,
        ] {
            assert!(sql.contains(marker), "{marker} missing from {sql}");
        }
    }

    #[test]
    fn publication_busy_exposes_intervals_only_and_keeps_each_source() {
        let sql = blocks::publication_busy().to_string(PostgresQueryBuilder);
        assert_eq!(sql.matches("UNION ALL").count(), 2);
        assert_eq!(sql.matches(r#""private"."publication_access""#).count(), 3);
        for marker in ["released_at", "personal_events", "unavailable"] {
            assert!(sql.contains(marker), "{marker} missing from {sql}");
        }
        assert!(!sql.contains("title"));
        assert!(!sql.contains("description"));
    }
}
