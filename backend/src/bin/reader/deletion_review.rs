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
    writeln!(
        out,
        r#"
select (case when exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin and r.rolbypassrls
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and has_table_privilege(r.oid,'private.deletion_plans','SELECT')) then '{login}' else '' end)::regrole;

create or replace view private.deletion_plan_receipts with(security_barrier=true) as
 select actor_id,request_id,request_digest,operation_receipts from private.platform_json_plan_receipts r
 where session_user='{login}'::name and current_user=session_user and actor_id=auth.uid()
 and current_setting('request.path',true)='/rpc/platform_json_plan'
 and request_id=nullif(current_setting('luminovia.delete_plan_request',true),'')::uuid
 and exists(select from private.installation_identity where singleton and edition='internal')
 and exists(select from public.profiles p join public.user_roles u on u.user_id=p.id
 where p.active and p.id=auth.uid() and u.role in('owner','admin','management'))
 with local check option;
revoke all on private.deletion_plan_receipts from public,anon,authenticated,service_role;
grant select on private.deletion_plan_receipts to "{login}";
create or replace view private.deletion_plan_record with(security_barrier=true) as
 select actor_id,request_id,request_digest,operation_receipts from private.deletion_plan_receipts r
 where octet_length(request_digest)=32 and jsonb_typeof(operation_receipts)='array'
 and jsonb_array_length(operation_receipts)=1 and jsonb_typeof(operation_receipts->0)='object'
 and (operation_receipts->0)-array['id','revision','operation_id']='{{}}'::jsonb
 and operation_receipts->0->>'revision' ~ '^[0-9a-f]{{64}}$'
 and exists(select from private.deletion_operations o where o.actor_id=auth.uid()
 and o.request_id=nullif(current_setting('luminovia.delete_plan_operation',true),'')::uuid
 and o.id::text=r.operation_receipts->0->>'operation_id' and o.target_id::text=r.operation_receipts->0->>'id')
 with cascaded check option;
revoke all on private.deletion_plan_record from public,anon,authenticated,service_role;
grant insert(actor_id,request_id,request_digest,operation_receipts) on private.deletion_plan_record to "{login}";
grant select(label_de) on public.topics to "{login}";
grant select(retained_at) on private.organisation_contract_files to "{login}";

with roots as (select unnest(array[
 'private.academy_account_requests',
 'private.academy_course_instructors',
 'private.academy_course_material_intake',
 'private.academy_customer_settings',
 'private.academy_instructor_release_requests',
 'private.academy_organisation_requests',
 'private.account_organisation_creations',
 'private.announcement_acknowledgements',
 'private.announcement_publications',
 'private.announcement_revisions',
 'private.assignment_change_requests',
 'private.company_class_notes',
 'private.company_course_webhook_deliveries',
 'private.company_course_webhooks',
 'private.company_dispatch_settings',
 'private.company_integration_keys',
 'private.company_invoice_intake_claims',
 'private.company_invoice_intakes',
 'private.company_lecturer_blocks',
 'private.company_lecturers',
 'private.company_participant_activity',
 'private.company_participant_invitation_dispatches',
 'private.company_participant_link_requests',
 'private.company_participant_membership_commands',
 'private.company_participant_memberships',
 'private.company_premium_commands',
 'private.company_premium_settings',
 'private.company_rejection_finance_resolutions',
 'private.course_assignment_team_members',
 'private.course_assignment_teams',
 'private.course_attendance',
 'private.course_attendance_audit',
 'private.course_attendance_evidence',
 'private.course_bank_question_revisions',
 'private.course_bank_questions',
 'private.course_chat_protection_settings',
 'private.course_classes',
 'private.course_completion_records',
 'private.course_curriculum_reviews',
 'private.course_feedback',
 'private.course_gradebook_policies',
 'private.course_gradebook_revisions',
 'private.course_h5p_packages',
 'private.course_h5p_progress',
 'private.course_notebooks',
 'private.course_questions',
 'private.course_quiz_answer_drafts',
 'private.course_quiz_attempts',
 'private.course_quiz_bank_sources',
 'private.course_quiz_pool_blueprints',
 'private.course_quiz_pool_draws',
 'private.course_quiz_versions',
 'private.course_quizzes',
 'private.course_resource_acknowledgements',
 'private.course_scorm_packages',
 'private.course_template_planning_budgets',
 'private.course_text_exam_attempts',
 'private.course_text_exam_reviews',
 'private.course_text_exam_time_revisions',
 'private.course_text_exam_versions',
 'private.course_weighted_releases',
 'private.course_weighted_reviews',
 'private.course_xapi_delivery_status',
 'private.delivery_records',
 'private.expense_receipt_reservations',
 'private.internal_course_revenue',
 'private.invoice_exception_approvals',
 'private.invoice_review_requests',
 'private.invoice_series_approvals',
 'private.invoice_series_corrections',
 'private.invoice_series_credits',
 'private.invoice_series_repayments',
 'private.learning_portfolio_evidence',
 'private.learning_portfolio_shares',
 'private.learning_portfolio_uploads',
 'private.learning_program_courses',
 'private.learning_program_curriculum_revisions',
 'private.learning_program_members',
 'private.learning_program_path_exceptions',
 'private.learning_programs',
 'private.lecturer_expense_commands',
 'private.lecturer_expenses',
 'private.lms_competency_decisions',
 'private.lms_competency_framework_revisions',
 'private.lms_competency_frameworks',
 'private.lms_course_competency_pins',
 'private.lms_peer_entries',
 'private.lms_peer_matches',
 'private.lms_peer_rounds',
 'private.lti_ags_lineitems',
 'private.lti_ags_results',
 'private.lti_course_registrations',
 'private.lti_deep_link_selections',
 'private.lti_resource_links',
 'private.lti_subjects',
 'private.organisation_assignment_customer_policies',
 'private.organisation_contract_files',
 'private.organisation_takeover_exemptions',
 'private.portal_announcements',
 'private.qualification_states',
 'private.staff_assignment_requirement_overrides',
 'private.support_attachments',
 'private.teaching_timesheet_history',
 'private.teaching_timesheets',
 'private.training_block_assignment_approvals',
 'private.training_block_imports',
 'private.training_block_responses',
 'private.training_commercial_presets',
 'private.training_operational_presets',
 'private.training_venues',
 'private.wiki_revision_attachments',
 'private.wiki_revision_course_templates',
 'private.work_task_history',
 'private.work_tasks',
 'public.building_block_sources',
 'public.building_blocks',
 'public.client_organisation_memberships',
 'public.contract_acceptances',
 'public.contracts',
 'public.course_enrolments',
 'public.course_reviews',
 'public.course_template_topics',
 'public.course_templates',
 'public.global_events',
 'public.invitation_requests',
 'public.lecturer_availability',
 'public.organisation_contacts',
 'public.organisation_private_details',
 'public.organisations',
 'public.payment_records',
 'public.personal_events',
 'public.topics'
]::regclass[])::oid as id),
targets as (select id from roots union select k.conrelid from pg_constraint k
 join roots r on r.id=k.confrelid where k.contype='f' and k.connamespace in ('public'::regnamespace,'private'::regnamespace)),
fields as (
 select t.id,a.attname from targets t join pg_attribute a on a.attrelid=t.id and a.attnum>0 and not a.attisdropped
 where (exists(select from pg_constraint k where k.contype='f' and k.confrelid in(select id from roots)
 and k.conrelid=t.id and a.attnum=any(k.conkey))
 or (t.id in(select id from roots) and (
 exists(select from pg_constraint k where k.conrelid=t.id and k.contype in ('p','f') and a.attnum=any(k.conkey))
 or exists(select from pg_constraint k where k.contype='f' and k.confrelid=t.id and a.attnum=any(k.confkey))
 or (t.id='private.organisation_contract_files'::regclass and a.attname='retained_at'))))
 and a.attname!~* '(password|credential|secret|token_hash|nonce_hash|hint_hash|private_key|ciphertext)'
), projections as (
 select id,string_agg(format('%I',attname),',' order by attname) cols from fields group by id
)
select format('grant select(%s) on %s to %I',p.cols,t.id::regclass,'{login}'),
 format('create or replace view private.deletion_lock_%s with (security_barrier=true) as select distinct 1 as guard from %s where false',t.id,t.id::regclass),
 format('revoke all on private.deletion_lock_%s from public,anon,authenticated,service_role',t.id),
 format('grant update on private.deletion_lock_%s to %I',t.id,'{login}'),
 case when t.id in(select id from roots) then format(
 'create or replace view private.deletion_digest_%s with (security_barrier=true) as select %s,md5(to_jsonb(row_data)::text) review_hash from %s row_data
 where session_user=%L::name and current_user=session_user and exists(select from private.installation_identity where singleton and edition=''internal'')
 and exists(select from public.profiles a where a.id=auth.uid() and a.active)',t.id,p.cols,t.id::regclass,'{login}') end,
 case when t.id in(select id from roots) then format('revoke all on private.deletion_digest_%s from public,anon,authenticated,service_role',t.id) end,
 case when t.id in(select id from roots) then format('grant select on private.deletion_digest_%s to %I',t.id,'{login}') end
 from targets t join projections p on p.id=t.id order by t.id
 \gexec"#
    )
}
