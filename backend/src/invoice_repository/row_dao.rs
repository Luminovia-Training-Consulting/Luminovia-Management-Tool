//! Closed single-column projections. Each function fixes the relation,
//! column, predicate, lock mode and ordering together. Only UUID values
//! enter from callers. Multi-row locks can drain rows without collecting them.
use super::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Order, Query, SelectStatement};
use sqlx::{
    Error, PgConnection,
    postgres::{PgQueryResult, PgRow},
};

pub(super) struct Rows(SelectStatement);
impl Rows {
    pub(super) async fn optional(self, db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_optional(db).await
    }
    pub(super) async fn required(self, db: &mut PgConnection) -> Result<PgRow, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_one(db).await
    }
    pub(super) async fn all(self, db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_all(db).await
    }
    pub(super) async fn drain(self, db: &mut PgConnection) -> Result<PgQueryResult, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).execute(db).await
    }
}

fn projection(
    table: &'static str,
    column: Expr,
    filter: Option<Expr>,
    order: Option<&'static str>,
    lock: Option<LockType>,
) -> Rows {
    let mut select = Query::select();
    select
        .expr(column)
        .from(("private", table))
        .and_where_option(filter);
    if let Some(field) = order {
        select.order_by(field, Order::Asc);
    }
    if let Some(mode) = lock {
        select.lock(mode);
    }
    Rows(select)
}

// Declare the permitted projections in one place. A keyed view cannot
// accidentally be read without its predicate.
macro_rules! sources {
 ($( $name:ident $(($id:ident))? => $table:ident.$column:tt $(where $key:ident = ($value:expr))? $(order $field:ident)? $(lock $mode:ident)?; )*) => {$(
 pub(super) fn $name($($id: &str)?)->Rows{
 projection(stringify!($table), sources!(@column $column),
 sources!(@option $(Expr::col(stringify!($key)).eq($value))?),
 sources!(@option $(stringify!($field))?),
 sources!(@option $(LockType::$mode)?))
 }
 )*};
 (@column 1)=>{Expr::val(1_i32)};
 (@column $col:ident)=>{Expr::col(stringify!($col))};
 (@option $value:expr)=>{Some($value)};
 (@option)=>{None};
}

sources! {
    ciw_scope => ciw_scope.id;
    allocate_jobs => allocate_jobs.id lock Update;
    allocate_profile => allocate_profile.id lock Share;
    allocation_history(id) => allocation_history.id where idempotency_key = (uuid(id));
    amend_claims => amend_claims.id lock Share;
    amend_company => amend_company.id lock Share;
    amend_profile => amend_profile.id lock Share;
    api_access_write_target => api_access_write_target.id lock NoKeyUpdate;
    archives_entries(id) => archives_entries.position where archive_id = (uuid(id));
    archives_lock_actor => archives_lock_actor.id lock Share;
    archives_lock_room => archives_lock_room.id lock Share;
    archives_lock_member => archives_lock_member.user_id lock Share;
    branding_edit_installation => branding_edit_installation.installation_id lock Share;
    branding_edit_actor => branding_edit_actor.id lock Share;
    branding_edit_roles => branding_edit_roles.role order role lock Share;
    commission_writer => commission_writer.allowed;
    pricing_writer => pricing_writer.allowed;
    pricing_admin => pricing_admin.allowed;
    archives_lock_role => archives_lock_role.user_id order role lock Share;
    assess_bank_head(id) => assess_bank_head.id where id = (uuid(id)) lock Update;
    assess_exam_file(id) => assess_exam_file.id where id = (uuid(id)) lock Share;
    assess_lock_account => assess_lock_account.id lock Share;
    assess_lock_claims => assess_lock_claims.id order id lock Share;
    assess_lock_company => assess_lock_company.id lock Share;
    assess_lock_enrolled => assess_lock_enrolled.user_id lock Share;
    assess_lock_installation => assess_lock_installation.singleton lock Share;
    assess_lock_jobs => assess_lock_jobs.id order id lock Share;
    assess_lock_learners => assess_lock_learners.user_id lock Share;
    assess_lock_platform => assess_lock_platform.enabled lock Share;
    assess_lock_premium => assess_lock_premium.organisation_id lock Share;
    assess_lock_profile => assess_lock_profile.id lock Share;
    assess_lock_roles => assess_lock_roles.user_id order role lock Share;
    assess_lock_run => assess_lock_run.id lock NoKeyUpdate;
    assess_text_member(id) => assess_text_member.user_id where user_id = (uuid(id)) lock Share;
    assess_text_participant(id) => assess_text_participant.user_id where user_id = (uuid(id)) lock Share;
    assess_text_subjects(id) => assess_text_subjects.id where id = (uuid(id)) lock Share;
    assist_ack_current(id) => assist_ack_current.published_revision_id where published_revision_id = (uuid(id)) lock Share;
    assist_lock_account => assist_lock_account.id lock Share;
    assist_lock_roles => assist_lock_roles.role order role lock Share;
    assist_tickets(id) => assist_tickets.id where id = (uuid(id));
    assist_write_staff(id) => assist_write_staff.id where id = (uuid(id));
    att_completions => att_completions.user_id;
    att_lesson_actor => att_lesson_actor.id;
    att_lock_platform => att_lock_platform.singleton lock Share;
    att_lock_roles => att_lock_roles.role order role lock Share;
    att_ready_run => att_ready_run.id lock Share;
    att_sign_claim => att_sign_claim.id lock Update;
    att_sign_session => att_sign_session.id lock Update;
    att_write_client => att_write_client.user_id lock Share;
    att_write_enrolment => att_write_enrolment.user_id lock Share;
    att_write_install => att_write_install.singleton lock Share;
    att_write_membership => att_write_membership.user_id lock Share;
    att_write_org => att_write_org.id lock Share;
    att_write_profile => att_write_profile.id lock Share;
    att_write_role => att_write_role.user_id lock Share;
    att_write_run => att_write_run.id lock NoKeyUpdate;
    att_write_session => att_write_session.id lock Share;
    authoring_company => authoring_company.id lock Share;
    billing_upload_invoice => billing_upload_invoice.id;
    billing_worker_authorized(id) => billing_worker_authorized.document_id where owner_id = (uuid(id));
    billing_worker_lease(id) => billing_worker_lease.id where id = (uuid(id)) lock Share;
    block_companies(id) => block_companies.id where id = (uuid(id));
    block_load_company(id) => block_load_company.id where id = (uuid(id)) lock Share;
    block_respond_job(id) => block_respond_job.id where id = (uuid(id)) lock Update;
    calendar_classes(id) => calendar_classes.id where id = (uuid(id)) lock KeyShare;
    calendar_company => calendar_company.id lock Share;
    calendar_contacts(id) => calendar_contacts.id where id = (uuid(id)) lock Share;
    calendar_lock_runs(id) => calendar_lock_runs.id where id = (uuid(id)) lock Share;
    calendar_membership => calendar_membership.user_id lock Share;
    calendar_platform => calendar_platform.enabled lock Share;
    calendar_profile => calendar_profile.id lock Share;
    calendar_roles => calendar_roles.role order role lock Share;
    calendar_templates(id) => calendar_templates.id where id = (uuid(id)) lock Share;
    catalogue_course_offers => catalogue_course_offers.id order id lock Update;
    catalogue_course_runs => catalogue_course_runs.id lock Update;
    catalogue_course_templates => catalogue_course_templates.id lock Update;
    catalogue_dependencies => catalogue_dependencies.id;
    catalogue_edit_profiles => catalogue_edit_profiles.id lock NoKeyUpdate;
    catalogue_edit_topics(id) => catalogue_edit_topics.id where id = (uuid(id)) lock Share;
    catalogue_lms_company => catalogue_lms_company.id lock Update;
    catalogue_lms_membership => catalogue_lms_membership.organisation_id lock Share;
    catalogue_lms_platform => catalogue_lms_platform.enabled lock Share;
    catalogue_lock_profile => catalogue_lock_profile.id lock Share;
    catalogue_lock_roles => catalogue_lock_roles.role order role lock Share;
    catalogue_org_company_on_id_share => catalogue_org_company.id lock Share;
    catalogue_org_company_on_id_update => catalogue_org_company.id lock Update;
    chat_write_lock_members => chat_write_lock_members.user_id order user_id lock Share;
    chat_write_lock_parent => chat_write_lock_parent.id lock Share;
    chat_write_lock_profiles => chat_write_lock_profiles.id order id lock Share;
    chat_write_lock_room => chat_write_lock_room.id lock Share;
    ciw_enrol => ciw_enrol.course_run_id;
    class_directory(id) => class_directory.id where id = (uuid(id));
    class_vote_claim(id) => class_vote_claim.id where id = (uuid(id)) lock Share;
    class_vote_slots(id) => class_vote_slots.id where claim_id = (uuid(id)) order id lock Share;
    class_write_contacts(id) => class_write_contacts.id where id = (uuid(id)) lock Share;
    comment_teaching_staff => comment_teaching_staff.id where lecturer_id = (Func::cust("auth.uid"));
    comment_teaching_write_actor => comment_teaching_write_actor.id lock Share;
    consent_profiles => consent_profiles.id order id lock Share;
    correct_readiness => correct_readiness.course_run_id;
    correct_topics => correct_topics.topic_id order topic_id lock Share;
    create_job_drafts(id) => create_job_drafts.id where course_run_id = (uuid(id));
    create_job_links(id) => create_job_links.job_id where client_id = (uuid(id));
    create_job_requests(id) => create_job_requests.id where client_id = (uuid(id));
    create_job_templates(id) => create_job_templates.id where id = (uuid(id)) lock Share;
    creator_actor => creator_actor.id;
    creator_copy_templates(id) => creator_copy_templates.id where id = (uuid(id)) lock Share;
    creator_edit_companies(id) => creator_edit_companies.id where id = (uuid(id)) lock Share;
    creator_edit_members(id) => creator_edit_members.user_id where organisation_id = (uuid(id)) lock Share;
    cw_lock_claims => cw_lock_claims.id order id lock Share;
    cw_lock_client => cw_lock_client.organisation_id lock Share;
    cw_lock_roles => cw_lock_roles.role order role lock Share;
    cw_peer_assignment(id) => cw_peer_assignment.id where id = (uuid(id)) lock Share;
    cw_peer_attachment(id) => cw_peer_attachment.id where id = (uuid(id));
    decision_write_profiles => decision_write_profiles.id lock Share;
    decision_write_reviews => decision_write_reviews.claim_id;
    deletion_operations(id) => deletion_operations.id where plan_id = (uuid(id));
    discussion_enrolment => discussion_enrolment.user_id lock Share;
    discussion_learner => discussion_learner.user_id lock Share;
    dispatch_companies(id) => dispatch_companies.id where id = (uuid(id));
    dispatch_write_details(id) => dispatch_write_details.job_id where job_id = (uuid(id)) lock Update;
    edit_budget(id) => edit_budget.template_id where template_id = (uuid(id)) lock Update;
    editor_companies(id) => editor_companies.id where id = (uuid(id));
    enrol_lock_company => enrol_lock_company.id lock Share;
    enrol_lock_course => enrol_lock_course.id lock Update;
    enrol_lock_member => enrol_lock_member.user_id lock Share;
    enrol_lock_profile_on_id_key_share => enrol_lock_profile.id lock KeyShare;
    enrol_lock_profile_on_id_share => enrol_lock_profile.id lock Share;
    enrol_publish_company => enrol_publish_company.id lock Share;
    enrol_publish_course => enrol_publish_course.id lock NoKeyUpdate;
    enrol_publish_settings => enrol_publish_settings.organisation_id lock Share;
    evidence_write_actor => evidence_write_actor.id lock Share;
    exam_lock_company => exam_lock_company.id lock Share;
    exam_lock_course => exam_lock_course.id lock NoKeyUpdate;
    exam_lock_installation => exam_lock_installation.singleton lock Share;
    exam_lock_membership => exam_lock_membership.organisation_id lock Share;
    exam_lock_premium => exam_lock_premium.organisation_id lock Share;
    exam_lock_profile => exam_lock_profile.id lock Share;
    exam_lock_roles => exam_lock_roles.role order role lock Share;
    favourite_actor => favourite_actor.id;
    filing_clients => filing_clients.organisation_id lock Share;
    filing_owned => filing_owned.id lock Update;
    filing_protected => filing_protected.id;
    forum_lock_profile => forum_lock_profile.id lock Share;
    forum_lock_roles => forum_lock_roles.role order role lock Share;
    forum_visible(id) => forum_visible.id where id = (uuid(id));
    grading_subject => grading_subject.user_id;
    grading_write_enrolment => grading_write_enrolment.user_id lock Share;
    grant_edit_companies(id) => grant_edit_companies.id where id = (uuid(id)) lock Share;
    grant_edit_memberships(id) => grant_edit_memberships.user_id where organisation_id = (uuid(id)) lock Update;
    grant_place_options(id) => grant_place_options.id where id = (uuid(id)) lock KeyShare;
    handoff_write_claims(id) => handoff_write_claims.id where id = (uuid(id)) lock Update;
    handoff_write_jobs(id) => handoff_write_jobs.id where id = (uuid(id)) lock Update;
    handover_contract_access => handover_contract_access.id;
    history_write_pin => history_write_pin.message_id;
    identity_class(id) => identity_class.id where id = (uuid(id)) lock KeyShare;
    identity_course(id) => identity_course.id where organisation_id = (uuid(id)) lock Share;
    identity_org => identity_org.id lock Share;
    identity_password_gate(id) => identity_password_gate.user_id where user_id = (uuid(id));
    identity_pin => identity_pin.installation_id lock Share;
    identity_profile(id) => identity_profile.id where id = (uuid(id)) lock Update;
    identity_setup => identity_setup.pending;
    identity_users(id) => identity_users.id where id = (uuid(id));
    intake_staff(id) => intake_staff.id where id = (uuid(id));
    intake_write_clients(id) => intake_write_clients.id where id = (uuid(id)) lock Share;
    intake_write_courses => intake_write_courses.id lock Update;
    intake_write_jobs => intake_write_jobs.id order id lock Share;
    intake_write_templates(id) => intake_write_templates.id where id = (uuid(id)) lock Share;
    integration_lock_academy => integration_lock_academy.singleton lock Share;
    integration_lock_actor => integration_lock_actor.id lock Share;
    integration_lock_company => integration_lock_company.id lock Update;
    integration_lock_roles => integration_lock_roles.role order role lock Share;
    integration_subscribe_key => integration_subscribe_key.id lock Update;
    invite_academy_pin => invite_academy_pin.installation_id lock Share;
    invite_lock_actor => invite_lock_actor.id lock Share;
    invite_lock_class(id) => invite_lock_class.id where id = (uuid(id)) lock KeyShare;
    invite_lock_company => invite_lock_company.id lock Share;
    invite_lock_platform => invite_lock_platform.enabled lock Share;
    invite_lock_premium => invite_lock_premium.organisation_id lock Share;
    invite_lock_roles => invite_lock_roles.role order role lock Share;
    launch_lock_client => launch_lock_client.organisation_id lock Share;
    launch_lock_roles => launch_lock_roles.role order role lock Share;
    learning_file_withdraw_standard(id) => learning_file_withdraw_standard.id where id = (uuid(id));
    learning_worker_document => learning_worker_document.id lock Share;
    learning_worker_lease_on_id_update => learning_worker_lease.id lock Update;
    learning_worker_lease_on_id => learning_worker_lease.id;
    lifecycle_claims(id) => lifecycle_claims.id where job_id = (uuid(id));
    lifecycle_course_slots(id) => lifecycle_course_slots.id where course_run_id = (uuid(id)) order id lock Update;
    lifecycle_runs(id) => lifecycle_runs.id where id = (uuid(id)) lock Update;
    lw_identity => lw_identity.1 lock Share;
    lw_links(id) => lw_links.id where id = (uuid(id)) lock Share;
    lw_roles => lw_roles.role order role lock Share;
    mail_admin_installation => mail_admin_installation.singleton lock Share;
    mail_admin_profile => mail_admin_profile.id lock Share;
    mail_admin_roles => mail_admin_roles.role order role lock Share;
    market_lock_profile => market_lock_profile.id lock Share;
    material_lock_claims => material_lock_claims.id order id lock Share;
    material_lock_clients => material_lock_clients.organisation_id order organisation_id lock Share;
    material_lock_runs => material_lock_runs.id order id lock NoKeyUpdate;
    materials_lock_account => materials_lock_account.id lock Share;
    materials_lock_claims => materials_lock_claims.id order id lock Share;
    materials_lock_client => materials_lock_client.user_id lock Share;
    materials_lock_company => materials_lock_company.id lock Share;
    materials_lock_installation => materials_lock_installation.singleton lock Share;
    materials_lock_learner => materials_lock_learner.user_id lock Share;
    materials_lock_platform => materials_lock_platform.enabled lock Share;
    materials_lock_premium => materials_lock_premium.organisation_id lock Share;
    materials_lock_profile => materials_lock_profile.id lock Share;
    materials_lock_roles => materials_lock_roles.user_id order role lock Share;
    materials_lock_run => materials_lock_run.id lock NoKeyUpdate;
    messaging_write_archives(id) => messaging_write_archives.room_id where room_id = (uuid(id)) lock Update;
    messaging_write_manager => messaging_write_manager.id lock Share;
    messaging_write_markers(id) => messaging_write_markers.room_id where room_id = (uuid(id)) lock Update;
    messaging_write_profile => messaging_write_profile.id lock Share;
    messaging_write_retention(id) => messaging_write_retention.id where id = (uuid(id)) lock Update;
    notice_write_identity => notice_write_identity.singleton lock Share;
    operational_contacts(id) => operational_contacts.id where id = (uuid(id)) lock Share;
    order_import_scope => order_import_scope.actor;
    organisation_retained_company => organisation_retained_company.premium_enabled;
    package_academy_companies(id) => package_academy_companies.id where id = (uuid(id)) lock Share;
    package_academy_enrolled => package_academy_enrolled.user_id lock Share;
    package_academy_installation => package_academy_installation.singleton lock Share;
    package_academy_members => package_academy_members.user_id lock Share;
    package_academy_profile => package_academy_profile.id lock Share;
    package_academy_roles => package_academy_roles.role order role lock Share;
    package_wiki_companies(id) => package_wiki_companies.id where id = (uuid(id)) lock Share;
    package_wiki_members(id) => package_wiki_members.organisation_id where organisation_id = (uuid(id)) lock Share;
    package_wiki_profile => package_wiki_profile.id lock Share;
    package_wiki_roles => package_wiki_roles.user_id lock Share;
    participant_assign_runs => participant_assign_runs.id order id lock Update;
    participant_class_options(id) => participant_class_options.id where id = (uuid(id)) lock KeyShare;
    participant_internal => participant_internal.org;
    participant_learner => participant_learner.1;
    participant_lock_client => participant_lock_client.organisation_id lock Share;
    participant_lock_people_on_id_sorted_no_key_update => participant_lock_people.id order id lock NoKeyUpdate;
    participant_lock_people_on_id_sorted_share => participant_lock_people.id order id lock Share;
    participant_target => participant_target.id;
    path_enrol_org => path_enrol_org.id lock Share;
    path_enrol_placement => path_enrol_placement.user_id lock Share;
    path_enrol_profile => path_enrol_profile.id order id lock Share;
    path_enrol_program => path_enrol_program.id lock Share;
    path_enrol_receipts => path_enrol_receipts.run_id order run_id lock Share;
    path_enrol_run => path_enrol_run.id lock Update;
    path_lock_client => path_lock_client.organisation_id lock Share;
    path_lock_identity => path_lock_identity.singleton lock Share;
    path_lock_org => path_lock_org.id lock Share;
    path_lock_placement => path_lock_placement.user_id lock Share;
    path_lock_platform => path_lock_platform.singleton lock Share;
    path_lock_profile_on_id_by_id_actor_share => path_lock_profile.id where id = (Func::cust("auth.uid")) lock Share;
    path_lock_profile_on_id_sorted_share => path_lock_profile.id order id lock Share;
    path_lock_role => path_lock_role.user_id where user_id = (Func::cust("auth.uid")) order role lock Share;
    path_skill_claims => path_skill_claims.id lock Share;
    path_skill_course => path_skill_course.id lock NoKeyUpdate;
    path_skill_enrol => path_skill_enrol.user_id lock Share;
    path_skill_org => path_skill_org.id lock Share;
    path_skill_placement => path_skill_placement.user_id lock Share;
    path_skill_premium => path_skill_premium.organisation_id lock Share;
    path_skill_profile => path_skill_profile.id lock Share;
    path_skill_role => path_skill_role.user_id lock Share;
    path_write_member => path_write_member.user_id lock Share;
    path_write_program_on_id_by_organisation_id_update(id) => path_write_program.id where organisation_id = (uuid(id)) lock Update;
    path_write_program_on_id_update => path_write_program.id lock Update;
    paths_members(id) => paths_members.user_id where user_id = (uuid(id));
    paths_person => paths_person.id;
    paths_subject => paths_subject.person;
    people_company => people_company.id;
    placement_lock_actor => placement_lock_actor.id lock Share;
    placement_lock_course => placement_lock_course.id lock NoKeyUpdate;
    placement_lock_roles => placement_lock_roles.role order role lock Share;
    placement_pin => placement_pin.id lock Share;
    placement_visible(id) => placement_visible.id where id = (uuid(id));
    placement_write_classes(id) => placement_write_classes.id where id = (uuid(id)) lock Share;
    placement_write_member => placement_write_member.organisation_id lock Share;
    placement_write_platform => placement_write_platform.enabled lock Share;
    placement_write_roles => placement_write_roles.role order role lock Share;
    plan_batch_roles => plan_batch_roles.role lock Share;
    plan_cat_account => plan_cat_account.id lock Share;
    plan_cat_actor => plan_cat_actor.actor;
    plan_cat_busy => plan_cat_busy.course_run_id;
    plan_cat_company => plan_cat_company.id lock Share;
    plan_cat_exempt => plan_cat_exempt.lecturer_id;
    plan_cat_roles => plan_cat_roles.user_id order role lock Share;
    plan_learning_scope => plan_learning_scope.id;
    plan_ops_company_lock(id) => plan_ops_company_lock.id where id = (uuid(id)) lock Update;
    plan_ops_course_lock(id) => plan_ops_course_lock.id where id = (uuid(id)) lock NoKeyUpdate;
    plan_preferences_roles => plan_preferences_roles.role order role lock Share;
    plan_tool_lock_claims => plan_tool_lock_claims.id order id lock Share;
    plan_tool_lock_company => plan_tool_lock_company.id lock Share;
    plan_tool_lock_platform => plan_tool_lock_platform.singleton lock Share;
    plan_tool_lock_premium => plan_tool_lock_premium.organisation_id lock Share;
    plan_tool_lock_profile => plan_tool_lock_profile.id lock Share;
    plan_tool_lock_roles => plan_tool_lock_roles.role order role lock Share;
    plan_tool_lock_run_on_id_no_key_update => plan_tool_lock_run.id lock NoKeyUpdate;
    plan_tool_lock_run_on_id_share => plan_tool_lock_run.id lock Share;
    plan_tool_scope => plan_tool_scope.id;
    portal_installation(id) => portal_installation.installation_id where installation_id = (uuid(id));
    profile_people(id) => profile_people.id where id = (uuid(id));
    profiles_target => profiles_target.id;
    progress_assignments(id) => progress_assignments.id where id = (uuid(id));
    progress_lock_actor => progress_lock_actor.id lock Share;
    progress_lock_auth => progress_lock_auth.id lock Share;
    progress_lock_client => progress_lock_client.user_id lock Share;
    progress_lock_company => progress_lock_company.id lock Share;
    progress_lock_install => progress_lock_install.singleton lock Share;
    progress_lock_platform => progress_lock_platform.singleton lock Share;
    progress_lock_premium => progress_lock_premium.organisation_id lock Share;
    progress_lock_roles => progress_lock_roles.role order role lock Share;
    progress_lock_run => progress_lock_run.id lock NoKeyUpdate;
    progress_set_member => progress_set_member.user_id lock Share;
    reader_lms_clients(id) => reader_lms_clients.organisation_id where organisation_id = (uuid(id));
    receivable_claims => receivable_claims.id order id lock Update;
    receivable_company => receivable_company.id lock Share;
    receivable_jobs => receivable_jobs.id order id lock Update;
    register_customer(id) => register_customer.id where id = (uuid(id));
    register_write_account => register_write_account.id lock Share;
    relay_installation => relay_installation.singleton lock Share;
    relay_profile => relay_profile.id lock Share;
    relay_roles => relay_roles.role order role lock Share;
    release_target_on_id_by_job_id(id) => release_target.id where job_id = (uuid(id));
    release_target_on_id => release_target.id;
    release_write_rooms => release_write_rooms.id order id lock Update;
    release_write_runs => release_write_runs.id lock Update;
    removal_dependent_target(id) => removal_dependent_target.target_id where target_id = (uuid(id));
    replan_claims => replan_claims.id order id lock Update;
    replan_courses => replan_courses.id order id lock Update;
    replan_jobs => replan_jobs.id order id lock Update;
    replan_offers => replan_offers.id order id lock Update;
    replan_runs => replan_runs.id lock Update;
    request_selection(id) => request_selection.id where organisation_id = (uuid(id));
    request_write_companies(id) => request_write_companies.id where id = (uuid(id)) lock Share;
    request_write_requests(id) => request_write_requests.id where id = (uuid(id)) lock Update;
    reservation_course_message_replacement => reservation_course_message_replacement.1;
    reservation_write_roles => reservation_write_roles.role order role lock Share;
    roster_jobs(id) => roster_jobs.id where id = (uuid(id));
    scan_company => scan_company.organisation_id;
    settings_profile => settings_profile.id lock Update;
    sick_course => sick_course.id lock NoKeyUpdate;
    skill_write_profiles_on_id_by_id_share(id) => skill_write_profiles.id where id = (uuid(id)) lock Share;
    skill_write_profiles_on_id_by_id_actor_share => skill_write_profiles.id where id = (Func::cust("auth.uid")) lock Share;
    staff_mail_installation => staff_mail_installation.singleton lock Share;
    staff_mail_profile => staff_mail_profile.id lock Share;
    staff_mail_roles => staff_mail_roles.role order role lock Share;
    staff_time_items => staff_time_items.id;
    timed_lock_client => timed_lock_client.user_id lock Share;
    timed_lock_roles => timed_lock_roles.role order role lock Share;
    timed_schedule_evidence => timed_schedule_evidence.id;
    topics_existing(id) => topics_existing.id where course_run_id = (uuid(id));
    topics_write_company => topics_write_company.id lock Share;
    topics_write_offered(id) => topics_write_offered.id where id = (uuid(id)) lock Update;
    topics_write_people => topics_write_people.id order id lock Share;
    topics_write_platform => topics_write_platform.enabled lock Share;
    topics_write_premium => topics_write_premium.organisation_id lock Share;
    topics_write_runs => topics_write_runs.id lock NoKeyUpdate;
    upload_lock_client => upload_lock_client.user_id lock Share;
    upload_lock_roles => upload_lock_roles.user_id order role lock Share;
    wiki_author_category(id) => wiki_author_category.id where id = (uuid(id)) lock Share;
    wiki_edit_document => wiki_edit_document.id lock Update;
    wiki_edit_versions => wiki_edit_versions.id lock Share;
    work_clients(id) => work_clients.id where id = (uuid(id));
    ws_contact_facts(id) => ws_contact_facts.id where id = (uuid(id));
    ws_edit_quiz => ws_edit_quiz.version lock Share;
    ws_lock_claims => ws_lock_claims.id order id lock Share;
    ws_lock_company => ws_lock_company.id lock Share;
    ws_lock_membership => ws_lock_membership.organisation_id lock Share;
    ws_lock_roles => ws_lock_roles.role order role lock Share;
    ws_lock_run => ws_lock_run.id lock NoKeyUpdate;
    ciw_access => ciw_access.course;
    ciw_company => ciw_company.id lock Share;
    ciw_membership => ciw_membership.user_id lock Share;
    ciw_platform => ciw_platform.singleton lock Share;
    ciw_premium => ciw_premium.organisation_id lock Share;
    ciw_profile => ciw_profile.id lock Share;
    ciw_role => ciw_role.user_id lock Share;
    ciw_run => ciw_run.id lock Update;
    cw_lock_account => cw_lock_account.id lock Share;
    cw_lock_actor => cw_lock_actor.id lock Share;
    cw_lock_company => cw_lock_company.id lock Share;
    cw_lock_installation => cw_lock_installation.singleton lock Share;
    cw_lock_platform => cw_lock_platform.enabled lock Share;
    cw_lock_premium => cw_lock_premium.organisation_id lock Share;
    cw_lock_run => cw_lock_run.id lock NoKeyUpdate;
    cw_submit_document => cw_submit_document.id lock Share;
    discussion_actor_lock => discussion_actor_lock.id lock Share;
    discussion_client => discussion_client.user_id lock Share;
    discussion_company => discussion_company.id lock Share;
    discussion_course => discussion_course.id;
    discussion_document => discussion_document.id lock Share;
    discussion_identity => discussion_identity.singleton lock Share;
    discussion_manage => discussion_manage.id lock Update;
    discussion_member => discussion_member.room_id lock Share;
    discussion_platform => discussion_platform.singleton lock Share;
    discussion_premium => discussion_premium.organisation_id lock Share;
    discussion_roles => discussion_roles.role order role lock Share;
    discussion_room => discussion_room.id lock Share;
    discussion_rooms => discussion_rooms.id;
    discussion_run_no_key_update => discussion_run.id lock NoKeyUpdate;
    discussion_run_share => discussion_run.id lock Share;
    discussion_version => discussion_version.id lock Share;
    file_worker_audit_profile => file_worker_audit_profile.id;
    file_worker_contract_company => file_worker_contract_company.id lock Share;
    file_worker_contract_membership => file_worker_contract_membership.user_id lock Share;
    file_worker_lease => file_worker_lease.id lock Share;
    file_worker_lock_installation => file_worker_lock_installation.singleton lock Share;
    file_worker_profile => file_worker_profile.id lock Share;
    filing_actor => filing_actor.id;
    filing_actor_lock => filing_actor_lock.id lock Share;
    filing_archive => filing_archive.id lock Update;
    filing_company => filing_company.id lock Share;
    filing_document_share => filing_document.id lock Share;
    filing_document_update => filing_document.id lock Update;
    filing_evidence => filing_evidence.version_id;
    filing_identity => filing_identity.singleton lock Share;
    filing_label_lock => filing_label_lock.id lock Share;
    filing_outline => filing_outline.run_id;
    filing_outline_run => filing_outline_run.id lock Share;
    filing_platform => filing_platform.singleton lock Share;
    filing_premium => filing_premium.organisation_id lock Share;
    filing_roles => filing_roles.role order role lock Share;
    filing_run => filing_run.id lock NoKeyUpdate;
    filing_session => filing_session.id lock Share;
    filing_version => filing_version.id lock Share;
    launch_lock_account => launch_lock_account.id lock Share;
    launch_lock_company => launch_lock_company.id lock Share;
    launch_lock_identity => launch_lock_identity.singleton lock Share;
    launch_lock_platform => launch_lock_platform.singleton lock Share;
    launch_lock_premium => launch_lock_premium.organisation_id lock Share;
    launch_lock_profile => launch_lock_profile.id lock Share;
    launch_lock_run => launch_lock_run.id lock NoKeyUpdate;
    launch_lock_tool => launch_lock_tool.id lock Share;
    lw_manager => lw_manager.run_id;
    lw_org => lw_org.id lock Share;
    lw_platform => lw_platform.singleton lock Share;
    lw_premium => lw_premium.organisation_id lock Share;
    lw_profile => lw_profile.id lock Share;
    lw_run => lw_run.id lock NoKeyUpdate;
    lw_session => lw_session.id lock Share;
    material_inspect_actor => material_inspect_actor.id lock Share;
    material_inspect_company => material_inspect_company.id lock Share;
    material_inspect_role => material_inspect_role.role lock Share;
    material_inspect_run => material_inspect_run.id lock Share;
    material_lock_actor => material_lock_actor.id lock Share;
    material_lock_companies => material_lock_companies.id order id lock Share;
    material_lock_document_share => material_lock_document.id lock Share;
    material_lock_document_update => material_lock_document.id lock Update;
    material_lock_identity => material_lock_identity.singleton lock Share;
    material_lock_platform => material_lock_platform.enabled lock Share;
    material_lock_premium => material_lock_premium.organisation_id lock Share;
    material_lock_roles => material_lock_roles.role order role lock Share;
    material_lock_source_share => material_lock_source.id lock Share;
    material_lock_source_update => material_lock_source.id lock Update;
    material_lock_version => material_lock_version.id lock Share;
    material_restore_actor => material_restore_actor.id lock Share;
    organisation_platform_write_actor => organisation_platform_write_actor.id lock Share;
    participant_assign_membership => participant_assign_membership.user_id lock Share;
    participant_class_membership => participant_class_membership.version lock Share;
    participant_lock_company => participant_lock_company.id lock Share;
    participant_lock_installation => participant_lock_installation.singleton lock Share;
    participant_lock_platform => participant_lock_platform.enabled lock Share;
    participant_profile => participant_profile.display_name;
    participant_writer => participant_writer.id;
    receivable_actor => receivable_actor.id;
    receivable_actor_lock_share => receivable_actor_lock.id lock Share;
    receivable_documents => receivable_documents.id lock Update;
    receivable_membership => receivable_membership.organisation_id lock Share;
    receivable_versions => receivable_versions.id lock Update;
    reservation_contract_company => reservation_contract_company.id lock Share;
    reservation_contract_membership => reservation_contract_membership.organisation_id lock Share;
    reservation_write_actor => reservation_write_actor.id lock Share;
    reservation_write_installation => reservation_write_installation.installation_id lock Share;
    timed_extra_enrolment => timed_extra_enrolment.user_id lock Share;
    timed_lock_actor => timed_lock_actor.id lock Share;
    timed_lock_auth => timed_lock_auth.id lock Share;
    timed_lock_install => timed_lock_install.singleton lock Share;
    timed_lock_org => timed_lock_org.id lock Share;
    timed_lock_platform => timed_lock_platform.singleton lock Share;
    timed_lock_premium => timed_lock_premium.organisation_id lock Share;
    timed_lock_run => timed_lock_run.id lock NoKeyUpdate;
    timed_pdf_document_share => timed_pdf_document.id lock Share;
    timed_pdf_document_update => timed_pdf_document.id lock Update;
    timed_pdf_version => timed_pdf_version.id lock Share;
    timed_scope => timed_scope.id;
    timed_without_run => timed_without_run.id lock Share;
    upload_lock_account => upload_lock_account.id lock Share;
    upload_lock_company => upload_lock_company.id lock Share;
    upload_lock_enrolled => upload_lock_enrolled.user_id lock Share;
    upload_lock_installation => upload_lock_installation.singleton lock Share;
    upload_lock_members => upload_lock_members.user_id lock Share;
    upload_lock_platform => upload_lock_platform.enabled lock Share;
    upload_lock_premium => upload_lock_premium.organisation_id lock Share;
    upload_lock_profile => upload_lock_profile.id lock Share;
    upload_lock_run => upload_lock_run.id lock NoKeyUpdate;
    upload_scope => upload_scope.id;
    workflow_actor => workflow_actor.id;
    workflow_closeout_company => workflow_closeout_company.id lock Share;
    workflow_closeout_platform => workflow_closeout_platform.enabled lock Share;
    workflow_closeout_premium => workflow_closeout_premium.organisation_id lock Share;
    workflow_closeout_profile => workflow_closeout_profile.id lock Share;
    workflow_closeout_run => workflow_closeout_run.id lock NoKeyUpdate;
    workflow_task_scope => workflow_task_scope.id;
    workflow_update_task => workflow_update_task.id lock Update;
    ws_lock_account => ws_lock_account.id lock Share;
    ws_lock_document => ws_lock_document.id lock Update;
    ws_lock_enrolled => ws_lock_enrolled.user_id lock Share;
    ws_lock_platform => ws_lock_platform.singleton lock Share;
    ws_lock_premium => ws_lock_premium.organisation_id lock Share;
    ws_lock_version => ws_lock_version.id lock Share;
    ws_share_source => ws_share_source.id;
}
pub(super) fn cw_lock_account_email_confirmed_at() -> Rows {
    projection(
        "cw_lock_account",
        Expr::col("id"),
        Some(Expr::col("email_confirmed_at").is_not_null()),
        None,
        Some(LockType::Share),
    )
}
pub(super) fn learning_file_version_standard_file() -> Rows {
    projection(
        "learning_file_version",
        Expr::col("id"),
        Some(Expr::col("standard_file")),
        None,
        None,
    )
}
pub(super) fn material_restore_file_deleted_at() -> Rows {
    projection(
        "material_restore_file",
        Expr::col("id"),
        Some(Expr::col("deleted_at").is_null()),
        None,
        None,
    )
}
pub(super) fn organisation_action_actor_admin() -> Rows {
    projection(
        "organisation_action_actor",
        Expr::col("id"),
        Some(Expr::col("admin")),
        None,
        None,
    )
}
pub(super) fn organisation_action_actor_companies() -> Rows {
    projection(
        "organisation_action_actor",
        Expr::col("id"),
        Some(Expr::col("companies")),
        None,
        None,
    )
}
pub(super) fn upload_lock_account_email_confirmed_at() -> Rows {
    projection(
        "upload_lock_account",
        Expr::col("id"),
        Some(Expr::col("email_confirmed_at").is_not_null()),
        None,
        Some(LockType::Share),
    )
}
pub(super) fn workflow_task_scope_can_update() -> Rows {
    projection(
        "workflow_task_scope",
        Expr::col("id"),
        Some(Expr::col("can_update")),
        None,
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyed_locks_keep_scope_order_and_mode() {
        let id = "not a literal '";
        let (sql, _) = statement(&class_vote_slots(id).0);
        assert!(!sql.0.contains(id));
        assert!(
            sql.0
                .contains(r#""claim_id" = CAST(CAST($1 AS text) AS uuid)"#)
        );
        assert!(sql.0.ends_with(r#"ORDER BY "id" ASC FOR SHARE"#));
        assert!(
            statement(&calendar_classes(id).0)
                .0
                .0
                .ends_with("FOR KEY SHARE")
        );
        assert!(
            statement(&api_access_write_target().0)
                .0
                .0
                .ends_with("FOR NO KEY UPDATE")
        );
        assert!(statement(&allocate_jobs().0).0.0.ends_with("FOR UPDATE"));
    }
}
