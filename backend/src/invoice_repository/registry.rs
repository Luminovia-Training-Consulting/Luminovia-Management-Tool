//! Single inventory for authenticated Rust POST methods, also consumed by
//! luminovia-maintenance --sync-storage-routes. Never route arbitrary RPC names.
use super::{InvoiceRepository, InvoiceSession, ReadError};
use std::{collections::HashMap, sync::OnceLock};

type Parse = fn(&str, &[u8]) -> Option<PortalRequest>;
struct Endpoint {
    parse: Parse,
    gateway: &'static str,
}
type Index = HashMap<&'static str, Endpoint>;

fn gate(module: &str, path: &str, write: bool) -> &'static str {
    match (module, path) {
        ("pwa", _) => "rustBootstrap",
        (_, "/rest/v1/rpc/course_xapi_statements") => "rustXapi",
        ("mail_settings", _) => "rustMailWriter",
        ("plan", _) => "rustPlans",
        ("deletion_review" | "handover", _) if write => "rustDeletion",
        ("chat_write" | "chat_history" | "discussions" | "archives" | "search", _) => {
            if write {
                "rustChatWrite"
            } else {
                "rustChatRead"
            }
        }
        _ if write => "rustPricing",
        _ => "rustFinance",
    }
}

macro_rules! modules {
 ($($module:ident,$paths:ident,$request:ident,$execute:ident);+ $(;)?)=>{
  pub enum PortalRequest{
   $($request(Box<super::$module::$request>)),+
  }
  impl PortalRequest{
   fn index()->&'static Index{
    static INDEX:OnceLock<Index>=OnceLock::new();
    INDEX.get_or_init(||{
     let mut index=Index::new();
     $(for &path in super::$module::$paths{
       let parse:Parse=|path,bytes|super::$module::$request::parse(path,bytes).map(Box::new).map(PortalRequest::$request);
       let gateway=gate(stringify!($module),path,super::$module::$request::requires_write(path));
       assert!(index.insert(path,Endpoint{parse,gateway}).is_none(),"duplicate portal method {path}");
     })+
     index
    })
   }
   pub fn paths()->impl Iterator<Item=&'static &'static str>{Self::index().keys()}
   pub(super) fn gateway(path:&str)->Option<&'static str>{Self::index().get(path).map(|e|e.gateway)}
   pub fn contains(path:&str)->bool{Self::index().contains_key(path)}
   pub fn parse(path:&str,body:&[u8])->Option<Self>{
    (Self::index().get(path)?.parse)(path,body)
   }
   pub async fn execute(self,reader:&InvoiceRepository,session:InvoiceSession)->Result<Vec<u8>,ReadError>{
    super::chat::scoped(reader,async move {match self{$(Self::$request(args)=>reader.$execute(session,*args).await),+}}).await
   }
  }
 }
}
modules! {
    deletion_index, DELETION_INDEX_ROUTES,DeletionIndexRequest,deletion_index;
    learning_scan, LEARNING_SCAN_ROUTES,LearningScanRequest,learning_scan;
    edge_users, EDGE_USERS_ROUTES,EdgeUsersRequest,edge_users;
    deletion_review, DELETION_REVIEW_ROUTES, DeletionReviewRequest,deletion_review;
    handover,HANDOVER_ROUTES,HandoverRequest,handover;
    mail_settings, MAIL_SETTINGS_ROUTES,MailSettingsRequest,mail_settings;
    pwa, PWA_ROUTES,PwaRequest,pwa;
    package_upload, PACKAGE_UPLOAD_ROUTES,PackageUploadRequest,package_upload;
    academy_upload, ACADEMY_UPLOAD_ROUTES,AcademyUploadRequest,academy_upload;
    billing_upload, BILLING_UPLOAD_ROUTES,BillingUploadRequest,billing_upload;
    reservations, RESERVATIONS_ROUTES,ReservationsRequest,reservations;
    invitations_admin, INVITATIONS_ADMIN_ROUTES,InvitationsAdminRequest,invitations_admin;
    launches, LAUNCHES_ROUTES,LaunchesRequest,launches;
    staff_accounts, STAFF_ACCOUNTS_ROUTES,StaffAccountsRequest,staff_accounts;
    access_files, ACCESS_FILES_ROUTES,AccessFilesRequest,access_files;
    plan, PLAN_ROUTES,PlanRequest,plan;
    staff_api, STAFF_API_ROUTES,StaffApiRequest,staff_api;
    submission, SUBMISSION_ROUTES,SubmissionRequest,submission;
    workflow, WORKFLOW_ROUTES,WorkflowRequest,workflow;
    wiki, WIKI_ROUTES,WikiRequest,wiki;
    targets, TARGETS_ROUTES,TargetsRequest,targets;
    branding, BRANDING_ROUTES,BrandingRequest,branding;
    archives, ARCHIVES_ROUTES,ArchivesRequest,archives;
    discussions, DISCUSSIONS_ROUTES,DiscussionsRequest,discussions;
    chat_write, CHAT_WRITE_ROUTES,ChatWriteRequest,chat_write;
    chat_history, CHAT_HISTORY_ROUTES,ChatHistoryRequest,chat_history;
    search, SEARCH_ROUTES,SearchRequest,search;
    packages, PACKAGES_ROUTES,PackagesRequest,packages;
    claims, CLAIMS_ROUTES,ClaimsRequest,claims;
    comments, COMMENTS_ROUTES,CommentsRequest,comments;
    portal, PORTAL_ROUTES,PortalAccessRequest,portal;
    profiles, PROFILES_ROUTES,ProfilesRequest,profiles;
    course_series, COURSE_SERIES_ROUTES,CourseSeriesRequest,course_series;
    import_orders, IMPORT_ORDERS_ROUTES,ImportOrdersRequest,import_orders;
    organisations, ORGANISATIONS_ROUTES,OrganisationsRequest,organisations;
    oversight, OVERSIGHT_ROUTES,OversightRequest,oversight;
    files_admin, FILES_ADMIN_ROUTES,FilesAdminRequest,files_admin;
    people, PEOPLE_ROUTES,PeopleRequest,people;
    workspace, WORKSPACE_ROUTES,WorkspaceRequest,workspace;
    academy_profile, ACADEMY_PROFILE_ROUTES,AcademyProfileRequest,academy_profile;
    lti, LTI_ROUTES,LtiRequest,lti;
    integrations, INTEGRATIONS_ROUTES,IntegrationsRequest,integrations;
    assessments, ASSESSMENTS_ROUTES,AssessmentsRequest,assessments;
    enrolments, ENROLMENTS_ROUTES,EnrolmentsRequest,enrolments;
    exams, EXAMS_ROUTES,ExamsRequest,exams;
    coursework, COURSEWORK_ROUTES,CourseworkRequest,coursework;
    planner_blocks, PLANNER_BLOCKS_ROUTES,PlannerBlocksRequest,planner_blocks;
    grading, GRADING_ROUTES,GradingRequest,grading;
    progress, PROGRESS_ROUTES,ProgressRequest,progress;
    materials, MATERIALS_ROUTES,MaterialsRequest,materials;
    readiness, READINESS_ROUTES,ReadinessRequest,readiness;
    learning_files, LEARNING_FILES_ROUTES,LearningFilesRequest,learning_files;
    attendance, ATTENDANCE_ROUTES,AttendanceRequest,attendance;
    topics, TOPICS_ROUTES,TopicsRequest,topics;
    academy, ACADEMY_ROUTES,AcademyRequest,academy;
    pathways, PATHWAYS_ROUTES,PathwaysRequest,pathways;
    assistance, ASSISTANCE_ROUTES,AssistanceRequest,assistance;
    forum, FORUM_ROUTES,ForumRequest,forum;
    participants, PARTICIPANTS_ROUTES,ParticipantsRequest,participants;
    messaging, MESSAGING_ROUTES,MessagingRequest,messaging;
    jobs, JOB_ROUTES, JobRequest, jobs;
    preferences, PERSONAL_ROUTES, PersonalRequest, personal;
    catalogue, CATALOGUE_ROUTES, CatalogueRequest, catalogue;
    accounting, ACCOUNTING_ROUTES, AccountingRequest, accounting;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registered_portal_route_resolves_a_gateway_without_panicking() {
        let count = PortalRequest::paths().count();
        assert!(count > 0);
        for path in PortalRequest::paths() {
            assert!(PortalRequest::gateway(path).is_some(), "{path}");
        }
    }
}
