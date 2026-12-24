//! Resolve revision numbers first, then read only the chosen terms from
//! independently scoped projections in the same transaction.
use super::ReadError;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;
use sqlx::postgres::PgRow;
use std::collections::BTreeMap;

pub(super) enum ScopeFor<'a> {
    OwnJobs { actor: &'a str, jobs: &'a [String] },
    Dashboard(&'a [&'a str]),
    Confirmation(&'a str),
}

#[derive(Clone, Copy)]
pub(super) enum TermsFor<'a> {
    Change(&'a [String]),
    Correction,
    Series(&'a [&'a str]),
    Submission(&'a [String]),
}

pub(super) type Versions = BTreeMap<String, Option<i32>>;

pub(super) use dao::{latest, reduce};

pub(super) async fn amounts(db: &mut PgConnection, scope: ScopeFor<'_>) -> Result<Vec<PgRow>> {
    let versions = latest(db, scope).await?;
    picked(db, versions, terms_dao::Payload::Amounts).await
}

/// A stored internal fee is a full assignment amount, including explicit zero.
/// Otherwise use the selected signed amendment before the original terms.
#[derive(Clone, Copy)]
pub(super) struct FeeOverride<'a>(Option<&'a str>);

impl<'a> FeeOverride<'a> {
    pub(super) fn read(row: &'a PgRow) -> Result<Self> {
        Ok(Self(row.try_get("internal_total")?))
    }

    pub(super) fn amount(self, revised: Option<&'a str>, original: &'a str) -> &'a str {
        self.0.or(revised).unwrap_or(original)
    }

    pub(super) fn unit(self, accepted: &'a str) -> &'a str {
        if self.0.is_some() {
            "fixed_total"
        } else {
            accepted
        }
    }
}

pub(super) fn total(row: &PgRow) -> Result<Value> {
    use super::{pricing::money, records::cents};
    let total =
        FeeOverride::read(row)?.amount(row.try_get("revised")?, row.try_get("total_amount")?);
    let currency = row
        .try_get::<Option<&str>, _>("revised_currency")?
        .unwrap_or(row.try_get("currency")?);
    Ok(json!({"total_amount":money(cents(total)?.into())?,"currency":currency}))
}

mod terms_dao;
pub(super) use super::period::Starts::{
    Archive as ARCHIVE_STARTS, Release as RELEASE_STARTS, Reveal as REVEAL_STARTS,
    Swap as SWAP_STARTS, Target as TARGET_STARTS,
};
pub(super) mod dao;

pub(super) async fn selected_terms(
    db: &mut PgConnection,
    edit: TermsFor<'_>,
) -> Result<Vec<PgRow>> {
    let (payload, versions) = terms_dao::latest(db, edit).await?;
    picked(db, versions, payload).await
}

async fn picked(
    db: &mut PgConnection,
    mut versions: Versions,
    payload: terms_dao::Payload,
) -> Result<Vec<PgRow>> {
    if versions.is_empty() {
        return Ok(Vec::new());
    }
    let rows = terms_dao::read(db, payload, &versions).await?;
    if rows.len() != versions.len() {
        return Err(STALE);
    }
    for row in &rows {
        versions
            .remove(row.try_get::<&str, _>("id")?)
            .ok_or(STALE)?;
    }
    Ok(rows)
}

/// The reader permits revision payloads only in statements binding the
/// selected version. Version enumeration itself never returns signed terms.
pub fn revision_statements(view: &str) -> &'static [&'static str] {
    use super::attempt_history;
    use super::commission;
    use super::earnings;
    use super::learning::assessment;
    use super::materials::catalogue;
    use super::progress;
    use super::settlement::reconciliation;
    use super::{forecast, staff};
    match view {
        "training_paper_versions"
        | "timed_student_versions"
        | "assessment_paper_versions"
        | "timed_paper_versions" => super::exam_papers::dao::allowed(view),
        "evidence_invoice_items" => super::accounting::evidence::invoice_signatures(),
        "block_offer_slots" | "block_offer_facts" | "block_prior_windows" => {
            super::planner_blocks::assignment::signatures(view)
        }
        "notice_removal_details" => super::preferences::inbox::removal_signatures(),
        "learning_file_pin_versions"
        | "learning_file_pinned_framework"
        | "learning_file_revisions"
        | "learning_file_metadata" => super::learning_files::dao::allowed(view),
        "assessment_own_allowances" => super::exams::dao::allowed(view),
        "assessment_time_history" => super::exams::dao::allowed(view),
        "progress_review_facts" => progress::signatures(),
        "learning_pin_numbers" => assessment::allowed(view),
        "learning_pinned_decisions" => assessment::allowed(view),
        "timed_own_versions" => super::exams::dao::allowed(view),
        "timed_allowance_versions" => super::exams::dao::allowed(view),
        "commission_versions" | "commission_terms" | "commission_prices" => {
            commission::allowed(view)
        }
        "earning_versions" | "earning_terms" | "earning_reviews" => earnings::allowed(view),
        "grading_attempt_history" => attempt_history::signatures(view),
        "paths_attempt_history" => attempt_history::signatures(view),
        "learning_grade_history" => assessment::allowed(view),
        "learning_submission_history" => assessment::allowed(view),
        "materials_source_versions" => catalogue::signatures(view),
        "materials_source_payload" => catalogue::signatures(view),
        "passport_versions" | "passport_attestations" => super::edge_users::dao::signatures(view),
        "analytics_job_times" => super::period::starts_dao::signatures(view),
        "control_job_times" => super::period::starts_dao::signatures(view),
        "ws_repeat_candidates" | "ws_pending_draws" | "ws_prompt_facts_v2" => {
            super::workspace::allowed(view)
        }
        "forecast_active_sessions" => forecast::dao::session_signatures(),
        "forecast_versions_v2"
        | "forecast_terms"
        | "staff_platform_versions"
        | "staff_platform_terms" => staff::allowed(view),
        "reconcile_versions" => reconciliation::signatures(view),
        "reconcile_prices" => reconciliation::signatures(view),
        "reconcile_terms" | "reconcile_gross" => reconciliation::signatures(view),
        "analytics_revisions" | "analytics_terms" => super::analytics::signatures(view),
        "series_versions" => terms_dao::allowed(view),
        "series_terms" => terms_dao::allowed(view),
        "correction_versions" => terms_dao::allowed(view),
        "intake_detachment" => super::catalogue::intake_signatures(),
        "assessment_quiz_slots" => super::assessments::quiz_slot_signatures(),
        "library_offer_slots" => super::period::starts_dao::signatures(view),
        "paths_run_sessions" => super::pathways::start_signatures(),
        "academy_archive_sessions" => super::period::starts_dao::signatures(view),
        "target_course_times" => super::period::starts_dao::signatures(view),
        "reader_release_session_times" => super::period::starts_dao::signatures(view),
        "organisation_course_claims" => super::organisations::signatures(view),
        "organisation_course_claim_times" => super::organisations::signatures(view),
        "release_session_times" => super::period::starts_dao::signatures(view),
        "swap_job_times" => super::period::starts_dao::signatures(view),
        "correction_active_assignment_sessions" => {
            static STARTS: std::sync::LazyLock<[&str; 1]> =
                std::sync::LazyLock::new(|| [super::JobCommand::Starts.signature()]);
            &*STARTS
        }
        "correction_terms_v2" => terms_dao::allowed(view),
        "change_versions" => terms_dao::allowed(view),
        "change_source_v4" => terms_dao::allowed(view),
        "discovery_owned_amounts" => terms_dao::allowed(view),
        "discovery_revision_terms" | "discovery_revision_place" => dao::allowed(false),
        "discovery_revision_fee" => dao::allowed(true),
        _ => &[],
    }
}

#[test]
fn personal_fee_and_unit_resolve_together() {
    for (internal, revised, expected, unit) in [
        (Some("0"), Some("4750"), "0", "fixed_total"),
        (Some("490.00"), None, "490.00", "fixed_total"),
        (None, Some("0"), "0", "day"),
        (None, Some("300"), "300", "day"),
        (None, None, "250", "day"),
    ] {
        let fee = FeeOverride(internal);
        assert_eq!(fee.amount(revised, "250"), expected);
        assert_eq!(fee.unit("day"), unit);
    }
}
