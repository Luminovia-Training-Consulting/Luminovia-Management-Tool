//! Shared commands for native forms and versioned catalogue JSON patches.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, period::utc};
use jiff::{Timestamp, tz::TimeZone};
use luminovia_domain::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
pub(crate) mod account;
pub(crate) mod archive;
pub(crate) mod classes;
mod taxonomy_dao;
pub use taxonomy_dao::{TaxonomyWrite, catalogue_topic_hooks, taxonomy_writes};
mod catalogue_activity_dao;
pub use catalogue_activity_dao::catalogue_hooks;
pub use catalogue_activity_dao::request_publication_signature;
pub use classes::class_activity_hooks;
pub(crate) mod company;
pub use company::company_activity_hooks;
pub(crate) mod controls;
pub(crate) mod courses;
pub(crate) mod creator;
pub use creator::creator_copy_hooks;
pub(crate) mod directory;
pub(crate) mod enquiries;
pub use enquiries::enquiry_hooks;
pub(super) use enquiries::intake_signatures;
pub(crate) mod grants;
pub(crate) mod knowledge;
pub(crate) mod library;
pub(crate) mod operational;
mod operations_dao;
mod placement;
pub(crate) mod premium;
pub use premium::{premium_create_hooks, premium_settings_hooks};
pub(crate) mod profile;
pub use profile::profile_activity_hooks;
pub(crate) mod qualifications;
pub(crate) mod ratings;
pub(crate) mod records;
pub(crate) mod requests;
pub use requests::{cancellation_hooks, cancellation_signature, submission_hooks};
pub(crate) mod settings;
pub(crate) mod table;
pub use catalogue_activity_dao::{import_receipt_signatures, role_signature};
mod note_dao;
mod profile_dao;
mod takeover_dao;
pub(crate) mod tokens;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 CATALOGUE_ROUTES,CatalogueRequest,custom;
 ImportRow(table::RowInput),"import_table_row",true,table::import,table::needs_fresh_snapshot;
 Personal(account::Empty),"ui_preferences",false,settings::personal;
 PatchPersonal(settings::Patch),"save_ui_preferences",true,settings::patch;
 Widgets(account::Empty),"dashboard_preferences",false,settings::widgets;
 SaveWidgets(settings::Edit),"save_dashboard_preferences",true,settings::save_widgets;
 ContactDisplay(account::Empty),"contact_visibility_preferences",false,settings::visibility;
 SaveVisibility(settings::Edit),"save_contact_visibility_preferences",true,settings::save_visibility;
 Takeover(controls::Target),"takeover_exemption",false,controls::exemption;
 SetTakeover(controls::Decision),"set_takeover_exemption",true,controls::change;
 ApiAccess(tokens::Target),"account_api_access",false,tokens::read;
 SetApiAccess(tokens::Grant),"set_account_api_access",true,tokens::grant;
 IssueToken(tokens::Issue),"issue_account_api_token",true,tokens::issue;
 RevokeToken(tokens::Revoke),"revoke_account_api_token",true,tokens::revoke;
 Knowledge(account::Empty),"knowledge_access",false,knowledge::access;
 Categories(knowledge::Kind),"knowledge_categories",false,knowledge::categories;
 SaveCategory(knowledge::Save),"save_knowledge_category",true,knowledge::save;
 Taxonomy(knowledge::Filter),"taxonomy_catalogue",false,knowledge::catalogue;
 SaveTopic(knowledge::Topic),"save_taxonomy_topic",true,knowledge::edit;
 ArchiveTopic(knowledge::Archive),"set_taxonomy_topic_archived",true,knowledge::archive;
 Qualify(knowledge::Qualify),"set_training_module_qualification",true,knowledge::qualify;
 GrantRoles(grants::Apply),"set_account_roles_checked",true,grants::apply;
 Activate(controls::Activation),"set_user_active",true,controls::activate;
 EnquiryContext(account::Empty),"enquiry_context",false,enquiries::options;
 EnquiryPage(enquiries::Page),"enquiry_inbox",false,enquiries::inbox;
 EnquiryDetail(enquiries::Key),"enquiry_detail",false,enquiries::detail;
 ManageEnquiry(enquiries::Command),"manage_enquiry",true,enquiries::manage;
 SaveContact(company::Contact),"save_organisation_contact",true,company::contact;
 OperationalPreset(operational::Save),"save_training_operational_preset",true,operational::save;
 DraftList(creator::Selector),"course_creator_drafts",false,creator::list;
 DraftCommand(creator::Command),"course_creator_draft_action",true,creator::command;
 TemplateBudget(creator::Template),"course_template_planning_budget",false,creator::budget;
 TemplateCopy(creator::Copy),"duplicate_course_template",true,creator::copy;
 ArchiveRuns(archive::Batch),"archive_course_runs",true,archive::execute;
 ClassOptions(placement::Key),"course_class_options",false,placement::options;
 SetClass(placement::Set),"set_course_class",true,placement::set;
 Feedback(ratings::Query),"class_feedback",false,ratings::read;
 Rate(ratings::Save),"save_job_class_rating",true,ratings::rate;
 ClassDirectory(Organisation),"company_class_directory",false,classes::directory;
 ClassSeries(Organisation),"course_series_classes",false,classes::series;
 ClassSave(classes::Save),"save_company_dispatch_class",true,classes::save;
 ClassContact(classes::Selection),"save_company_dispatch_settings",true,classes::contact;
 ClassComment(classes::Note),"add_company_class_note",true,classes::note;
 PremiumList(account::Empty),"company_premium_settings",false,classes::premium_list;
 Certificates(qualifications::Search),"own_qualification_certificates",false,qualifications::certificates;
 EvidenceHistory(qualifications::History),"qualification_history",false,qualifications::history;
 EvidenceRecord(qualifications::Key),"qualification_review",false,qualifications::review;
 SaveEvidence(qualifications::Save),"save_qualification_evidence",true,qualifications::save;
 Attest(qualifications::Decision),"attest_qualification",true,qualifications::attest;
 VerifyTopic(qualifications::Verify),"verify_lecturer_topic",true,qualifications::verify;
 Name(account::Name),"save_profile_display_name",true,account::name;
 GetAvatar(account::Person),"profile_avatar",false,account::avatar;
 SetAvatar(account::Version),"set_profile_avatar",true,account::set_avatar;
 Topics(account::Empty),"profile_topic_preferences",false,account::topics;
 SetTopics(account::Choice),"save_profile_topic_preferences",true,account::set_topics;
 Authenticator(account::Empty),"authenticator_settings_available",false,account::authenticator;
 RequestPublish(requests::Publish),"publish_client_request",true,requests::publish;
 RequestNew(requests::entry::Input),"create_client_request",true,requests::entry::create;
 RequestFull(requests::entry::Full),"create_client_request_with_brief",true,requests::entry::full;
 RequestRepeat(requests::entry::Repeat),"repeat_client_request",true,requests::entry::repeat;
 RequestBrief(requests::Key),"client_request_brief",false,requests::read;
 RequestHistory(requests::Page),"client_request_history",false,requests::history;
 RequestCancel(requests::Key),"cancel_client_request",true,requests::cancel;
 RequestSave(requests::Edit),"save_client_request_brief",true,requests::save;
VisibilityRun(courses::Visibility),"set_course_visibility",true,courses::visibility;
 Exam(courses::Exam),"set_course_exam_required",true,courses::exam;
Record(records::Target),"course_catalogue_json_read",false,records::read;
 Patch(records::Patch),"course_catalogue_json_apply",true,records::apply;
 Library(library::Query),"course_library",false,library::read;
 Directory(directory::Query),"organisation_directory",false,directory::read;
 SaveCompany(company::Save),"save_organisation",true,company::save;
 Visibility(Organisation),"organisation_assignment_customer_settings",false,company::settings;
 EditVisibility(company::Policy),"save_organisation_assignment_customer_settings",true,company::change;
 Licence(Organisation),"company_lms_activation",false,premium::read;
 Activation(premium::Activation),"set_company_lms_activation",true,premium::activation;
 Premium(premium::Toggle),"set_company_premium",true,premium::toggle;
 Profile(profile::Target),"managed_profile",false,profile::read;
 SetProfile(profile::Update),"save_managed_profile",true,profile::save;
 OwnExpertise(profile::OwnExpertise),"save_own_expertise",true,profile::save_own;
 Expertise(profile::Expertise),"set_lecturer_expertise",true,profile::change;
}
impl InvoiceRepository {
    pub async fn catalogue(
        &self,
        session: InvoiceSession,
        req: CatalogueRequest,
    ) -> Result<Vec<u8>> {
        if let Endpoint::Patch(patch) = req.0 {
            for attempt in 0..super::SERIALIZABLE_RETRY_ATTEMPTS {
                let mut tx = self
                    .request_transaction(
                        &session,
                        false,
                        "/rpc/course_catalogue_json_apply",
                        true,
                        false,
                    )
                    .await?;
                let outcome = match records::apply(&mut tx, patch.clone()).await {
                    Ok(data) => tx.commit().await.map(|_| data).map_err(ReadError::from),
                    Err(error) => {
                        tx.rollback().await?;
                        Err(error)
                    }
                };
                match outcome {
                    Err(error) if super::should_retry_conflict(error, attempt) => continue,
                    other => return serde_json::to_vec(&other?).map_err(|_| INVALID),
                }
            }
            return Err(STALE);
        }
        let (path, write, fresh) = req.route_meta();
        let mut tx = self
            .request_transaction(&session, false, path, write, fresh)
            .await?;
        let data = req.invoke(&mut tx).await?;
        tx.commit().await?;
        serde_json::to_vec(&data).map_err(|_| INVALID)
    }
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn flag(row: &PgRow, key: &str) -> Result<bool> {
    Ok(row.try_get(key)?)
}
fn text<'a>(row: &'a PgRow, key: &str) -> Result<&'a str> {
    Ok(row.try_get(key)?)
}
fn string<'a>(v: &'a Value, k: &str, max: usize) -> Result<&'a str> {
    let s = v[k].as_str().ok_or(BAD)?;
    if s.contains('\0') || s.chars().count() > max {
        return Err(BAD);
    }
    Ok(s)
}
async fn actor(
    db: &mut PgConnection,
    key: Option<&str>,
    write: bool,
    person: bool,
) -> Result<PgRow> {
    if write && person {
        crate::invoice_repository::context_dao::Lock::key("portal-user-activation")
            .acquire(&mut *db)
            .await?;
    }
    if write {
        crate::invoice_repository::row_dao::catalogue_lock_profile()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::catalogue_lock_roles()
            .drain(&mut *db)
            .await?;
    }
    local_context!(&mut *db, "catalogue_id" => key.unwrap_or_default()).await?;
    crate::invoice_repository::projection_dao::catalogue_actor()
        .row_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::CATALOGUE_LOCK_AUDIT
        .record(db, action, key, &details)
        .await?;
    Ok(())
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CatalogueOrganisationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Organisation {
    p_organisation_id: String,
}
pub(super) async fn context(db: &mut PgConnection, key: &str) -> Result<()> {
    local_context!(db, "catalogue_id" => key).await?;
    Ok(())
}
fn fields(value: &Value, allowed: &[&str]) -> Result<()> {
    if value
        .as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| !allowed.contains(&k.as_str()))
    {
        return Err(BAD);
    }
    Ok(())
}
fn optional_id(value: &Value, key: &str) -> Result<Option<String>> {
    match &value[key] {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) => id(s).map(Some),
        _ => Err(BAD),
    }
}
pub(super) async fn import_request(db: &mut PgConnection, args: Value) -> Result<Value> {
    requests::entry::create(db, serde_json::from_value(args).map_err(|_| BAD)?).await
}
