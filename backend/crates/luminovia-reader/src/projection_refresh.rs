//! Compatibility guards live in the emitted owner transaction. A controller
//! from before this inventory may still invoke the two generic CLI selectors.
//! Do not infer a request to change an installed mode from a package upgrade.
use super::{identity_profiles, identity_worker};
use std::io::{self, Write};

/// Older snapshots used different column orders for the claim and change
/// views, and formatted catalogue labels inside the database. They are not
/// interchangeable with today's raw fields. The host stops the previous
/// binaries before this transaction. Retire only the grants on known views,
/// retaining dependency objects. Never execute SQL from stored definitions.
pub(super) fn close_previous_shapes(out: &mut impl Write, writer: bool) -> io::Result<()> {
    // Do not revoke writer-only grants on a reader-only refresh.
    let optional = if writer {
        ",'np_optional','np_busy','claim_rule_facts'"
    } else {
        ""
    };
    writeln!(
        out,
        r"select format('revoke all on private.%I from public,anon,authenticated,service_role', c.relname)
 from pg_catalog.pg_class c
 where c.relnamespace='private'::regnamespace and c.relkind='v'
 and c.relname in ('correction_assignment_terms','evidence_records','block_prior','block_eligibility','history_room_list',
                   'notice_claims',
                   'assessment_text_review',
                   'notice_grades',
                   'start_runs','start_meeting_candidate',
                   'learning_file_current','learning_file_framework',
                   'ws_catalogue_runs','ws_course_facts',
                   'assessment_text_people','assessment_timed','assessment_text_extra',
                   'timed_schedule_facts','timed_allowance_facts','timed_roster','learning_decisions',
                   'plan_tool_run','handover_qualifications','att_lessons','att_sign_current',
                   'progress_reviews',
                   'change_source','change_source_v3','series_claims','series_claims_v2','analytics_claim_amounts','commission_claim_inputs','earning_claim_inputs','grading_work','paths_attempts','reservation_latest','learning_grades','learning_submissions','materials_sources','passport_entries','learning_pin_heads','staff_finance_claims','forecast_claim_inputs','reconcile_claims','correction_assignments','correction_assignments_v2','target_catalogue_labels',
                   'discovery_contracts','discovery_owned','discovery_confirmation','discovery_confirmation_fee',
                   'discovery_confirmation_place','academy_staff_conflicts','academy_publish_facts','academy_staff_chat_references','training_settings','timed_preparation','assessment_papers','assessment_files',
                   'ws_repeat','ws_prompt_facts','ws_draw','staff_finance_base','forecast_versions','forecast_base','forecast_claim_starts','forecast_offer_inputs','control_jobs','analytics_jobs',
                   'start_run_index','learning_runs','academy_archive_start','target_catalogue_fields_v2','paths_runs','reader_release_inputs','organisation_course_jobs',
                   'assessment_quiz_shape','library_offers','intake_jobs','intake_courses','release_claims','release_items','swap_assignments'{optional})
 order by c.relname \gexec"
    )
}

/// Retain the execution-specific actor, target and digest branches as a unit.
/// Partial provisioning must be resolved by the operator. No stored SQL is
/// evaluated or copied into the generated installation.
pub(super) fn review(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"select (to_regclass('private.deletion_execution_context') is not null
 or to_regclass('private.removal_operations') is not null
 or to_regclass('private.removal_account_mode') is not null) as paired_review \gset
\if :paired_review
select 1/(case when to_regclass('private.deletion_execution_context') is not null
 and to_regclass('private.removal_operations') is not null
 and has_column_privilege('{login}','private.deletion_plans','snapshot','INSERT')
 and has_table_privilege('{login}','private.deletion_document_target','SELECT')
 then 1 else 0 end);
\else"#
    )
}

/// Recreate the two possible scope definitions as temporary comparison views.
/// PostgreSQL canonicalizes the same source and login on both sides. Never
/// select a branch by grepping stored SQL or by finding leftover grants.
pub(super) fn identity(out: &mut impl Write, login: &str) -> io::Result<()> {
    let enabled = identity_worker::scope(login, true);
    let disabled = identity_worker::scope(login, false);
    use crate::profile_handoff::{readable, required, view_definition};
    use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
    let has_mode = Query::select()
        .expr(1)
        .from(("pg_catalog", "pg_attribute"))
        .and_where(
            Expr::col("attrelid")
                .eq(Func::cust("pg_catalog.to_regclass").arg("private.identity_scope")),
        )
        .and_where(Expr::col("attname").eq("provision_profiles"))
        .and_where(Expr::col("attnum").gt(0))
        .and_where(Expr::col("attisdropped").not())
        .take();
    let modes = Query::select()
        .expr_as(Expr::exists(has_mode), "identity_modes")
        .to_string(PostgresQueryBuilder);
    let shapes = Query::select()
        .expr_as(view_definition("private.identity_scope"), "installed")
        .expr_as(view_definition("pg_temp.lv_enabled_scope"), "enabled")
        .expr_as(view_definition("pg_temp.lv_disabled_scope"), "disabled")
        .take();
    let valid = Expr::col("installed")
        .is_in([Expr::col("enabled"), Expr::col("disabled")])
        .and(readable(login, "private.identity_scope"));
    let compare = Query::select()
        .expr_as(Expr::col("installed").equals("enabled"), "keep_profiles")
        .expr_as(required(valid), "scope_valid")
        .from_subquery(shapes, "scope")
        .to_string(PostgresQueryBuilder);
    let bootstrap = Query::select()
        .expr(required(
            Expr::from(Func::cust("pg_catalog.to_regclass").arg("private.identity_initial_target"))
                .is_null(),
        ))
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"{modes} \gset
\if :identity_modes
create temporary view lv_enabled_scope as {enabled};
create temporary view lv_disabled_scope as {disabled};
{compare} \gset
drop view pg_temp.lv_enabled_scope,pg_temp.lv_disabled_scope;
\else
-- Bootstrap or upgrade from a reader that predates the profile mode.
{bootstrap};
\set keep_profiles false
\endif
\if :keep_profiles"#
    )?;
    // A missing or stale profile permission must not silently reappear.
    // Only the explicit provisioning command can install those permissions.
    identity_profiles::require_installed(out, login)?;
    identity_worker::service_views(out, login, true)?;
    writeln!(out, r"\else")?;
    identity_worker::service_views(out, login, false)?;
    writeln!(out, r"\endif")
}

/// Only extend an existing owner-installed alert scope. Never create its
/// account, activate the timer or change the scheduling cursor here.
pub(super) fn alert_papers(out: &mut impl Write) -> io::Result<()> {
    let settings = crate::training_dao::Scope::Alerts
        .exam_settings()
        .to_string(sea_query::PostgresQueryBuilder);
    let papers = crate::exam_papers::versions(crate::exam_papers::Scope::Alerts)
        .to_string(sea_query::PostgresQueryBuilder);
    writeln!(
        out,
        r#"select to_regclass('portal_alerts.training_settings') is not null as old_exam_alerts,
 (to_regclass('portal_alerts.training_settings') is not null or
  to_regclass('portal_alerts.training_exam_settings') is not null) as has_exam_alerts \gset
\if :has_exam_alerts
select (case when current_user=session_user and exists(
 select from pg_namespace n join pg_class t on t.relnamespace=n.oid
 where n.nspname='portal_alerts' and n.nspowner=current_user::regrole
 and t.relname='target' and t.relkind='v' and t.relowner=n.nspowner)
 and exists(select from pg_roles r where r.rolname='luminovia_alerts' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid)
 and has_table_privilege(r.oid,'portal_alerts.target','SELECT')
 and not has_schema_privilege(r.oid,'portal_alerts','CREATE'))
 then 'luminovia_alerts' else '' end)::regrole;
create or replace view portal_alerts.training_exam_settings with(security_barrier=true) as {settings};
create or replace view portal_alerts.training_paper_versions with(security_barrier=true) as {papers};
revoke all on portal_alerts.training_exam_settings,portal_alerts.training_paper_versions
 from public,anon,authenticated,service_role,luminovia_alerts;
grant select on portal_alerts.training_exam_settings,portal_alerts.training_paper_versions to luminovia_alerts;
\if :old_exam_alerts
revoke all on portal_alerts.training_settings from public,anon,authenticated,service_role,luminovia_alerts;
\endif
\endif"#
    )
}
