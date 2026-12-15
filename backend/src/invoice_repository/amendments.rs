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

pub(super) async fn latest(db: &mut PgConnection, scope: ScopeFor<'_>) -> Result<Versions> {
    let query = match scope {
        ScopeFor::OwnJobs{actor,jobs} => sqlx::query(
            "select v.id::text,v.version from private.discovery_versions v join private.discovery_owned_index o on o.id=v.id
             where auth.uid()=$1::text::uuid and o.job_id=any($2::text[]::uuid[]) limit 50001"
        ).bind(actor).bind(jobs),
        ScopeFor::Dashboard(ids) => sqlx::query(
            "select v.id::text,v.version from private.discovery_versions v join private.discovery_owned_index o on o.id=v.id
             where o.id=any($1::text[]::uuid[]) limit 50001"
        ).bind(ids),
        ScopeFor::Confirmation(id) => sqlx::query(
            "select id::text,version from private.discovery_versions where id=$1::text::uuid limit 50001"
        ).bind(id),
    };
    reduce(db, query, 250).await
}

pub(super) async fn reduce(
    db: &mut PgConnection,
    query: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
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
    picked(db, versions, AMOUNTS).await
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

pub(super) const AMOUNTS: &str = "select a.id::text,a.job_id::text,a.title,a.company_internal,a.total_amount::text,a.currency,a.revised,a.revised_currency
         from unnest($1::text[]::uuid[],$2::integer[]) picked(id,version)
         join private.discovery_owned_amounts a on a.id=picked.id and a.version is not distinct from picked.version
         order by a.job_id,a.id limit 251";

pub(super) const OWN_DETAIL: &str = "select f.amount::text,f.total_amount::text,f.currency,f.terms,f.rate_unit,
        f.revised_amount,f.revised_total,f.revised_unit,f.revised_terms,f.revised_currency,c.terms_version,c.created_at::text
        from private.discovery_owned_index o join private.discovery_assignment c on c.id=o.id
        join private.discovery_revision_fee f on f.id=o.id
        where auth.uid()=$1::text::uuid and o.id=$2::text::uuid and f.version is not distinct from $3::integer";

pub(super) const CONFIRMATION: &str = "select c.status,c.created_at::text,c.amended::text,c.display_name,c.title,c.description,c.time_zone,c.delivery_type,
 c.accepted_title,c.accepted_scope,c.accepted_zone,c.accepted_mode,c.terms_version,c.contract_version,
 p.customer_name,p.revised,p.location,f.id is not null as fee_visible,
 f.amount::text,f.total_amount::text,f.currency,f.terms,f.rate_unit,f.revised_amount,f.revised_total,f.revised_unit,f.revised_terms,
 f.revised_currency,f.training_snapshot::text
 from private.discovery_revision_terms c
 left join private.discovery_revision_place p on p.id=c.id and p.version is not distinct from $2::integer
 left join private.discovery_revision_fee f on f.id=c.id and f.version is not distinct from $2::integer
 where c.id=$1::text::uuid and c.version is not distinct from $2::integer";

// Pick the first two confirmed assignments before expanding their
// revisions. Two amendments of one claim must never mimic two lecturers.
const CORRECTION_VERSIONS: &str = "select id::text,version from private.correction_versions
 where id in (select c.id from private.correction_claim_index c order by c.id limit 2) limit 50001";
const CHANGE_VERSIONS: &str = "select id::text,version from private.change_versions where id=any($1::text[]::uuid[]) limit 50001";
pub(super) const INTAKE_DETACHMENT: &str = "select published,kind,starts_at::text,status from private.intake_detachment where id=$1::text::uuid and organisation_id=$2::text::uuid limit $3";
pub(super) const LIBRARY_OFFER_SLOTS: &str = "select job_id::text as claim_id,starts_at::text from private.library_offer_slots where job_id=any($1::text[]::uuid[])";
pub(super) const QUIZ_SLOTS: &str =
    "select starts_at::text from private.assessment_quiz_slots limit $1";
pub(super) const PATH_STARTS: &str = "select run_id::text as claim_id,starts_at::text from private.paths_run_sessions where run_id=any($1::text[]::uuid[])";
pub(super) const ARCHIVE_STARTS: &str = "select id::text as claim_id,starts_at::text from private.academy_archive_sessions where id=any($1::text[]::uuid[])";
pub(super) const TARGET_STARTS: &str = "select course_run_id::text as claim_id,starts_at::text from private.target_course_times where course_run_id=any($1::text[]::uuid[])";
pub(super) const REVEAL_STARTS: &str = "select claim_id::text as claim_id,starts_at::text from private.reader_release_session_times where claim_id=any($1::text[]::uuid[])";
pub(super) const ORG_CLAIMS: &str = "select job_id::text,claim_id::text,company_match,actor_claim from private.organisation_course_claims limit $1";
pub(super) const ORG_STARTS: &str = "select claim_id::text,starts_at::text from private.organisation_course_claim_times where claim_id=any($1::text[]::uuid[])";
pub(super) const RELEASE_STARTS: &str = "select claim_id::text,starts_at::text from private.release_session_times where claim_id=any($1::text[]::uuid[])";
pub(super) const SWAP_STARTS: &str = "select job_id::text as claim_id,starts_at::text from private.swap_job_times where job_id=any($1::text[]::uuid[])";
pub(super) const CORRECTION_STARTS: &str = "select claim_id::text,starts_at::text from private.correction_active_assignment_sessions where claim_id=$1::text::uuid";
const CORRECTION:&str="select id::text,lecturer_id::text,own,amount::text,total_amount::text,terms,rate_unit,currency,contract_id::text,ledger,gross_amount::text,gross_total_amount::text,organisation_id::text,ledger_currency,accepted::text,version,invoiced,under_review,billed,reserved
 from private.correction_terms_v2 c
 join unnest($1::text[]::uuid[],$2::integer[]) picked(claim_key,revision_number)
 on c.id=picked.claim_key and c.version is not distinct from picked.revision_number
 order by c.id limit 2";
const CHANGE:&str="select id::text,job_id::text,lecturer_id::text,course_run_id::text,staff,commissioned,
 claim_status::text,title,time_zone,delivery_type,location,description,lifecycle_version,job_status::text,capacity::integer,company_internal,
 amount::text,total_amount::text,currency,rate_unit,terms,display_name,version,accepted::text,effective_rate,effective_total,requires_contract,teacher,replacement,released,submitted,readiness_version,meeting_url,
 gross_amount::text,gross_total_amount::text,gross_currency,ledger_company::text,run_company::text,disclosed,sibling,invoiced,billed,under_review,reserved,requested,request_kind_matches,request_run_matches,evidence
 from private.change_source_v4 c
 join unnest($1::text[]::uuid[],$2::integer[]) picked(claim_key,revision_number)
 on c.id=picked.claim_key and c.version is not distinct from picked.revision_number limit 50001";

const SERIES: &str = "select c.id::text,c.title,c.status,c.currency,c.mine,c.company_internal,c.total_amount::text,c.invoiced,
        c.contract_id::text,c.created_at::text,c.amendment::text,c.amended,
        exists(select from private.series_exceptions e where e.claim_id=c.id and e.revoked_at is null) as exception,
        exists(select from private.series_corrections a where a.claim_id=c.id and a.withdrawn_at is null) as correction
        from private.series_terms c
 join unnest($1::text[]::uuid[],$2::integer[]) picked(claim_key,revision_number)
 on c.id=picked.claim_key and c.version is not distinct from picked.revision_number limit 50001";
const SERIES_VERSIONS: &str = "select id::text,version from private.series_versions where id=any($1::text[]::uuid[]) limit 50001";
const SUBMISSION: &str = "select c.id::text,c.job_id::text,c.status,c.invoiced,c.company_internal,s.currency::text,
 s.amended,s.total_amount::text,s.amendment::text from private.case_claims c
 join private.series_terms s on s.id=c.id
 join unnest($1::text[]::uuid[],$2::integer[]) picked(claim_key,revision_number)
 on s.id=picked.claim_key and s.version is not distinct from picked.revision_number where c.mine order by c.id limit 50001";
const SUBMISSION_VERSIONS: &str = "select id::text,version from private.series_versions where mine and id=any($1::text[]::uuid[]) limit 50001";

pub(super) async fn selected_terms(
    db: &mut PgConnection,
    edit: TermsFor<'_>,
) -> Result<Vec<PgRow>> {
    let (query, statement, limit) = match edit {
        TermsFor::Submission(ids) => (
            sqlx::query(SUBMISSION_VERSIONS).bind(ids),
            SUBMISSION,
            super::MAX_PAYMENTS,
        ),
        TermsFor::Series(ids) => (
            sqlx::query(SERIES_VERSIONS).bind(ids),
            SERIES,
            super::MAX_PAYMENTS,
        ),
        TermsFor::Change(ids) => (
            sqlx::query(CHANGE_VERSIONS).bind(ids),
            CHANGE,
            super::MAX_PAYMENTS,
        ),
        TermsFor::Correction => (sqlx::query(CORRECTION_VERSIONS), CORRECTION, 2),
    };
    let versions = reduce(db, query, limit).await?;
    picked(db, versions, statement).await
}

async fn picked(
    db: &mut PgConnection,
    mut versions: Versions,
    statement: &'static str,
) -> Result<Vec<PgRow>> {
    if versions.is_empty() {
        return Ok(Vec::new());
    }
    let (keys, numbers): (Vec<_>, Vec<_>) =
        versions.iter().map(|(key, n)| (key.as_str(), *n)).unzip();
    let rows = sqlx::query(statement)
        .bind(&keys)
        .bind(numbers)
        .fetch_all(db)
        .await?;
    if rows.len() != keys.len() {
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
    use super::learning::assessment;
    use super::learning_files::metadata;
    use super::materials::catalogue;
    use super::progress::status;
    use super::settlement::reconciliation;
    use super::{earnings, preferences::statement};
    use super::{forecast, staff, summary};
    match view {
        "evidence_invoice_items" => &[super::accounting::evidence::INVOICES],
        "block_offer_slots" => &[super::planner_blocks::assignment::OFFER],
        "block_prior_windows" => &[super::planner_blocks::assignment::PRIOR],
        "assessment_paper_versions" => &[super::exam_papers::SUBMISSION],
        "timed_student_versions" => &[super::exam_papers::STATE],
        "training_paper_versions" => &[super::exam_papers::TRAINING],
        "timed_paper_versions" => &[super::exam_papers::TIMED],
        "notice_removal_details" => &[super::preferences::inbox::REMOVALS],
        "learning_file_pin_versions" => &[metadata::PINS],
        "learning_file_pinned_framework" => &[metadata::FRAMEWORK],
        "learning_file_revisions" => &[metadata::VERSIONS],
        "learning_file_metadata" => &[metadata::METADATA],
        "assessment_own_allowances" => &[super::assessments::OWN_TIME],
        "assessment_time_history" => &[super::assessments::exam::HISTORY],
        "progress_review_facts" => &[status::REVIEW_KEYS, status::REVIEW_STATE],
        "learning_pin_numbers" => &[assessment::PINS],
        "learning_pinned_decisions" => &[assessment::DECISIONS],
        "timed_own_versions" => &[super::exams::OWN],
        "timed_allowance_versions" => &[super::exams::ROSTER],
        "commission_versions" => &[commission::VERSIONS],
        "commission_terms" => &[commission::INPUTS],
        "commission_prices" => &[commission::INPUTS, summary::PLATFORM],
        "earning_versions" => &[earnings::VERSIONS, statement::VERSIONS],
        "earning_terms" => &[earnings::CLAIMS, statement::CLAIMS],
        "earning_reviews" => &[earnings::REVIEWS, earnings::CLAIMS],
        "grading_attempt_history" => &[attempt_history::GRADE_KEYS, attempt_history::GRADES],
        "paths_attempt_history" => &[attempt_history::PATH_KEYS, attempt_history::PATHS],
        "learning_grade_history" => &[assessment::GRADE_VERSIONS, assessment::GRADES],
        "learning_submission_history" => &[assessment::REVIEW_VERSIONS, assessment::SUBMISSIONS],
        "materials_source_versions" => &[catalogue::SOURCE_VERSIONS],
        "materials_source_payload" => &[catalogue::SOURCE_PAYLOAD],
        "passport_versions" => &[super::edge_users::PASSPORT_VERSIONS],
        "passport_attestations" => &[super::edge_users::PASSPORT_EVENTS],
        "analytics_job_times" => &[super::analytics::JOBS, super::vacancies::ANALYTICS_TIMES],
        "control_job_times" => &[super::control::JOBS, super::vacancies::CONTROL_TIMES],
        "ws_repeat_candidates" => &[super::workspace::REPEAT_QUERY],
        "ws_pending_draws" => &[super::workspace::DRAW_QUERY, super::workspace::PROMPT_QUERY],
        "ws_prompt_facts_v2" => &[super::workspace::PROMPT_QUERY],
        "forecast_active_sessions" => &[
            forecast::SCHEDULE,
            super::revenue::ANCHORS,
            super::revenue::STARTS,
        ],
        "forecast_versions_v2" => &[forecast::VERSIONS, summary::VERSIONS, staff::VERSIONS],
        "forecast_terms" => &[forecast::CLAIMS, summary::INTERNAL, staff::CLAIMS],
        "staff_platform_versions" => &[staff::PLATFORM_VERSIONS],
        "staff_platform_terms" => &[staff::CLAIMS],
        "reconcile_versions" => &[reconciliation::VERSIONS],
        "reconcile_prices" => &[reconciliation::PRICES],
        "reconcile_terms" | "reconcile_gross" => &[reconciliation::CLAIMS],
        "analytics_revisions" => &[super::analytics::VERSIONS],
        "analytics_terms" => &[super::analytics::CLAIMS],
        "series_versions" => &[SERIES_VERSIONS, SUBMISSION_VERSIONS],
        "series_terms" => &[SERIES, SUBMISSION],
        "correction_versions" => &[CORRECTION_VERSIONS],
        "intake_detachment" => &[INTAKE_DETACHMENT],
        "assessment_quiz_slots" => &[QUIZ_SLOTS],
        "library_offer_slots" => &[LIBRARY_OFFER_SLOTS],
        "paths_run_sessions" => &[PATH_STARTS],
        "academy_archive_sessions" => &[ARCHIVE_STARTS],
        "target_course_times" => &[TARGET_STARTS],
        "reader_release_session_times" => &[REVEAL_STARTS],
        "organisation_course_claims" => &[ORG_CLAIMS, ORG_STARTS],
        "organisation_course_claim_times" => &[ORG_STARTS],
        "release_session_times" => &[RELEASE_STARTS],
        "swap_job_times" => &[SWAP_STARTS],
        "correction_active_assignment_sessions" => &[CORRECTION_STARTS],
        "correction_terms_v2" => &[CORRECTION],
        "change_versions" => &[CHANGE_VERSIONS],
        "change_source_v4" => &[CHANGE],
        "discovery_owned_amounts" => &[AMOUNTS],
        "discovery_revision_terms" | "discovery_revision_place" => &[CONFIRMATION],
        "discovery_revision_fee" => &[OWN_DETAIL, CONFIRMATION],
        _ => &[],
    }
}
