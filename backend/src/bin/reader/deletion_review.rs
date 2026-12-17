#[path = "deletion_review/digest.rs"]
mod digest;
#[path = "deletion_review/preview.rs"]
mod preview;
#[path = "deletion_review/receipts.rs"]
mod receipts;

fn reviewer_check(login: &str) -> String {
    use sea_query::{Expr, Func};
    let allowed = crate::worker_login::removal(login)
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(Expr::col(("r", "oid")))
                .arg("private.deletion_plans")
                .arg("SELECT")
                .into(),
        )
        .take();
    crate::trigger_verification::role_check(login, Expr::exists(allowed))
}
#[path = "deletion_review/execution.rs"]
pub(super) mod execution;
use super::Projection;
#[path = "deletion_review/other.rs"]
mod other;
#[path = "deletion_review/remaining.rs"]
mod remaining;
pub(super) use other::install as install_other;
pub(super) use remaining::install as install_remaining;
pub(super) const PROJECTIONS: &[Projection] = &[Projection::new(
    "deletion_company_jobs",
    r#"select j.id,j.title,j.created_at,o.id organisation_id,o.name organisation_name
 from public.jobs j join private.reader_job_owners w on w.job_id=j.id
 join private.dashboard_memberships m on m.organisation_id=w.organisation_id
 join public.organisations o on o.id=m.organisation_id
 where current_setting('request.path',true)='/rpc/company_jobs_for_deletion'"#,
)];
// Provision only a separately configured service identity. Do not grant
// table-level UPDATE for relation locks. The installer owns the non-updatable
// lock views. Confirmation verifies the actual locks before recording fences.
fn validate(login: &str) -> std::io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        || matches!(
            login,
            "authenticated" | "postgres" | "anon" | "service_role" | "authenticator" | "public"
        )
    {
        return Err(std::io::Error::other("invalid deletion service login"));
    }
    Ok(())
}
pub(super) fn install(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    validate(login)?;
    writeln!(
        out,
        r#"
select (case when exists(select from pg_catalog.pg_roles r where r.rolname='{login}' and r.rolcanlogin and r.rolbypassrls
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_catalog.pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 then '{login}' else '' end)::regrole;
 grant usage on schema public,private,auth to "{login}";
 grant execute on function auth.uid() to "{login}";
 grant select on
 private.academy_course_draft_requests,
 private.academy_preparation_requests,
 private.assignment_removal_appeals,
 private.assignment_withdrawal_commands,
 private.assignment_withdrawals,
 private.chat_archive_messages,
 private.chat_archives,
 private.chat_content_versions,
 private.chat_hidden_messages,
 private.chat_mention_versions,
 private.chat_message_draft_imports,
 private.chat_message_replies,
 private.chat_reply_requests,
 private.chat_topic_invitations,
 private.chat_topic_message_pins,
 private.claim_revenue_ledger,
 private.client_course_requests,
 private.client_request_briefs,
 private.client_request_revisions,
 private.company_lecturer_decisions,
 private.course_access_preparation,
 private.course_assignment_attempts,
 private.course_assignment_definitions,
 private.course_assignment_extensions,
 private.course_assignment_reviews,
 private.course_assignments,
 private.course_attendance,
 private.course_class_assignments,
 private.course_closeout_reviews,
 private.course_completion_policies,
 private.course_completion_records,
 private.course_completion_verifications,
 private.course_content_drafts,
 private.course_content_revisions,
 private.course_creator_drafts,
 private.course_evaluation_revisions,
 private.course_evaluations,
 private.course_exam_documents,
 private.course_exam_preparation,
 private.course_exam_results,
 private.course_exam_settings,
 private.course_exam_time_revisions,
 private.course_feedback,
 private.course_h5p_packages,
 private.course_instruction_receipts,
 private.course_material_metadata_revisions,
 private.course_meeting_links,
 private.course_offer_mail_publications,
 private.course_preparation_items,
 private.course_prepared_days,
 private.course_quizzes,
 private.course_readiness_events,
 private.course_readiness_settings,
 private.course_readiness_tasks,
 private.course_resources,
 private.course_run_job_requests,
 private.course_scorm_packages,
 private.course_start_alerts,
 private.course_start_policies,
 private.course_submission_settings,
 private.course_submissions,
 private.course_teaching_outlines,
 private.course_text_exam_versions,
 private.course_timed_exams,
 private.course_weighted_exemptions,
 private.course_weighted_policies,
 private.course_weighted_reviews,
 private.course_welcome_revisions,
 private.course_workspace_settings,
 private.customer_order_receipts,
 private.deletion_operations,
 private.deletion_plans,
 private.deletion_storage_fences,
 private.document_organisation,
 private.emergency_assignment_days,
 private.installation_identity,
 private.job_briefing_requests,
 private.job_briefings,
 private.job_commission_offers,
 private.job_dispatch,
 private.job_lifecycle_requests,
 private.job_matching_requirements,
 private.job_publication_invitees,
 private.job_publication_plans,
 private.job_publication_requests,
 private.job_substitutions,
 private.job_waitlist,
 private.learning_program_courses,
 private.lti_course_registrations,
 private.notification_email_outbox,
 private.notification_push_outbox,
 private.partial_teaching_replacements,
 private.participant_chat_origins,
 private.qualification_events,
 private.qualification_evidence,
 private.replacement_offers,
 private.replacement_requests,
 private.resource_comment_revisions,
 private.resource_comments,
 private.support_tickets,
 private.teaching_preparation,
 private.training_assignment_delivery,
 private.training_control_acknowledgements,
 private.training_control_escalations,
 private.training_course_copy_requests,
 private.training_course_delivery,
 private.training_offer_creator_drafts,
 private.training_session_delivery,
 private.website_enquiries,
 public.assignment_sessions,
 public.audit_events,
 public.chat_members,
 public.chat_message_revisions,
 public.chat_rooms,
 public.claim_events,
 public.client_organisation_memberships,
 public.contracts,
 public.course_chat_activity,
 public.course_enrolments,
 public.course_reviews,
 public.course_runs,
 public.course_sessions,
 public.course_templates,
 public.document_versions,
 public.documents,
 public.invoice_items,
 public.invoices,
 public.job_claims,
 public.job_requirements,
 public.job_sessions,
 public.jobs,
 public.message_reactions,
 public.messages,
 public.notifications,
 public.organisations,
 public.payment_records,
 public.profile_avatars,
 public.profiles,
 public.role_permissions,
 public.user_roles to "{login}";
 grant update(id) on public.profiles,public.organisations,public.jobs,public.course_runs,private.deletion_plans to "{login}";
 grant update(user_id) on public.user_roles,public.client_organisation_memberships to "{login}";
 grant update(deleted_at) on public.documents to "{login}";
 grant insert(actor_id,kind,target_id,snapshot) on private.deletion_plans to "{login}";
 grant insert(actor_id,request_id,plan_id,kind,target_id,scope,objects,authority,organisation_id,authorization_context) on private.deletion_operations to "{login}";
 grant insert(bucket,path) on private.deletion_storage_fences to "{login}";
 grant insert(actor_id,action,resource_id,details) on public.audit_events to "{login}";

 select format('grant select on %s to %I',rel,'{login}'),
 format('create or replace view private.%I with (security_barrier=true) as select distinct 1 as guard from %s where false',gate,rel),
 format('revoke all on private.%I from public,anon,authenticated,service_role',gate),
 format('grant update on private.%I to %I',gate,'{login}')
 from (
 with roots as (select unnest(array[
 'private.academy_course_draft_requests',
 'private.academy_preparation_requests',
 'private.assignment_removal_appeals',
 'private.assignment_withdrawal_commands',
 'private.assignment_withdrawals',
 'private.chat_archive_messages',
 'private.chat_archives',
 'private.chat_content_versions',
 'private.chat_hidden_messages',
 'private.chat_mention_versions',
 'private.chat_message_draft_imports',
 'private.chat_message_replies',
 'private.chat_reply_requests',
 'private.chat_topic_invitations',
 'private.chat_topic_message_pins',
 'private.claim_revenue_ledger',
 'private.client_course_requests',
 'private.client_request_briefs',
 'private.client_request_revisions',
 'private.company_lecturer_decisions',
 'private.course_access_preparation',
 'private.course_assignment_attempts',
 'private.course_assignment_definitions',
 'private.course_assignment_extensions',
 'private.course_assignment_reviews',
 'private.course_assignments',
 'private.course_class_assignments',
 'private.course_closeout_reviews',
 'private.course_completion_policies',
 'private.course_completion_verifications',
 'private.course_content_drafts',
 'private.course_content_revisions',
 'private.course_creator_drafts',
 'private.course_evaluation_revisions',
 'private.course_evaluations',
 'private.course_exam_documents',
 'private.course_exam_preparation',
 'private.course_exam_results',
 'private.course_exam_settings',
 'private.course_exam_time_revisions',
 'private.course_instruction_receipts',
 'private.course_material_metadata_revisions',
 'private.course_meeting_links',
 'private.course_offer_mail_publications',
 'private.course_preparation_items',
 'private.course_prepared_days',
 'private.course_readiness_events',
 'private.course_readiness_settings',
 'private.course_readiness_tasks',
 'private.course_resources',
 'private.course_run_job_requests',
 'private.course_start_alerts',
 'private.course_start_policies',
 'private.course_submission_settings',
 'private.course_submissions',
 'private.course_teaching_outlines',
 'private.course_timed_exams',
 'private.course_weighted_policies',
 'private.course_welcome_revisions',
 'private.course_workspace_settings',
 'private.customer_order_receipts',
 'private.document_organisation',
 'private.emergency_assignment_days',
 'private.job_briefing_requests',
 'private.job_briefings',
 'private.job_commission_offers',
 'private.job_dispatch',
 'private.job_lifecycle_requests',
 'private.job_matching_requirements',
 'private.job_publication_invitees',
 'private.job_publication_plans',
 'private.job_publication_requests',
 'private.job_substitutions',
 'private.job_waitlist',
 'private.notification_email_outbox',
 'private.notification_push_outbox',
 'private.partial_teaching_replacements',
 'private.participant_chat_origins',
 'private.qualification_events',
 'private.qualification_evidence',
 'private.replacement_offers',
 'private.replacement_requests',
 'private.resource_comment_revisions',
 'private.resource_comments',
 'private.teaching_preparation',
 'private.training_assignment_delivery',
 'private.training_control_acknowledgements',
 'private.training_control_escalations',
 'private.training_course_copy_requests',
 'private.training_course_delivery',
 'private.training_offer_creator_drafts',
 'private.training_session_delivery',
 'public.assignment_sessions',
 'public.chat_members',
 'public.chat_message_revisions',
 'public.chat_rooms',
 'public.claim_events',
 'public.course_chat_activity',
 'public.course_runs',
 'public.course_sessions',
 'public.document_versions',
 'public.documents',
 'public.invoice_items',
 'public.invoices',
 'public.job_claims',
 'public.job_requirements',
 'public.job_sessions',
 'public.jobs',
 'public.message_reactions',
 'public.messages',
 'public.notifications',
 'public.profile_avatars'
 ]::regclass[]) as id)
, candidates as (select id from roots union select c.conrelid from pg_catalog.pg_constraint c
 join roots r on r.id=c.confrelid where c.contype='f'
 and c.connamespace in ('public'::regnamespace,'private'::regnamespace)
)
 select id::regclass rel, 'deletion_lock_'||id::oid::text gate from candidates
 ) dependencies order by rel::oid
 \gexec"#
    )
}

// Additional installation only on explicit --deletion-platform selection.
// Keep the original review identity. No delete, truncate or source-table
// updates are granted here. Lock-only views are intentionally non-updatable.
pub(super) fn install_platform(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    validate(login)?;
    let visible = receipts::visible(login).to_string(sea_query::PostgresQueryBuilder);
    let record = receipts::record().to_string(sea_query::PostgresQueryBuilder);
    let check = reviewer_check(login);
    writeln!(
        out,
        r#"
{check};

create or replace view private.deletion_plan_receipts with(security_barrier=true) as
 {visible}
 with local check option;
revoke all on private.deletion_plan_receipts from public,anon,authenticated,service_role;
grant select on private.deletion_plan_receipts to "{login}";
create or replace view private.deletion_plan_record with(security_barrier=true) as
 {record}
 with cascaded check option;
revoke all on private.deletion_plan_record from public,anon,authenticated,service_role;
grant insert(actor_id,request_id,request_digest,operation_receipts) on private.deletion_plan_record to "{login}";
grant select(label_de) on public.topics to "{login}";
grant select(retained_at) on private.organisation_contract_files to "{login}";

"#
    )?;
    digest::Family::Platform.preview(out, login)
}
