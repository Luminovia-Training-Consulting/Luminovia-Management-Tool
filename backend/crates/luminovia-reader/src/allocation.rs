//! One job and one lecturer per transaction. Only the authenticated command
//! login can insert these rows, and self-service cannot create an override.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

mod calendar {
    //! Allocation calendars, availability and claim history.
    use crate::commands::scalar_field;
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType,
        extension::postgres::PgBinOper,
    };

    pub(super) fn allocation_slots() -> SelectStatement {
        Query::select()
            .column(("s", "id"))
            .column(("s", "starts_at"))
            .column(("s", "ends_at"))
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
                JoinType::InnerJoin,
                ("private", "allocation_scope"),
                "a",
                Expr::col(("a", "offer")).equals(("s", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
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
    pub(super) fn allocation_busy() -> SelectStatement {
        let teacher = || scalar_field("allocation_scope", "teacher");
        Query::select()
            .columns(["starts_at", "ends_at"])
            .from(("public", "assignment_sessions"))
            .and_where(Expr::col("released_at").is_null())
            .and_where(Expr::col("lecturer_id").eq(teacher()))
            .union(
                UnionType::All,
                Query::select()
                    .columns(["starts_at", "ends_at"])
                    .from(("public", "personal_events"))
                    .and_where(Expr::col("user_id").eq(teacher()))
                    .take(),
            )
            .union(
                UnionType::All,
                Query::select()
                    .columns(["starts_at", "ends_at"])
                    .from(("public", "lecturer_availability"))
                    .and_where(Expr::col("kind").eq("unavailable"))
                    .and_where(Expr::col("user_id").eq(teacher()))
                    .take(),
            )
            .take()
    }
    pub(super) fn allocation_position() -> SelectStatement {
        Query::select()
            .expr_as(
                Expr::col(("c", "lecturer_id")).equals(("a", "teacher")),
                "own",
            )
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "allocation_scope"),
                "a",
                Expr::col(("a", "offer")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take()
    }
    pub(super) fn allocation_history() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "idempotency_key"),
                ("c", "status"),
            ])
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "staff_assignment_requirement_overrides"), "e")
                        .and_where(Expr::col(("e", "claim_id")).equals(("c", "id")))
                        .take(),
                ),
                "overridden",
            )
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "allocation_scope"),
                "a",
                Expr::col(("c", "lecturer_id")).equals(("a", "teacher")),
            )
            .take()
    }
}
mod restrictions {
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType,
        WithClause,
    };

    pub(super) fn allocation_restrictions() -> SelectStatement {
        let source = Query::select()
            .column(("c", "job_id"))
            .from_as("ancestry", "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "emergency_assignment_days"),
                "e",
                Expr::col(("x", "id")).equals(("e", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("e", "source_claim_id")),
            )
            .take();
        // DISTINCT makes revisiting any prior job a no-op, including for a cycle.
        let ancestry = Query::select()
            .column("offer")
            .from(("private", "allocation_scope"))
            .union(UnionType::Distinct, source)
            .take();
        let cte = CommonTableExpression::new()
            .table_name("ancestry")
            .columns(["id"])
            .query(ancestry)
            .to_owned();
        let with = WithClause::new().recursive(true).cte(cte).to_owned();
        let link = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_job_links"), "j")
                .and_where(Expr::col(("j", "job_id")).equals(("a", "offer")))
                .and_where(Expr::col(("j", "organisation_id")).equals(("b", "organisation_id")))
                .take(),
        );
        let original = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "client_course_requests"), "r")
                .join_as(
                    JoinType::InnerJoin,
                    "ancestry",
                    "x",
                    Expr::col(("x", "id")).equals(("r", "job_id")),
                )
                .and_where(Expr::col(("r", "organisation_id")).equals(("b", "organisation_id")))
                .take(),
        );
        Query::select()
            .column(("b", "organisation_id"))
            .from_as(("private", "company_lecturer_blocks"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("private", "allocation_scope"),
                "a",
                Expr::col(("a", "teacher")).equals(("b", "lecturer_id")),
            )
            .and_where(Expr::col(("b", "blocked")))
            .and_where(link.or(original))
            .with_cte(with)
            .take()
    }
}
mod scope {
    //! Allocation actor pins, target lecturer facts, and contracts.
    use crate::commands::{path, setting_uuid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    fn role(role_name: &'static str) -> Expr {
        exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq(role_name))
                .take(),
        )
    }

    pub(super) fn offer_id() -> Expr {
        setting_uuid("luminovia.offer_id")
    }

    pub(super) fn teacher_id() -> Expr {
        setting_uuid("luminovia.teacher_id")
    }

    pub(super) fn allocation_scope() -> SelectStatement {
        let offer = offer_id();
        let teacher = teacher_id();
        let replacement_target = exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "release_target"))
                .and_where(Expr::col("job_id").eq(offer.clone()))
                .take(),
        );
        let claim_job = path()
            .eq("/rpc/claim_job")
            .and(Expr::col(("a", "teacher")).or(Expr::col(("a", "manager")).and(role("admin"))))
            .and(Expr::col(("a", "id")).eq(teacher.clone()));
        let replacement = path()
            .is_in(["/rpc/claim_replacement", "/rpc/respond_job_substitution"])
            .and(Expr::col(("a", "teacher")))
            .and(Expr::col(("a", "id")).eq(teacher.clone()))
            .and(replacement_target);
        let manager_path = Expr::col(("a", "manager")).and(path().is_in([
            "/rpc/confirm_training_block_assignment",
            "/rpc/manual_assign_job",
            "/rpc/manual_assign_job_with_exception",
            "/rpc/replace_job_lecturer",
        ]));
        Query::select()
            .expr_as(Expr::col(("a", "id")), "actor")
            .column(("a", "manager"))
            .expr_as(offer, "offer")
            .expr_as(teacher, "teacher")
            .from_as(("private", "market_actor"), "a")
            .and_where(claim_job.or(replacement).or(manager_path))
            .take()
    }

    pub(super) fn allocation_person() -> SelectStatement {
        let senior = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).eq("senior_lecturer"))
                .take(),
        );
        let teacher = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        let admin = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).eq("admin"))
                .take(),
        );
        let (exempt, cv) = lecturer_requirements();
        Query::select()
            .columns([("p", "id"), ("p", "active")])
            .expr_as(senior, "senior")
            .expr_as(teacher, "teacher")
            .expr_as(admin, "admin")
            .columns([
                ("c", "mode"),
                ("c", "percent"),
                ("c", "daily_rate"),
                ("c", "currency"),
            ])
            .expr_as(Expr::col(("c", "version")), "compensation_version")
            .expr_as(exempt, "exempt")
            .expr_as(cv, "cv")
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "allocation_scope"),
                "a",
                Expr::col(("a", "teacher")).equals(("p", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "lecturer_compensation"),
                "c",
                Expr::col(("c", "user_id")).equals(("p", "id")),
            )
            .take()
    }

    pub(super) fn allocation_contracts() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "parent_contract_id"),
                ("c", "version"),
                ("c", "effective_from"),
                ("c", "expires_at"),
                ("c", "status"),
                ("c", "revoked_at"),
            ])
            .from_as(("public", "contracts"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "allocation_scope"),
                "a",
                Expr::col(("a", "teacher")).equals(("c", "user_id")),
            )
            .take()
    }

    /// Both views bind the lecturer to alias p.
    pub(crate) fn lecturer_requirements() -> (Expr, Expr) {
        let exempt = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "lecturer_takeover_exemptions"), "x")
                .and_where(Expr::col(("x", "lecturer_id")).equals(("p", "id")))
                .take(),
        );
        let cv = exists(
            Query::select()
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
                .take(),
        );
        (exempt, cv)
    }
}
pub(crate) use scope::lecturer_requirements;
mod terms {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn allocation_terms() -> SelectStatement {
        let invited = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "job_publication_invitees"), "i")
                .and_where(Expr::col(("i", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("i", "lecturer_id")).equals(("a", "teacher")))
                .and_where(Expr::col(("i", "cancelled_at")).is_null())
                .take(),
        );
        let member = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_lecturers"), "l")
                .and_where(Expr::col(("l", "lecturer_id")).equals(("a", "teacher")))
                .and_where(Expr::col(("l", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        let source = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "emergency_assignment_days"), "e")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id")).equals(("e", "source_claim_id")),
                )
                .and_where(Expr::col(("e", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "teacher")))
                .take(),
        );
        let rejected = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_lecturer_decisions"), "d")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id")).equals(("d", "claim_id")),
                )
                .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "teacher")))
                .and_where(Expr::col(("d", "decision")).eq("rejected"))
                .and_where(Expr::col(("d", "rejection_released_at")).is_null())
                .take(),
        );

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
                ("j", "terms"),
                ("j", "terms_version"),
                ("j", "status"),
                ("r", "archived_at"),
                ("r", "own_lecturers_only"),
            ])
            .expr_as(Expr::col(("o", "organisation_id")), "customer")
            .expr_as(Expr::col(("o", "currency")), "gross_currency")
            .columns([
                ("o", "pricing_mode"),
                ("o", "gross_amount"),
                ("o", "gross_total_amount"),
                ("o", "regular_percent"),
                ("o", "senior_percent"),
                ("o", "platform_percent_override"),
                ("o", "platform_share_fixed_total"),
                ("o", "platform_share_per_teaching_day"),
                ("o", "training_components"),
                ("o", "training_creation_preset"),
            ])
            .expr_as(Expr::col(("p", "state")), "audience_state")
            .columns([("p", "audience"), ("p", "selection_ends_at")])
            .expr_as(invited, "invited")
            .expr_as(member, "member")
            .expr_as(source, "source")
            .expr_as(rejected, "rejected")
            .from_as(("private", "allocation_scope"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("a", "offer")),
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
                ("private", "job_publication_plans"),
                "p",
                Expr::col(("p", "job_id")).equals(("j", "id")),
            )
            .take()
    }
}
mod write_core {
    use super::scope::{offer_id as offer, teacher_id as teacher};
    use crate::commands::{Definition, member, path, uid};
    use sea_query::{Expr, ExprTrait};

    pub(super) fn definitions() -> [Definition<Expr>; 7] {
        // Every command is gated by EXISTS(allocation_scope). Use the exact same
        // transaction-local UUID expressions as the scope projection for row pins.
        // Re-selecting each constant expands the entire actor and release plan
        // three times per claim, including in all downstream receipt checks.
        [
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(teacher()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "jobs",
                "id,status,lifecycle_version,capacity",
                "public.jobs",
                Expr::col("id").eq(offer()),
                "select,update(capacity,status,lifecycle_version)",
            ),
            (
                "claims",
                "id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id",
                "public.job_claims",
                Expr::col("job_id")
                    .eq(offer())
                    .and(Expr::col("lecturer_id").eq(teacher())),
                "select,insert(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id)",
            ),
            (
                "slots",
                "claim_id,lecturer_id,starts_at,ends_at",
                "public.assignment_sessions",
                Expr::col("lecturer_id").eq(teacher()).and(member(
                    "claim_id",
                    "allocate_claims",
                    "id",
                )),
                "insert",
            ),
            (
                "overrides",
                "claim_id",
                "private.staff_assignment_requirement_overrides",
                path()
                    .eq("/rpc/manual_assign_job_with_exception")
                    .and(member("claim_id", "allocate_claims", "id")),
                "insert",
            ),
            (
                "ledger",
                "claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,training_snapshot",
                "private.claim_revenue_ledger",
                member("claim_id", "allocate_claims", "id")
                    .and(Expr::col("job_id").eq(offer()))
                    .and(Expr::col("lecturer_id").eq(teacher())),
                "insert",
            ),
            (
                "events",
                "claim_id,actor_id,event_type",
                "public.claim_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("event_type").eq("confirmed"))
                    .and(member("claim_id", "allocate_claims", "id")),
                "insert",
            ),
        ]
    }
}
mod write_related {
    use crate::commands::{Definition, filtered_member, member, scalar_field, uid};
    use sea_query::{Expr, ExprTrait};

    pub(super) fn definitions() -> [Definition<Expr>; 6] {
        [
            (
                "notices",
                "user_id,kind,resource_id,id,created_at",
                "public.notifications",
                Expr::col("user_id")
                    .eq(scalar_field("allocation_scope", "teacher"))
                    .and(Expr::col("kind").eq("claim_confirmed"))
                    .and(member("resource_id", "allocate_claims", "id")),
                "select(id,created_at),insert(user_id,kind,resource_id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("assignment.manually_confirmed"))
                    .and(member("resource_id", "allocate_claims", "id")),
                "insert",
            ),
            (
                "runs",
                "id",
                "public.course_runs",
                Expr::col("id")
                    .eq(scalar_field("allocation_terms", "course_run_id"))
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "rooms",
                "id,job_id,course_run_id,kind,owner_id",
                "public.chat_rooms",
                Expr::col("job_id")
                    .eq(scalar_field("allocation_scope", "offer"))
                    .or(Expr::col("course_run_id")
                        .eq(scalar_field("allocation_terms", "course_run_id"))
                        .and(Expr::col("kind").eq("participant_course"))),
                "select,insert(job_id),update(owner_id)",
            ),
            (
                "members",
                "room_id,user_id,removed_at,joined_at",
                "public.chat_members",
                member("room_id", "allocate_rooms", "id")
                    .and(Expr::col("user_id").eq(scalar_field("allocation_scope", "teacher"))),
                "select,insert(room_id,user_id),update(removed_at,joined_at)",
            ),
            (
                "origins",
                "room_id,user_id,assignment,manual,unknown",
                "private.participant_chat_origins",
                filtered_member(
                    "room_id",
                    "allocate_rooms",
                    "id",
                    Expr::col("kind").eq("participant_course"),
                )
                .and(Expr::col("user_id").eq(scalar_field("allocation_scope", "teacher"))),
                "select,insert(room_id,user_id,assignment,unknown),update(assignment,manual,unknown)",
            ),
        ]
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("allocation_scope", scope::allocation_scope()),
    built_view!("allocation_person", scope::allocation_person()),
    built_view!("allocation_contracts", scope::allocation_contracts()),
    built_view!("allocation_slots", calendar::allocation_slots()),
    built_view!("allocation_busy", calendar::allocation_busy()),
    built_view!("allocation_terms", terms::allocation_terms()),
    built_view!(
        "allocation_restrictions",
        restrictions::allocation_restrictions()
    ),
    built_view!("allocation_position", calendar::allocation_position()),
    built_view!("allocation_history", calendar::allocation_history()),
];
pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    use sea_query::{Expr, Query};

    let scope = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "allocation_scope"))
            .take(),
    );
    let [profile, jobs, claims, slots, overrides, ledger, events] = write_core::definitions();
    let [notices, audit, runs, rooms, members, origins] = write_related::definitions();
    c.install_built(
        "allocate_",
        scope,
        &[
            profile, jobs, claims, slots, overrides, ledger, events, notices, audit, runs, rooms,
            members, origins,
        ],
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn allocation_ancestry_stops_revisiting_jobs() {
        let sql = restrictions::allocation_restrictions().to_string(PostgresQueryBuilder);
        assert!(sql.starts_with(r#"WITH RECURSIVE "ancestry" ("id")"#));
        assert!(sql.contains(" UNION "));
        assert!(!sql.contains("UNION ALL"));
        assert!(sql.contains(r#""e"."source_claim_id""#));
        assert!(sql.contains(r#""a"."teacher" = "b"."lecturer_id""#));
    }

    #[test]
    fn allocation_override_and_room_writes_keep_their_special_scopes() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("allocation_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        let view = |name| {
            sql.split_once(&format!("create or replace view private.allocate_{name} "))
                .unwrap()
                .1
                .split_once(';')
                .unwrap()
                .0
        };
        assert!(view("overrides").contains("'/rpc/manual_assign_job_with_exception'"));
        let claims = view("claims");
        assert_eq!(claims.matches(r#""private"."allocation_scope""#).count(), 1);
        for (field, setting) in [("job_id", "offer_id"), ("lecturer_id", "teacher_id")] {
            assert!(claims.contains(&format!(
            r#""{field}" = CAST(NULLIF(pg_catalog.current_setting('luminovia.{setting}', TRUE), '') AS uuid)"#
        )));
        }
        assert!(view("overrides").contains(r#"SELECT "id" FROM "private"."allocate_claims""#));
        assert!(view("origins").contains(r#""kind" = 'participant_course'"#));
        assert!(
            view("origins")
                .contains(r#""user_id" = (SELECT "teacher" FROM "private"."allocation_scope")"#)
        );
    }
}
