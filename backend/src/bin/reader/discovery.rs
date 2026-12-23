//! The API computes ranking, role quotes, deadline checks, effective delivery
//! and all monetary comparisons. Keep customer fields behind a separate grant.
use super::Projection;

mod files {
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn discovery_job_files() -> SelectStatement {
        let client = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("client"))
            .take();
        let client = Expr::exists(client);
        Query::select()
            .expr_as(Expr::col(("a", "id")), "job_id")
            .expr_as(Expr::col(("s", "id")), "source_id")
            .columns([("s", "file_name"), ("s", "sha256")])
            .columns([
                ("a", "assigned"),
                ("a", "manager"),
                ("a", "teacher"),
                ("a", "courses"),
            ])
            .expr_as(client.clone(), "client")
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("a", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "building_block_sources"),
                "s",
                Expr::col(("s", "building_block_id")).equals(("t", "building_block_id")),
            )
            .and_where(Expr::col(("a", "visible")))
            .and_where(Expr::col(("a", "manager")).or(Expr::col(("a", "assigned"))))
            .and_where(
                Expr::col(("a", "courses")).or(Expr::col(("a", "teacher")).and(client.not())),
            )
            .take()
    }

    pub(super) fn discovery_sources() -> SelectStatement {
        Query::select()
            .column(("a", "id"))
            .expr_as(Expr::col(("t", "id")), "template_id")
            .columns([
                ("t", "building_block_id"),
                ("t", "building_block_source_id"),
            ])
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("a", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .and_where(Expr::col(("a", "visible")))
            .take()
    }

    pub(super) fn discovery_titles() -> SelectStatement {
        let manager_role = crate::reader_scope::any_role(&["admin", "owner", "management"]);
        Query::select()
            .expr_as(Expr::col(("a", "job_id")), "id")
            .column(("j", "title"))
            .from_as(("private", "discovery_owned_index"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("a", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_unblocked_jobs"),
                "u",
                Expr::col(("u", "id")).equals(("a", "job_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "discovery_identity"),
                "i",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("i", "teacher")).or(Expr::col(("i", "manager")).and(manager_role)),
            )
            .take()
    }

    pub(super) fn discovery_favourites() -> SelectStatement {
        Query::select()
            .columns(["kind", "resource_id"])
            .from(("private", "personal_favourites"))
            .and_where(Expr::col("user_id").eq(uid()))
            .and_where(Expr::col("kind").is_in(["topic", "organisation"]))
            .take()
    }

    pub(super) fn discovery_assignment() -> SelectStatement {
        let manager = crate::commands::scalar_field("market_actor", "manager");
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "status"),
                ("c", "created_at"),
            ])
            .columns([
                ("p", "display_name"),
                ("j", "title"),
                ("j", "time_zone"),
                ("j", "delivery_type"),
                ("j", "description"),
            ])
            .expr_as(Expr::col(("d", "version")), "contract_version")
            .column(("c", "terms_version"))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "contracts"),
                "d",
                Expr::col(("d", "id")).equals(("c", "contract_id")),
            )
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()).or(manager))
            .take()
    }
}
mod identity {
    //! Core discovery identity, visibility, customer, pricing, schedule, and topic facts.
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    pub(super) fn discovery_identity() -> SelectStatement {
        let admin = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq("admin"))
                .take(),
        );
        let senior = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq("senior_lecturer"))
                .take(),
        );
        let policy = crate::commands::scalar_field("compensation_policy", "version");
        Query::select()
            .column(("a", sea_query::Asterisk))
            .expr_as(admin, "admin")
            .expr_as(senior, "senior")
            .columns([
                ("c", "mode"),
                ("c", "percent"),
                ("c", "daily_rate"),
                ("c", "currency"),
            ])
            .expr_as(Expr::col(("c", "version")), "compensation_version")
            .expr_as(policy, "policy_version")
            .from_as(("private", "market_actor"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("private", "lecturer_compensation"),
                "c",
                Expr::col(("c", "user_id")).equals(("a", "id")),
            )
            .take()
    }

    pub(super) fn discovery_jobs() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "title"),
                ("j", "description"),
                ("j", "delivery_type"),
                ("j", "time_zone"),
                ("j", "status"),
                ("j", "currency"),
                ("j", "capacity"),
                ("j", "capacity_basis"),
                ("j", "rate_unit"),
                ("j", "created_at"),
                ("j", "terms_version"),
                ("j", "lifecycle_version"),
                ("j", "company_internal"),
                ("a", "visible"),
                ("a", "released"),
                ("a", "assigned"),
                ("a", "company"),
                ("a", "manager"),
                ("a", "teacher"),
            ])
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("a", "id")),
            )
            .take()
    }

    pub(super) fn discovery_customers() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "customer_name"),
                ("j", "location"),
                ("j", "course_run_id"),
                ("j", "created_by"),
            ])
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("a", "id")),
            )
            .and_where(
                Expr::col(("a", "released"))
                    .or(Expr::col(("a", "company")).and(Expr::col(("a", "visible")).not())),
            )
            .take()
    }

    pub(super) fn discovery_terms() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "terms"),
                ("j", "requires_contract"),
                ("j", "claim_deadline"),
                ("j", "urgent_reopened_at"),
                ("j", "amount"),
                ("j", "total_amount"),
                ("o", "pricing_mode"),
                ("o", "gross_amount"),
                ("o", "gross_total_amount"),
                ("o", "regular_percent"),
                ("o", "senior_percent"),
                ("o", "platform_percent_override"),
                ("o", "platform_share_fixed_total"),
                ("o", "platform_share_per_teaching_day"),
                ("o", "training_components"),
            ])
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("o", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("a", "visible")))
            .take()
    }

    pub(super) fn discovery_times() -> SelectStatement {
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
            .column(("d", "overrides_enabled"))
            .expr_as(
                Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
                "override_mode",
            )
            .column(("s", "course_session_id"))
            .from_as(("public", "job_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id")).equals(("s", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_sessions"),
                "c",
                Expr::col(("a", "visible"))
                    .and(Expr::col(("c", "id")).equals(("s", "course_session_id")))
                    .and(Expr::col(("c", "course_run_id")).equals(("a", "course_run_id"))),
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

    pub(super) fn discovery_subjects() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "job_id"),
                ("r", "topic_id"),
                ("t", "label_de"),
                ("t", "label_en"),
                ("t", "aliases"),
            ])
            .from_as(("public", "job_requirements"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("r", "job_id"))
                    .and(Expr::col(("a", "visible"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "topics"),
                "t",
                Expr::col(("t", "id")).equals(("r", "topic_id")),
            )
            .take()
    }
}
mod navigation {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn discovery_navigation() -> SelectStatement {
        Query::select()
            .column(("a", "id"))
            .expr_as(Expr::col(("s", "id")), "run")
            .column(("i", "enabled"))
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "delivery_scope"),
                "s",
                Expr::col(("s", "id"))
                    .equals(("a", "course_run_id"))
                    .and(Expr::col(("i", "enabled")).eq(true))
                    .and(
                        Expr::col(("s", "manager"))
                            .eq(true)
                            .or(Expr::col(("s", "teacher")).eq(true))
                            .or(Expr::col(("s", "client")).eq(true))
                            .or(Expr::col(("s", "learner")).eq(true)),
                    ),
            )
            .and_where(Expr::col(("a", "visible")).eq(true))
            .take()
    }
    pub(super) fn discovery_rooms() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "kind"),
                ("r", "job_id"),
                ("r", "course_run_id"),
            ])
            .from_as(("public", "chat_rooms"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_task_rooms"),
                "t",
                Expr::col(("t", "id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "kind")).is_in(["lecturer_course", "participant_course"]))
            .take()
    }
    pub(super) fn discovery_picker() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "course_run_id"),
                ("j", "created_at"),
                ("j", "time_zone"),
                ("j", "title"),
                ("j", "customer_name"),
            ])
            .from_as(("public", "jobs"), "j")
            .and_where(crate::commands::scalar_field("market_actor", "manager"))
            .take()
    }
    pub(super) fn discovery_courses() -> SelectStatement {
        Query::select()
            .columns([("j", "id")])
            .expr_as(Expr::col(("r", "id")), "course_run_id")
            .columns([("r", "created_at"), ("r", "time_zone"), ("t", "title")])
            .expr_as(Expr::col(("o", "name")), "customer_name")
            .expr_as(Expr::col(("j", "created_at")), "job_created")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .and_where(crate::reader_scope::grant("courses.manage"))
            .take()
    }
    pub(super) fn discovery_course_times() -> SelectStatement {
        Query::select()
            .columns([("s", "course_run_id"), ("s", "starts_at")])
            .from_as(("public", "course_sessions"), "s")
            .and_where(crate::reader_scope::grant("courses.manage"))
            .take()
    }
}
mod owned {
    //! Owned claim financial and interval projections for discovery.
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType,
        extension::postgres::PgBinOper,
    };

    pub(super) fn discovery_busy() -> SelectStatement {
        Query::select()
            .columns(["starts_at", "ends_at"])
            .from(("public", "personal_events"))
            .and_where(Expr::col("user_id").eq(crate::commands::uid()))
            .union(
                UnionType::All,
                Query::select()
                    .columns(["starts_at", "ends_at"])
                    .from(("public", "lecturer_availability"))
                    .and_where(Expr::col("user_id").eq(crate::commands::uid()))
                    .and_where(Expr::col("kind").eq("unavailable"))
                    .take(),
            )
            .union(
                UnionType::All,
                Query::select()
                    .columns(["starts_at", "ends_at"])
                    .from(("public", "assignment_sessions"))
                    .and_where(Expr::col("lecturer_id").eq(crate::commands::uid()))
                    .and_where(Expr::col("released_at").is_null())
                    .take(),
            )
            .take()
    }
    pub(super) fn discovery_match() -> SelectStatement {
        Query::select()
            .column(("a", "id"))
            .column(("r", "teaching_language"))
            .expr_as(Expr::col(("p", "teaching_languages")), "languages")
            .expr_as(Expr::col(("m", "teaching_languages")), "required")
            .expr_as(
                Expr::col(("m", "qualification_topics")).cast_as("text[]"),
                "qualifications",
            )
            .expr_as(Expr::col(("m", "document_evidence_required")), "evidence")
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "lecturer_takeover_exemptions"), "x")
                        .and_where(Expr::col(("x", "lecturer_id")).eq(crate::commands::uid()))
                        .take(),
                ),
                "exempt",
            )
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("a", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "lecturer_matching_preferences"),
                "p",
                Expr::col(("p", "user_id")).eq(crate::commands::uid()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_matching_requirements"),
                "m",
                Expr::col(("m", "job_id")).equals(("a", "id")),
            )
            .and_where(Expr::col(("a", "visible")))
            .take()
    }
    pub(super) fn discovery_case_history() -> SelectStatement {
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "claim_id"),
                ("e", "event_type"),
                ("e", "created_at"),
                ("c", "job_id"),
                ("j", "title"),
                ("j", "time_zone"),
            ])
            .from_as(("public", "claim_events"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("e", "claim_id")),
            )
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
            .and_where(crate::commands::path().eq("/rpc/assignment_case_rows"))
            .and_where(
                Expr::col(("a", "manager"))
                    .or(Expr::col(("a", "teacher"))
                        .and(Expr::col(("c", "lecturer_id")).equals(("a", "id"))))
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("private", "reader_visible_jobs"), "v")
                            .and_where(Expr::col(("v", "id")).equals(("j", "id")))
                            .take(),
                    ))
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("private", "reader_customer_jobs"), "x")
                            .and_where(Expr::col(("x", "id")).equals(("j", "id")))
                            .take(),
                    ))
                    .and(Expr::col(("e", "event_type")).is_in([
                        "cancelled",
                        "substituted_out",
                        "emergency_day_released",
                    ])),
            )
            .take()
    }
    pub(super) fn discovery_owned_index() -> SelectStatement {
        let actor = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "market_actor"))
                .and_where(Expr::col("teacher").or(Expr::col("manager")))
                .take(),
        );
        Query::select()
            .columns([("c", "id"), ("c", "job_id")])
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "lecturer_id")).eq(crate::commands::uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(actor)
            .take()
    }
    pub(super) fn discovery_owned_amounts() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("j", "company_internal"),
                ("j", "title"),
                ("c", "total_amount"),
                ("c", "currency"),
            ])
            .expr_as(
                Expr::col(("am", "accepted")).binary(PgBinOper::CastJsonField, "total_amount"),
                "revised",
            )
            .expr_as(
                Expr::col(("am", "accepted")).binary(PgBinOper::CastJsonField, "currency"),
                "revised_currency",
            )
            .column(("am", "version"))
            .expr_as(super::revisions::internal_fee(), "internal_total")
            .from_as(("private", "discovery_owned_index"), "a")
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
                ("private", "internal_course_revenue"),
                "r",
                super::revisions::internal_revenue_scope(),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "assignment_amendments"),
                "am",
                Expr::col(("am", "claim_id")).equals(("c", "id")),
            )
            .take()
    }
    pub(super) fn discovery_owned_slots() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("s", "claim_id"),
            ])
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "discovery_owned_index"),
                "a",
                Expr::col(("a", "id")).equals(("s", "claim_id")),
            )
            .and_where(Expr::col(("s", "released_at")).is_null())
            .take()
    }
}
mod revisions {
    use crate::{commands::uid, reader_scope::grant};
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    fn accepted(key: &'static str) -> Expr {
        Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, key)
    }

    fn amendment() -> Expr {
        Expr::col(("m", "claim_id")).equals(("c", "id"))
    }

    pub(super) fn discovery_versions() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("m", "version")])
            .from_as(("private", "discovery_assignment"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("private", "assignment_amendments"),
                "m",
                Expr::col(("m", "claim_id")).equals(("a", "id")),
            )
            .take()
    }

    pub(super) fn discovery_revision_terms() -> SelectStatement {
        Query::select()
            .column(("c", sea_query::Asterisk))
            .column(("m", "version"))
            .expr_as(Expr::col(("m", "created_at")), "amended")
            .expr_as(accepted("title"), "accepted_title")
            .expr_as(accepted("scope"), "accepted_scope")
            .expr_as(accepted("time_zone"), "accepted_zone")
            .expr_as(accepted("delivery_type"), "accepted_mode")
            .from_as(("private", "discovery_assignment"), "c")
            .join_as(
                JoinType::LeftJoin,
                ("private", "assignment_amendments"),
                "m",
                amendment(),
            )
            .take()
    }

    pub(super) fn internal_fee() -> Expr {
        Expr::col(("r", "calculation"))
            .binary(PgBinOper::GetJsonField, "fee")
            .binary(PgBinOper::CastJsonField, "total")
    }

    pub(super) fn internal_revenue_scope() -> Expr {
        let internal = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "jobs"), "internal")
                .and_where(Expr::col(("internal", "id")).equals(("c", "job_id")))
                .and_where(Expr::col(("internal", "company_internal")))
                .take(),
        );
        Expr::col(("r", "job_id"))
            .equals(("c", "job_id"))
            .and(Expr::col(("c", "status")).eq("confirmed"))
            .and(internal)
    }

    pub(super) fn discovery_revision_fee() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "amount"),
                ("c", "total_amount"),
                ("c", "rate_unit"),
                ("c", "currency"),
                ("c", "terms"),
            ])
            .expr_as(accepted("amount"), "revised_amount")
            .expr_as(accepted("total_amount"), "revised_total")
            .expr_as(accepted("rate_unit"), "revised_unit")
            .expr_as(accepted("terms"), "revised_terms")
            .columns([("l", "training_snapshot"), ("m", "version")])
            .expr_as(accepted("currency"), "revised_currency")
            .expr_as(internal_fee(), "internal_total")
            .from_as(("private", "discovery_assignment"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("v", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "internal_course_revenue"),
                "r",
                internal_revenue_scope(),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "assignment_amendments"),
                "m",
                amendment(),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "claim_revenue_ledger"),
                "l",
                Expr::col(("l", "claim_id")).equals(("c", "id")),
            )
            .and_where(
                Expr::col(("c", "lecturer_id"))
                    .eq(uid())
                    .or(grant("finance.manage")),
            )
            .take()
    }

    pub(super) fn discovery_revision_place() -> SelectStatement {
        Query::select()
            .columns([("c", "id"), ("j", "customer_name"), ("j", "location")])
            .expr_as(accepted("location"), "revised")
            .column(("m", "version"))
            .from_as(("private", "discovery_assignment"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_customer_jobs"),
                "x",
                Expr::col(("x", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("x", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "assignment_amendments"),
                "m",
                amendment(),
            )
            .take()
    }

    pub(super) fn discovery_confirmation_times() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "claim_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("s", "released_at"),
            ])
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "discovery_assignment"),
                "c",
                Expr::col(("c", "id")).equals(("s", "claim_id")),
            )
            .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("discovery_identity", identity::discovery_identity()),
    built_view!("discovery_jobs", identity::discovery_jobs()),
    built_view!("discovery_customers", identity::discovery_customers()),
    built_view!("discovery_terms", identity::discovery_terms()),
    built_view!("discovery_times", identity::discovery_times()),
    built_view!("discovery_subjects", identity::discovery_subjects()),
    built_view!("discovery_busy", owned::discovery_busy()),
    built_view!("discovery_match", owned::discovery_match()),
    built_view!("discovery_case_history", owned::discovery_case_history()),
    built_view!("discovery_owned_index", owned::discovery_owned_index()),
    built_view!("discovery_owned_amounts", owned::discovery_owned_amounts()),
    built_view!("discovery_owned_slots", owned::discovery_owned_slots()),
    built_view!("discovery_navigation", navigation::discovery_navigation()),
    built_view!("discovery_rooms", navigation::discovery_rooms()),
    built_view!("discovery_picker", navigation::discovery_picker()),
    built_view!("discovery_courses", navigation::discovery_courses()),
    built_view!(
        "discovery_course_times",
        navigation::discovery_course_times()
    ),
    built_view!("discovery_job_files", files::discovery_job_files()),
    built_view!("discovery_sources", files::discovery_sources()),
    built_view!("discovery_titles", files::discovery_titles()),
    built_view!("discovery_favourites", files::discovery_favourites()),
    built_view!("discovery_assignment", files::discovery_assignment()),
    built_view!("discovery_versions", revisions::discovery_versions()),
    built_view!(
        "discovery_revision_terms",
        revisions::discovery_revision_terms()
    ),
    built_view!(
        "discovery_revision_fee",
        revisions::discovery_revision_fee()
    ),
    built_view!(
        "discovery_revision_place",
        revisions::discovery_revision_place()
    ),
    built_view!(
        "discovery_confirmation_times",
        revisions::discovery_confirmation_times()
    ),
];
#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn discovery_customer_fields_keep_their_own_scope() {
        let customers = identity::discovery_customers().to_string(PostgresQueryBuilder);
        assert!(
            customers.contains(r#""a"."released" OR ("a"."company" AND (NOT "a"."visible"))"#),
            "{customers}"
        );
        let jobs = identity::discovery_jobs().to_string(PostgresQueryBuilder);
        assert!(!jobs.contains("customer_name"));
        let place = revisions::discovery_revision_place().to_string(PostgresQueryBuilder);
        assert!(place.contains(r#"INNER JOIN "private"."reader_customer_jobs""#));
    }

    #[test]
    fn discovery_financial_revision_keeps_internal_and_actor_fences() {
        let sql = revisions::discovery_revision_fee().to_string(PostgresQueryBuilder);
        for marker in [
            "'confirmed'",
            "company_internal",
            "finance.manage",
            "auth.uid()",
            "internal_total",
            "training_snapshot",
        ] {
            assert!(sql.contains(marker), "{marker} missing from {sql}");
        }
    }

    #[test]
    fn discovery_distinguishes_compensation_from_policy_version() {
        let sql = identity::discovery_identity().to_string(PostgresQueryBuilder);
        assert!(
            sql.contains(r#""c"."version" AS "compensation_version""#),
            "{sql}"
        );
        assert!(sql.contains(r#"AS "policy_version""#));
    }

    #[test]
    fn fee_precedence_is_not_computed_by_the_database() {
        for projection in [
            revisions::discovery_revision_fee(),
            owned::discovery_owned_amounts(),
        ] {
            let sql = projection.to_string(PostgresQueryBuilder);
            assert!(sql.contains(r#"AS "internal_total""#));
            assert!(!sql.contains("COALESCE") && !sql.contains("CASE WHEN"));
        }
    }

    #[test]
    fn discovery_titles_accepts_owner_and_management_managers() {
        let titles = files::discovery_titles().to_string(PostgresQueryBuilder);
        for role_name in ["'admin'", "'owner'", "'management'"] {
            assert!(
                titles.contains(role_name),
                "{role_name} missing from {titles}"
            );
        }
        assert!(titles.contains(r#""i"."manager""#), "{titles}");
        assert!(titles.contains(r#""i"."teacher""#), "{titles}");
        let identity = identity::discovery_identity().to_string(PostgresQueryBuilder);
        assert!(identity.contains(r#""role" = 'admin'"#), "{identity}");
        assert!(!identity.contains("'management'"), "{identity}");
    }
}
