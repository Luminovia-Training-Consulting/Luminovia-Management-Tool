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
        ",'np_optional','np_busy'"
    } else {
        ""
    };
    writeln!(
        out,
        r"select format('revoke all on private.%I from public,anon,authenticated,service_role', c.relname)
 from pg_catalog.pg_class c
 where c.relnamespace='private'::regnamespace and c.relkind='v'
 and c.relname in ('history_room_list',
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
                   'discovery_confirmation_place','academy_staff_conflicts','academy_publish_facts','academy_staff_chat_references'{optional})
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
    writeln!(
        out,
        r#"select exists(select from pg_attribute where attrelid=to_regclass('private.identity_scope')
 and attname='provision_profiles' and attnum>0 and not attisdropped) as identity_modes \gset
\if :identity_modes
create temporary view lv_enabled_scope as {enabled};
create temporary view lv_disabled_scope as {disabled};
with scope as (select pg_get_viewdef('private.identity_scope'::regclass,false) installed,
 pg_get_viewdef('pg_temp.lv_enabled_scope'::regclass,false) enabled,
 pg_get_viewdef('pg_temp.lv_disabled_scope'::regclass,false) disabled)
select installed=enabled as keep_profiles,
 1/(case when installed in (enabled,disabled)
 and has_table_privilege('{login}','private.identity_scope','SELECT') then 1 else 0 end) as scope_valid
 from scope \gset
drop view pg_temp.lv_enabled_scope,pg_temp.lv_disabled_scope;
\else
-- Bootstrap or upgrade from a reader that predates the profile mode.
select 1/(case when to_regclass('private.identity_initial_target') is null then 1 else 0 end);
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
