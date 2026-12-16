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

/// Enumerate visible revision numbers under the caller's transaction and scope.
pub(super) async fn latest(db: &mut PgConnection, scope: ScopeFor<'_>) -> Result<Versions> {
    use crate::invoice_repository::builder::{statement, uuid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query};

    let mut query = Query::select().to_owned();
    match scope {
        ScopeFor::OwnJobs { actor, jobs } => {
            query
                .expr(Expr::col(("v", "id")).cast_as("text"))
                .column(("v", "version"))
                .from_as(("private", "discovery_versions"), "v")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "discovery_owned_index"),
                    "o",
                    Expr::col(("o", "id")).equals(("v", "id")),
                )
                .and_where(Expr::from(Func::cust("auth.uid")).eq(uuid(actor)))
                .and_where(Expr::col(("o", "job_id")).eq(
                    sea_query::extension::postgres::PgFunc::any(
                        Expr::val(jobs.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                    ),
                ));
        }
        ScopeFor::Dashboard(ids) => {
            query
                .expr(Expr::col(("v", "id")).cast_as("text"))
                .column(("v", "version"))
                .from_as(("private", "discovery_versions"), "v")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "discovery_owned_index"),
                    "o",
                    Expr::col(("o", "id")).equals(("v", "id")),
                )
                .and_where(
                    Expr::col(("o", "id")).eq(sea_query::extension::postgres::PgFunc::any(
                        Expr::val(ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>())
                            .cast_as("text[]")
                            .cast_as("uuid[]"),
                    )),
                );
        }
        ScopeFor::Confirmation(id) => {
            query
                .expr(Expr::col("id").cast_as("text"))
                .column("version")
                .from(("private", "discovery_versions"))
                .and_where(Expr::col("id").eq(uuid(id)));
        }
    }
    query.limit(50001);
    let (sql, args) = statement(&query);
    reduce(db, sqlx::query_with(sql, args), 250).await
}
pub(super) async fn reduce<'query>(
    db: &mut PgConnection,
    query: sqlx::query::Query<
        'query,
        sqlx::Postgres,
        impl sqlx::IntoArguments<sqlx::Postgres> + 'query,
    >,
    max_claims: usize,
) -> Result<Versions> {
    let mut rows = query.fetch(db);
    let mut selected = Versions::new();
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        count += 1;
        if count > super::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let row = row?;
        let key: &str = row.try_get(0)?;
        let version: Option<i32> = row.try_get(1)?;
        // The left join supplies a single NULL for an unamended claim.
        if let Some(current) = selected.get_mut(key) {
            if current.is_none() || version.is_none() || *current == version {
                return Err(INVALID);
            }
            *current = (*current).max(version);
        } else {
            selected.insert(key.to_owned(), version);
            if selected.len() > max_claims {
                return Err(INVALID);
            }
        }
    }
    Ok(selected)
}

pub(super) async fn amounts(db: &mut PgConnection, scope: ScopeFor<'_>) -> Result<Vec<PgRow>> {
    let versions = latest(db, scope).await?;
    picked(db, versions, terms_dao::Payload::Amounts).await
}

pub(super) fn total(row: &PgRow) -> Result<Value> {
    use super::{pricing::money, records::cents};
    let total = row
        .try_get::<Option<&str>, _>("revised")?
        .unwrap_or(row.try_get("total_amount")?);
    let currency = row
        .try_get::<Option<&str>, _>("revised_currency")?
        .unwrap_or(row.try_get("currency")?);
    Ok(json!({"total_amount":money(cents(total)?.into())?,"currency":currency}))
}

mod legacy_signatures;
mod terms_dao;
pub(super) use super::period::Starts::{
    Archive as ARCHIVE_STARTS, Release as RELEASE_STARTS, Reveal as REVEAL_STARTS,
    Swap as SWAP_STARTS, Target as TARGET_STARTS,
};
pub(super) mod dao;

pub(super) const INTAKE_DETACHMENT: &str = "select published,kind,starts_at::text,status from private.intake_detachment where id=$1::text::uuid and organisation_id=$2::text::uuid limit $3";

pub(super) const ORG_CLAIMS: &str = "select job_id::text,claim_id::text,company_match,actor_claim from private.organisation_course_claims limit $1";
pub(super) const ORG_STARTS: &str = "select claim_id::text,starts_at::text from private.organisation_course_claim_times where claim_id=any($1::text[]::uuid[])";
pub(super) const CORRECTION_STARTS: &str = "select claim_id::text,starts_at::text from private.correction_active_assignment_sessions where claim_id=$1::text::uuid";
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
        "block_offer_slots" | "block_prior_windows" => {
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
 static STARTS: std::sync::LazyLock<[&str;2]>=std::sync::LazyLock::new(||[CORRECTION_STARTS,super::JobCommand::Starts.signature()]); &*STARTS
 },
        "correction_terms_v2" => terms_dao::allowed(view),
        "change_versions" => terms_dao::allowed(view),
        "change_source_v4" => terms_dao::allowed(view),
        "discovery_owned_amounts" => terms_dao::allowed(view),
        "discovery_revision_terms" | "discovery_revision_place" => dao::allowed(false),
        "discovery_revision_fee" => dao::allowed(true),
        _ => &[],
    }
}
