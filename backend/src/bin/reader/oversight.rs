//! Privileged administration activity and mail diagnostics. Neither secret
//! UUIDs nor connection credentials are projected, including during writes.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "oversight_actor",
        r#"select a.id,a.edition,a.writable,
 exists(select from private.reader_grants where permission='audit.read') as legacy,
 exists(select from private.reader_grants where permission='audit.activity.read') as activity,
 exists(select from private.reader_grants where permission='audit.clear') and exists(select from private.reader_roles where role in ('owner','admin')) and a.writable as can_clear,
 exists(select from private.reader_grants where permission='finance.manage') as finance,
 exists(select from private.reader_grants where permission='finance.gross.read') as gross,
 exists(select from private.reader_grants where permission='users.manage') as users,
 exists(select from private.reader_grants where permission='users.roles.manage') as roles,
 exists(select from private.reader_roles where role='admin') as admin,
 exists(select from private.reader_roles where role='management') as management,
 exists(select from private.reader_grants where permission='mail.settings.manage')
 and (a.edition='internal' or (exists(select from private.reader_roles where role='admin')
 and exists(select from public.role_permissions where role='admin' and permission='courses.manage')
 and exists(select from public.role_permissions where role='admin' and permission='mail.settings.manage'))) as mail
 from private.paths_actor a join private.reader_identity i on i.id=a.id and i.operational
 where a.edition='internal' or (exists(select from auth.users u where u.id=a.id and u.email_confirmed_at is not null)
 and exists(select from private.reader_roles r join public.role_permissions p on p.role=r.role
 where r.role in ('admin','management') and p.permission='courses.manage'))"#,
    ),
    // Cutoffs come exclusively from the actor-bound transaction's clock.
    // Without the Rust command's setting no expired records are admitted.
    Projection::new(
        "oversight_activity",
        r#"select e.id,p.display_name,e.action,e.resource_id,e.created_at,e.resource_kind,e.changed_fields
 from private.administration_activity e left join public.profiles p on p.id=e.actor_id cross join private.oversight_actor a
 where e.created_at>nullif(current_setting('luminovia.audit_floor',true),'')::timestamptz and (a.legacy or (a.activity and e.action not in
 ('course.chat_inspected','course.retained_attendance_inspected','course.retained_files_inspected','course.retained_file_download_authorized','course_submissions.review_accessed')))"#,
    ),
    Projection::new(
        "oversight_payments",
        r#"select e.id,p.amount,p.currency from private.oversight_activity e join public.payment_records p on p.id=e.resource_id
 where e.action in ('invoice.payment_recorded','invoice.payment_voided') and (select finance from private.oversight_actor)
 union all select e.id,r.amount,c.currency from private.oversight_activity e join private.invoice_series_repayments r on r.id=e.resource_id
 join private.invoice_series_corrections c on c.id=r.correction_id where e.action in ('invoice.series_repayment_recorded','invoice.series_repayment_voided')
 and (select finance from private.oversight_actor)
 union all select e.id,p.amount,i.currency from private.oversight_activity e join private.accounting_customer_payments p on p.id=e.resource_id
 join private.accounting_customer_invoices i on i.id=p.invoice_id where e.action in ('accounting.customer_payment_recorded','accounting.customer_payment_reversed')
 and (select gross from private.oversight_actor)
 union all select e.id,r.amount,i.currency from private.oversight_activity e join private.accounting_customer_refunds r on r.id=e.resource_id
 join private.accounting_customer_invoices i on i.id=r.invoice_id where e.action in ('accounting.customer_refund_recorded','accounting.customer_refund_reversed')
 and (select gross from private.oversight_actor)"#,
    ),
    Projection::new(
        "oversight_transport",
        r#"select version,smtp_enabled,smtp_host,smtp_port,smtp_security,smtp_sender_email,smtp_sender_name,
 smtp_secret_id is not null as smtp_configured,imap_enabled,imap_host,imap_port,imap_security,imap_secret_id is not null as imap_configured
 from private.mail_transport_settings where singleton and (select mail from private.oversight_actor)"#,
    ),
    Projection::new(
        "oversight_tests",
        r#"select t.protocol,t.status,t.error_code,t.created_at,t.finished_at from private.mail_connection_tests t
 join private.oversight_transport c on c.version=t.settings_version where t.protocol in ('smtp','imap')"#,
    ),
    Projection::new(
        "oversight_invites",
        r#"select i.id,i.email,i.created_at,i.completed_at,i.delivery_rejected,i.auth_user_id is null as unclaimed,
 i.requested_role,i.organisation_id from public.invitation_requests i
 where i.superseded_at is null and (i.status='failed' or (i.status='reserved' and i.created_at<nullif(current_setting('luminovia.invite_stale_before',true),'')::timestamptz))
 and exists(select from private.oversight_actor where mail and edition='internal')"#,
    ),
    Projection::new(
        "oversight_dispatch",
        r#"select i.id,d.status,d.delivery_class_bound,d.class_id is not null as placed
 from private.oversight_invites i join private.company_participant_invitation_dispatches d on d.invitation_id=i.id and d.organisation_id=i.organisation_id
 where i.requested_role='participant'"#,
    ),
    Projection::new(
        "oversight_academy",
        r#"select i.id,i.email,i.created_at,i.delivery_rejected,i.status,i.user_id is null as unclaimed,
 i.company_invitation,i.delivery_course_bound,exists(select from public.course_runs c where c.id=i.delivery_course_id
 and c.organisation_id=i.organisation_id and c.archived_at is null) as current_course
 from private.academy_account_requests i where i.mode='invite'
 and (i.status in ('failed','cleanup') or (i.status='reserved' and i.created_at<nullif(current_setting('luminovia.invite_stale_before',true),'')::timestamptz))
 and not exists(select from private.academy_account_requests later where later.retry_of=i.id)
 and exists(select from private.oversight_actor where mail and edition<>'internal')"#,
    ),
    Projection::new(
        "oversight_failures",
        r#"select d.id,d.state,d.created_at,d.finished_at,d.error_code,n.kind,p.active,u.email_confirmed_at is not null as confirmed,
 case when p.active and u.email_confirmed_at is not null then u.email end as recipient,
 n.created_at=d.occurrence_at as same_occurrence
 from private.notification_email_outbox d join public.notifications n on n.id=d.notification_id
 join public.profiles p on p.id=n.user_id left join auth.users u on u.id=p.id
 where d.state in ('failed','uncertain') and d.finished_at is not null and (select mail from private.oversight_actor)
 and n.kind in ('session_reminder','course_preparation_updated','course_question','course_answer','course_resource_shared','course_quiz_published','course_attendance_updated',
 'course_schedule_changed','academy_course_enrolled','course_completion_issued','course_completion_revoked')"#,
    ),
    Projection::new(
        "oversight_retries",
        "select r.outbox_id from private.course_mail_delivery_retries r join private.oversight_failures f on f.id=r.outbox_id",
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("oversight_write_","current_setting('request.path',true)='/rpc/clear_administration_activity' and (select can_clear from private.oversight_actor)",&[
 ("activity","id","private.administration_activity","id is not null","select,delete")
 ])
}
