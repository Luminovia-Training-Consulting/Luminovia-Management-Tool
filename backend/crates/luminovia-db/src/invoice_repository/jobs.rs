//! Marketplace discovery, matching and allocation operations.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, records::instant};
use luminovia_domain::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod access_dao;
mod activity_dao;
mod actor_dao;
mod decision_dao;
pub use activity_dao::{JobWrite, job_write_hooks};
pub use decision_dao::{job_decision_hooks, job_decision_signatures};
pub(crate) mod allocate;
use super::amendments;
pub(crate) mod briefing;
pub(crate) mod candidates;
mod change_activity_dao;
pub use change_activity_dao::{job_change_hooks, replanned_course_signatures};
mod author_dao;
pub(crate) mod changes;
pub(crate) mod correction;
pub(crate) mod creation;
pub(crate) mod discovery;
pub(crate) mod dispatch;
pub(crate) mod handoffs;
pub use author_dao::{JobCommand, job_command_hooks};
mod job_revision_dao;
pub(crate) mod lifecycle;
pub use job_revision_dao::{JobRevision, job_revision_hooks};
pub(crate) mod matching;
pub(crate) mod own;
pub(crate) mod picker;
pub(crate) mod publish;
pub(crate) mod release;
pub(crate) mod transfer;
pub(crate) mod views;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
const INVALID: ReadError = ReadError::Invalid;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobsEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Job {
    p_job_id: String,
}

super::api_routes::api_routes! {
 JOB_ROUTES, JobRequest, jobs;
 SickDay(release::emergency::Request),"report_assignment_sick_day",true,release::emergency::report;
ProposeCompanyChange(changes::company::Proposal),"submit_company_assignment_change",true,changes::company::submit;
 DecideCompanyChange(changes::company::Decision),"decide_company_assignment_change",true,changes::company::decide;
ChangeAction(changes::consent::Action),"assignment_change_action",true,changes::consent::act;
ChangeSave(changes::draft::Save),"save_assignment_change",true,changes::draft::save;
ChangeCasesDetail(changes::Detail),"assignment_changes",false,changes::details;
 Changeable(Empty),"changeable_assignments",false,changes::candidates;
 ChangeableLink(changes::Link),"changeable_assignments_for_link",false,changes::linked;
ChangeCases(changes::Page),"assignment_change_cases_page",false,changes::page;
 DirectSnapshot(Job),"job_direct_edit_snapshot",false,correction::read;
 DirectEdit(correction::Edit),"apply_job_direct_edit",true,correction::write;
 DraftChange(creation::draft::Change),"training_offer_creator_draft_action",true,creation::draft::action;
 Defaults(creation::Run),"course_run_job_defaults",false,creation::defaults;
 FromRun(creation::Linked),"create_course_run_job",true,creation::linked;
 FromPreset(creation::Preset),"create_training_offer_from_preset",true,creation::preset;
 NewJob(creation::Plain),"create_job",true,creation::plain;
 Capacity(creation::Capacity),"create_capacity_job",true,creation::capacity;
 Commission(creation::Commission),"create_commission_job",true,creation::commission;
 SetStatus(lifecycle::Status),"set_job_status",true,lifecycle::set_status;
 SwapBoard(Empty),"replacement_marketplace",false,transfer::market::board;
 SwapAssignments(Empty),"replacement_assignments",false,transfer::market::assignments;
 SwapOpen(transfer::market::Open),"request_replacement",true,transfer::market::open;
 SwapClaim(transfer::market::Take),"claim_replacement",true,transfer::market::take;
 SwapCancel(transfer::market::Cancel),"cancel_replacement",true,transfer::market::cancel;
 SubCandidates(transfer::Search),"substitution_candidates",false,transfer::list;
 Propose(transfer::Proposal),"propose_job_substitution",true,transfer::propose;
 Respond(transfer::Response),"respond_job_substitution",true,transfer::respond;
 Waiting(Job),"job_waitlist",false,handoffs::waiting;
 Waitlist(Empty),"my_job_waitlist",false,handoffs::list;
 Leave(handoffs::Leave),"set_job_waitlist",true,handoffs::leave;
 Substitutions(handoffs::Filter),"job_substitutions",false,handoffs::substitutions;
 OwnAllocation(own::Detail),"my_job_allocation",false,own::detail;
 OwnFees(own::Fees),"my_assignment_fees",false,own::fees;
 AllocationCases(own::Cases),"assignment_case_rows",false,own::cases;
 Titles(discovery::references::Titles),"assignment_job_titles",false,discovery::references::titles;
 JobSource(discovery::references::Source),"job_source_metadata",false,discovery::references::source;
 Block(Job),"job_building_block_reference",false,discovery::references::block;
 Recommendation(Empty),"recommended_jobs",false,discovery::references::recommended;
 Offers(Empty),"job_offers",false,discovery::references::offers;
 Confirmation(discovery::references::Confirmation),"assignment_confirmation",false,discovery::references::confirmation;
 Manage(lifecycle::Request),"manage_job_offer",true,lifecycle::manage;
 CloneRun(lifecycle::CopyRun),"duplicate_course_run",true,lifecycle::copy_run;
 Picker(picker::Request),"job_picker",false,picker::list;
 Navigation(Job),"job_related_navigation",false,picker::navigation;
 Dashboard(Empty),"job_dashboard",false,discovery::dashboard;
 Board(Empty),"job_board",false,discovery::board;
 BoardPage(discovery::BoardPage),"job_board_page",false,discovery::board_page;
 Detail(Job),"job_detail",false,discovery::detail;
 Search(discovery::Search),"job_discovery",false,discovery::search;
 Options(dispatch::Options),"job_dispatch_options",false,dispatch::options;
 Dispatch(dispatch::Save),"save_job_dispatch",true,dispatch::save;
 Lifecycle(Job),"job_lifecycle",false,dispatch::lifecycle;
 Briefing(Job),"job_briefing",false,briefing::read;
 SaveBriefing(briefing::Save),"save_job_briefing",true,briefing::save;
 Replacements(release::handover::Search),"job_replacement_candidates",false,release::handover::list;
 Replace(release::handover::Command),"replace_job_lecturer",true,release::handover::replace;
 Decide(release::decisions::Choice),"decide_company_lecturer",true,release::decisions::decide;
 ReleaseDecision(release::decisions::Target),"release_company_rejection",true,release::decisions::release;
 CompanyReviews(Empty),"company_invoice_reviews",false,release::decisions::reviews;
 ResolveDecision(release::decisions::Resolve),"resolve_company_invoice_rejection",true,release::decisions::resolve;
 Cases(release::appeals::Cases),"assignment_withdrawal_cases",false,release::appeals::cases;
 Appeals(release::appeals::Page),"assignment_removal_appeals",false,release::appeals::page;
 Appeal(release::appeals::Submit),"submit_assignment_removal_appeal",true,release::appeals::submit;
 AppealReview(release::appeals::Review),"review_assignment_removal_appeal",true,release::appeals::review;
 Disclosure(Empty),"assignment_customer_settings",false,release::appeals::settings;
 DisclosureSave(release::appeals::Setting),"save_assignment_customer_settings",true,release::appeals::save;
 Withdrawals(release::Page),"assignment_withdrawals",false,release::list;
 Cancel(release::Request),"cancel_job_assignment",true,release::cancel;
 Withdraw(release::Request),"request_assignment_withdrawal",true,release::withdraw;
 Review(release::Review),"review_assignment_withdrawal",true,release::review;
 Claim(allocate::Claim),"claim_job",true,allocate::claim;
 Allocate(allocate::Manual),"manual_assign_job",true,allocate::manual;
 Exception(allocate::Manual),"manual_assign_job_with_exception",true,allocate::exception;
 Plan(Job),"job_publication_plan",false,publish::read;
 Publish(publish::Action),"job_publication_action",true,publish::apply;
    Candidates(candidates::Search),"manual_assignment_candidates",false,candidates::manual;
    Audience(candidates::Search),"job_publication_candidates",false,candidates::audience;
 Views(Empty),"saved_job_views",false,views::list;
 SaveView(views::Save),"save_job_view",true,views::save;
 RemoveView(views::Remove),"remove_job_view",true,views::remove;
 Preferences(Empty),"own_lecturer_matching_preferences",false,matching::preferences;
 SavePreferences(matching::Change),"save_lecturer_matching_preferences",true,matching::change;
 Requirements(Job),"job_matching_requirements",false,matching::requirements;
 SaveRequirements(matching::Edit),"save_job_matching_requirements",true,matching::edit;
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

#[derive(Clone, Copy)]
enum Scope {
    Teacher,
    Manager,
    Either,
}
async fn authorize(db: &mut PgConnection, scope: Scope, write: bool) -> Result<()> {
    if write {
        crate::invoice_repository::row_dao::market_lock_profile()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let (teacher, manager): (bool, bool) = actor_dao::actor(db).await?.ok_or(DENIED)?;
    if !match scope {
        Scope::Teacher => teacher,
        Scope::Manager => manager,
        Scope::Either => teacher || manager,
    } {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) async fn course_rights(db: &mut PgConnection, key: &str) -> Result<(bool, bool, bool)> {
    let s = dispatch::scope(db, key).await?;
    let r = dispatch::rights::load(db, key, &s).await?;
    Ok((r.details, r.schedule, r.company))
}
pub(super) async fn course_revision(db: &mut PgConnection, key: &str) -> Result<Value> {
    Ok(creation::source(db, key).await?["source_revision"].take())
}
pub(super) async fn edit_linked(
    db: &mut PgConnection,
    job: &str,
    version: i32,
    req: &str,
    patch: Value,
    admin_override: bool,
) -> Result<()> {
    lifecycle::linked(db, job, version, req, patch, admin_override).await
}

// Block review and assignment participate in the caller's transaction so
// that the block receipt and the corresponding offer change commit together.
pub(super) async fn block_manual(db: &mut PgConnection, value: Value) -> Result<Value> {
    allocate::manual(db, serde_json::from_value(value).map_err(|_| BAD)?).await
}
pub(super) async fn block_lifecycle(db: &mut PgConnection, value: Value) -> Result<Value> {
    lifecycle::manage(db, serde_json::from_value(value).map_err(|_| BAD)?).await
}
