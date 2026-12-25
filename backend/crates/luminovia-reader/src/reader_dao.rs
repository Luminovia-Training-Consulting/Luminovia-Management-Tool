//! SeaQuery role checks and static transaction/view/drop DDL for `luminovia-reader`.
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use std::io::{self, Write};

// Transaction and session-local settings cannot be expressed in sea-query.
pub(super) const TX_BEGIN_PG_CATALOG: &str = "begin; set local search_path=pg_catalog;";
pub(super) const TX_BEGIN_LOCKED: &str =
    "begin;\nset local lock_timeout='5s';\nset local search_path=pg_catalog;";
pub(super) const TX_COMMIT: &str = "commit;";

// Static DROP VIEW DDL for retired aggregate projections.
pub(super) const RETIRE_AGGREGATES_BATCH_1: &str = "drop view if exists private.ws_catalogue_courses,private.ws_course_scope,
             private.ws_contacts,private.ws_sessions,private.progress_closeout_people,
             private.progress_quiz,private.ws_best,private.organisation_schedule_course,private.organisation_schedule_facts,
             private.change_offers,private.change_source_v2,private.change_source_v3,
             private.correction_assignments_v2,private.series_claims_v2,
             private.discovery_confirmation,private.discovery_confirmation_fee,private.discovery_confirmation_place,
             private.discovery_contracts,private.discovery_owned,private.organisation_schedule_jobs,
             private.timed_schedule_facts,private.timed_allowance_facts,private.timed_roster,
             private.learning_decisions,private.plan_tool_run,private.handover_qualifications,
             private.att_lessons,private.att_sign_current,private.progress_reviews,
             private.assessment_text_people,private.assessment_timed,private.assessment_text_extra,
             private.ws_catalogue_runs,private.ws_course_facts,
             private.learning_file_current,private.learning_file_framework,
             private.start_runs,private.start_meeting_candidate,
             private.notice_grades,
             private.assessment_text_review,
             private.training_settings,private.timed_preparation,
             private.assessment_papers,private.assessment_files,
             private.correction_assignment_terms,private.evidence_records,private.block_prior,private.block_eligibility,private.claim_rule_facts,
             private.notice_claims,
             private.history_room_list,
             private.ws_repeat,private.ws_prompt_facts,private.ws_draw,private.staff_finance_base,private.forecast_versions,private.forecast_base,private.forecast_claim_starts,private.forecast_offer_inputs,private.control_jobs,private.analytics_jobs,
             private.start_run_index,private.learning_runs,private.academy_archive_start,private.target_catalogue_fields_v2,private.paths_runs,private.reader_release_inputs,private.organisation_course_jobs,
             private.assessment_quiz_shape,private.library_offers,private.intake_jobs,private.intake_courses,private.release_items,private.swap_assignments,private.release_claims,
             private.analytics_claims,private.analytics_claim_amounts,private.commission_claim_inputs,private.earning_claim_inputs,private.grading_work,private.paths_attempts,private.reservation_latest,private.learning_grades,private.learning_submissions,private.materials_sources,private.passport_entries,private.learning_pin_heads,private.staff_finance_claims,private.forecast_claim_inputs,private.reconcile_claims,private.ws_catalogue_facts,private.ws_details restrict;";

pub(super) const RETIRE_AGGREGATES_BATCH_2: &str = "drop view if exists private.workflow_template_count,private.plan_ops_template_count,private.reservation_rate,private.academy_capacity_facts,private.academy_staff_conflicts,private.academy_publish_facts,private.academy_staff_chat_references,private.np_optional,private.np_busy,private.upload_package_status restrict; commit;";

/// Emit the security-barrier view header, guarded source wrapper, and REVOKE DDL.
pub(super) fn write_projection_header_and_revoke(
    out: &mut impl Write,
    name: &str,
    rows: &str,
    predicate: Option<&str>,
) -> io::Result<()> {
    // View DDL, security_barrier, and wrapping pre-rendered SQL fragments require static DDL.
    writeln!(
        out,
        "create or replace view private.{name} with (security_barrier=true) as"
    )?;
    if let Some(predicate) = predicate {
        writeln!(
            out,
            "select source.* from ({rows}) source where (select authorized from private.dashboard_reader) and {predicate};"
        )?;
    } else {
        writeln!(
            out,
            "select source.* from ({rows}) source where (select authorized from private.dashboard_reader);"
        )?;
    }
    writeln!(
        out,
        "revoke all on private.{name} from public, anon, service_role, authenticated;"
    )
}

/// Emit the authenticated SELECT grant for an exposed projection view.
pub(super) fn write_projection_grant(out: &mut impl Write, name: &str) -> io::Result<()> {
    // GRANT DDL cannot be expressed via sea-query.
    writeln!(out, "grant select on private.{name} to authenticated;")
}

/// Emit preflight `regrole` and isolated-role checks for an installer login.
pub(super) fn write_login_checks(out: &mut impl Write, login: &str) -> io::Result<()> {
    let regrole = Query::select()
        .expr(Expr::val(login).cast_as("regrole"))
        .to_string(PostgresQueryBuilder);
    let membership = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_auth_members"), "m")
        .and_where(Expr::col(("m", "member")).equals(("r", "oid")))
        .and_where(
            Expr::col(("m", "roleid"))
                .ne(Expr::val("authenticated").cast_as("regrole"))
                .or(Expr::col(("m", "admin_option")))
                .or(Expr::col(("m", "inherit_option"))),
        )
        .take();
    let mut role = Query::select();
    role.expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col(("r", "rolname")).eq(login))
        .and_where(Expr::col(("r", "rolcanlogin")));
    for flag in [
        "rolsuper",
        "rolinherit",
        "rolcreatedb",
        "rolcreaterole",
        "rolreplication",
        "rolbypassrls",
    ] {
        role.and_where(Expr::col(("r", flag)).not());
    }
    role.and_where(Expr::from(
        Func::cust("pg_catalog.pg_has_role")
            .arg(Expr::col(("r", "oid")))
            .arg("authenticated")
            .arg("SET"),
    ))
    .and_where(Expr::exists(membership).not());
    let isolated: Expr = Expr::case(Expr::exists(role), login).finally("").into();
    let verified = Query::select()
        .expr(isolated.cast_as("regrole"))
        .to_string(PostgresQueryBuilder);
    writeln!(out, "{regrole};")?;
    writeln!(out, "{verified};")
}
