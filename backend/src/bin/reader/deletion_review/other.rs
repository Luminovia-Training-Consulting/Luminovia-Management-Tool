//! Offline supplement for the isolated signed deletion reviewer. Neither
//! ordinary API logins nor workers receive these additional privileges.
pub(crate) fn install(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    super::validate(login)?;
    writeln!(
        out,
        r#"
select (case when exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin and r.rolbypassrls
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and has_table_privilege(r.oid,'private.deletion_plans','SELECT')) then '{login}' else '' end)::regrole;
create or replace view private.deletion_other_actor with(security_barrier=true) as
 select p.id,nullif(current_setting('luminovia.deletion_review_target',true),'')::uuid target,
 current_setting('luminovia.deletion_review_kind',true) kind
 from public.profiles p where p.active and p.id=auth.uid() and session_user='{login}'::name and current_user=session_user
 and current_setting('request.path',true) in ('/rpc/deletion_preview','/rpc/deletion_confirm')
 and exists(select from private.installation_identity where singleton and edition='internal');
revoke all on private.deletion_other_actor from public,anon,authenticated,service_role;
create or replace view private.deletion_account_target with(security_barrier=true) as
 select p.id,p.display_name from public.profiles p join private.deletion_other_actor a on a.target=p.id and p.id<>a.id
 where a.kind='account' and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role
 where u.user_id=a.id and r.permission='users.roles.manage')
 and (exists(select from public.user_roles u where u.user_id=a.id and u.role='admin')
 or (exists(select from public.user_roles u where u.user_id=a.id and u.role='management')
 and not exists(select from public.user_roles r where r.user_id=p.id and r.role in ('admin','management')))
 or (exists(select from public.user_roles r where r.user_id=a.id and r.role in ('lecturer','senior_lecturer','client','participant','guest'))
 and not exists(select from public.user_roles r where r.user_id=p.id and r.role in ('admin','management','lecturer','senior_lecturer','client','participant','guest'))));
create or replace view private.deletion_account_audit with(security_barrier=true) as
 select md5(to_jsonb(e)::text) review_hash from public.audit_events e join private.deletion_account_target t on t.id=e.actor_id;
create or replace view private.deletion_account_fence with(security_barrier=true) as
 select id,active from public.profiles p where p.id in(select id from private.deletion_account_target)
 and current_setting('request.path',true)='/rpc/deletion_confirm'
 and exists(select from private.deletion_plans d where d.id=nullif(current_setting('luminovia.deletion_review_plan',true),'')::uuid
 and d.kind='account' and d.target_id=p.id and d.actor_id=auth.uid() and d.expires_at>clock_timestamp()
 and d.snapshot->'blockers'='[]'::jsonb and not exists(select from private.deletion_operations o where o.plan_id=d.id))
 and (not p.active or exists(select from public.profiles original where original.id=p.id and original.active))
 with local check option;
create or replace view private.deletion_document_target with(security_barrier=true) as
 select d.id,d.owner_id is not distinct from a.id as owned,d.owner_id=a.id and d.uploaded_by=a.id and d.scope='personal' and d.kind='material'
 and not exists(select from private.company_invoice_intakes i where i.document_id=d.id and i.status='pending')
 and not exists(select from private.support_attachments s where s.document_id=d.id)
 and not exists(select from private.website_enquiry_attachments e where e.document_id=d.id)
 and not exists(select from private.accounting_customer_invoices i where i.document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes n where n.document_id=d.id) as retired_material
 from public.documents d join private.deletion_other_actor a on d.id=a.target and a.kind='document'
 where d.kind not in ('organisation_contract','portfolio_evidence','expense_receipt') and
 (d.owner_id=a.id or (d.scope in ('job_before','job_after') and d.kind='material' and not d.message_only
 and d.deleted_at is null and exists(select from public.jobs j where j.id=d.job_id)
 and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role
 where u.user_id=a.id and u.role in ('owner','admin') and r.permission='users.manage')
 and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role
 where u.user_id=a.id and r.permission='jobs.manage')
 and not exists(select from private.support_attachments s where s.document_id=d.id)
 and not exists(select from private.website_enquiry_attachments e where e.document_id=d.id)
 and not exists(select from private.company_invoice_intakes i where i.document_id=d.id)
 and not exists(select from private.accounting_customer_invoices i where i.document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes n where n.document_id=d.id)
 and not exists(select from private.deletion_operations o where (o.kind='document' and o.target_id=d.id)
 or (o.status<>'completed' and ((o.kind='account' and o.target_id in(d.owner_id,d.uploaded_by))
 or (o.kind='job' and o.target_id=d.job_id) or (o.kind='chat_room' and o.target_id=d.room_id)
 or exists(select from public.document_versions v join private.deletion_storage_fences f on f.path=v.object_path where v.document_id=d.id))))));
revoke all on private.deletion_account_target,private.deletion_account_audit,private.deletion_account_fence,private.deletion_document_target
 from public,anon,authenticated,service_role;
grant select on private.deletion_account_target,private.deletion_account_audit,private.deletion_account_fence,private.deletion_document_target to "{login}";
grant update(active) on private.deletion_account_fence to "{login}";
grant insert(target_rank) on private.deletion_operations to "{login}";
select format('create or replace view private.deletion_lock_%s with (security_barrier=true) as select distinct 1 as guard from public.audit_events where false','public.audit_events'::regclass::oid),
 format('revoke all on private.deletion_lock_%s from public,anon,authenticated,service_role','public.audit_events'::regclass::oid),
 format('grant update on private.deletion_lock_%s to %I','public.audit_events'::regclass::oid,'{login}')
 \gexec

-- Account dependencies include private preferences, requests and credentials.
-- Only the reviewed key columns and row hashes cross this connection.
with roots as (select unnest(array[
 'private.academy_course_instructors',
 'private.academy_course_material_intake',
 'private.academy_instructor_release_requests',
 'private.academy_management_delegations',
 'private.account_api_access',
 'private.account_api_tokens',
 'private.account_creation_requests',
 'private.account_ui_preferences',
 'private.announcement_acknowledgements',
 'private.announcement_requests',
 'private.assignment_change_requests',
 'private.assignment_removal_appeals',
 'private.assignment_withdrawal_commands',
 'private.assignment_withdrawals',
 'private.attention_preferences',
 'private.calendar_json_command_receipts',
 'private.calendar_subscriptions',
 'private.chat_archive_messages',
 'private.chat_archives',
 'private.chat_content_versions',
 'private.chat_hidden_messages',
 'private.chat_mention_requests',
 'private.chat_mention_versions',
 'private.chat_message_draft_imports',
 'private.chat_message_replies',
 'private.chat_reply_requests',
 'private.chat_topic_invitations',
 'private.chat_topic_message_pins',
 'private.claim_revenue_ledger',
 'private.company_class_notes',
 'private.company_lecturer_blocks',
 'private.company_lecturer_decisions',
 'private.company_lecturers',
 'private.company_participant_invitation_dispatches',
 'private.company_participant_memberships',
 'private.company_rejection_finance_resolutions',
 'private.course_access_preparation',
 'private.course_assignment_attempts',
 'private.course_assignment_extensions',
 'private.course_assignment_reviews',
 'private.course_assignment_team_members',
 'private.course_attendance',
 'private.course_attendance_audit',
 'private.course_attendance_evidence',
 'private.course_catalogue_json_receipts',
 'private.course_completion_records',
 'private.course_completion_verifications',
 'private.course_evaluation_revisions',
 'private.course_evaluations',
 'private.course_exam_documents',
 'private.course_exam_preparation',
 'private.course_exam_results',
 'private.course_exam_time_revisions',
 'private.course_feedback',
 'private.course_gradebook_revisions',
 'private.course_h5p_packages',
 'private.course_h5p_progress',
 'private.course_instruction_receipts',
 'private.course_json_import_receipts',
 'private.course_material_metadata_revisions',
 'private.course_notebooks',
 'private.course_prepared_days',
 'private.course_quiz_answer_drafts',
 'private.course_quiz_attempts',
 'private.course_quiz_pool_draws',
 'private.course_resource_acknowledgements',
 'private.course_resources',
 'private.course_scorm_packages',
 'private.course_submissions',
 'private.course_teaching_outlines',
 'private.course_weighted_releases',
 'private.course_weighted_reviews',
 'private.customer_order_receipts',
 'private.dashboard_preferences',
 'private.delivery_preferences',
 'private.delivery_records',
 'private.document_organisation',
 'private.emergency_assignment_days',
 'private.expense_receipt_reservations',
 'private.global_event_requests',
 'private.invoice_exception_approvals',
 'private.invoice_review_requests',
 'private.invoice_series_approvals',
 'private.invoice_series_corrections',
 'private.invoice_series_credits',
 'private.job_briefing_requests',
 'private.job_direct_edit_receipts',
 'private.job_publication_invitees',
 'private.job_substitutions',
 'private.job_waitlist',
 'private.learning_portfolio_evidence',
 'private.learning_portfolio_uploads',
 'private.learning_program_members',
 'private.learning_program_path_exceptions',
 'private.lecturer_compensation',
 'private.lecturer_expense_commands',
 'private.lecturer_expenses',
 'private.lecturer_matching_preferences',
 'private.lecturer_takeover_exemptions',
 'private.lms_competency_decisions',
 'private.lms_peer_entries',
 'private.lms_peer_matches',
 'private.lti_ags_results',
 'private.lti_subjects',
 'private.notification_email_outbox',
 'private.notification_preferences',
 'private.notification_push_outbox',
 'private.partial_teaching_replacements',
 'private.participant_chat_origins',
 'private.person_ratings',
 'private.personal_event_series',
 'private.personal_favourites',
 'private.platform_json_plan_receipts',
 'private.push_subscriptions',
 'private.qualification_events',
 'private.qualification_evidence',
 'private.qualification_requests',
 'private.qualification_states',
 'private.replacement_offers',
 'private.saved_job_views',
 'private.staff_assignment_requirement_overrides',
 'private.staff_contact_visibility',
 'private.teaching_preparation',
 'private.teaching_timesheet_history',
 'private.teaching_timesheets',
 'private.training_assignment_delivery',
 'private.training_block_assignment_approvals',
 'private.training_block_responses',
 'private.training_course_copy_requests',
 'private.training_offer_creator_drafts',
 'private.user_login_aliases',
 'private.welcome_progress',
 'private.work_task_history',
 'private.work_tasks',
 'private.work_template_runs',
 'public.assignment_sessions',
 'public.chat_members',
 'public.chat_message_revisions',
 'public.claim_events',
 'public.client_organisation_memberships',
 'public.contract_acceptances',
 'public.contracts',
 'public.course_enrolments',
 'public.course_reviews',
 'public.document_versions',
 'public.documents',
 'public.forum_reports',
 'public.forum_subscriptions',
 'public.invitation_requests',
 'public.invoice_items',
 'public.invoices',
 'public.job_claims',
 'public.lecturer_availability',
 'public.lecturer_topics',
 'public.message_reactions',
 'public.messages',
 'public.notifications',
 'public.personal_events',
 'public.profile_avatars',
 'public.profile_details',
 'public.profiles',
 'public.user_roles'
 ]::regclass[])::oid id), targets as (
 select id from roots union select k.conrelid from pg_constraint k join roots r on r.id=k.confrelid
 where k.contype='f' and k.connamespace in('public'::regnamespace,'private'::regnamespace)
 and not(k.conrelid='public.audit_events'::regclass and k.conname='audit_events_actor_id_fkey')
), fields as (
 select t.id,a.attname from targets t join pg_attribute a on a.attrelid=t.id and a.attnum>0 and not a.attisdropped
 where (exists(select from pg_constraint k where k.contype='f' and k.confrelid in(select id from roots)
 and k.conrelid=t.id and a.attnum=any(k.conkey))
 or (t.id in(select id from roots) and (
 exists(select from pg_constraint k where k.conrelid=t.id and k.contype='p' and a.attnum=any(k.conkey))
 or exists(select from pg_constraint k where k.contype='f' and k.confrelid=t.id and a.attnum=any(k.confkey))
 or (t.id in ('private.notification_email_outbox'::regclass,'private.notification_push_outbox'::regclass) and a.attname='state')
 or (t.id='private.course_resources'::regclass and a.attname='removed_at')
 or (t.id='public.notifications'::regclass and a.attname in ('kind','resource_id')))))
 and a.attname!~* '(password|credential|secret|token_hash|nonce_hash|hint_hash|private_key|ciphertext)'
), projections as (
 select id,string_agg(format('%I',attname),',' order by attname) cols from fields group by id
)
select format('grant select(%s) on %s to %I',p.cols,t.id::regclass,'{login}'),
 format('create or replace view private.deletion_lock_%s with (security_barrier=true) as select distinct 1 as guard from %s where false',t.id,t.id::regclass),
 format('revoke all on private.deletion_lock_%s from public,anon,authenticated,service_role',t.id),
 format('grant update on private.deletion_lock_%s to %I',t.id,'{login}'),
 case when t.id in(select id from roots) then format(
 'create or replace view private.deletion_other_digest_%s with (security_barrier=true) as select %s,md5(to_jsonb(row_data)::text) review_hash from %s row_data
 where session_user=%L::name and current_user=session_user and (exists(select from private.deletion_account_target)
 or exists(select from private.deletion_document_target))',t.id,p.cols,t.id::regclass,'{login}') end,
 case when t.id in(select id from roots) then format('revoke all on private.deletion_other_digest_%s from public,anon,authenticated,service_role',t.id) end,
 case when t.id in(select id from roots) then format('grant select on private.deletion_other_digest_%s to %I',t.id,'{login}') end
 from targets t join projections p on p.id=t.id order by t.id
 \gexec"#
    )
}
