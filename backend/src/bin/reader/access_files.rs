//! Every grant is bound to the exact signed-in request and selected revision.
//! Only the three legacy path-bearing contracts project storage keys.
use super::{Projection, commands::Commands};
#[path = "access_files/verified.rs"]
mod verified;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "access_file_keys",
        r#"select a.id,a.participant,a.operational,i.edition,i.edition='internal' internal,
 current_setting('request.path',true) route,
 nullif(current_setting('luminovia.access_id',true),'')::uuid target,
 nullif(current_setting('luminovia.access_version',true),'')::uuid version_key,
 nullif(current_setting('luminovia.access_org',true),'')::uuid org,
 nullif(current_setting('luminovia.access_run',true),'')::uuid run_key,
 current_setting('luminovia.access_kind',true) kind,
 nullif(current_setting('luminovia.access_revision',true),'')::integer revision,
 exists(select from private.reader_roles where role='admin') admin
 from private.reader_identity a cross join private.reader_installation i
 where (a.operational or a.participant) and (
 (i.edition='internal' and a.operational and current_setting('request.path',true)='/rpc/client_request_document_access')
 or ((i.edition='internal' and i.enabled or i.edition<>'internal' and i.licensed_release=i.installed_release
 and i.starts_at<=statement_timestamp() and statement_timestamp()<i.grace_until)
 and current_setting('request.path',true) in ('/rpc/course_document_access','/rpc/course_chat_attachment_access',
 '/rpc/learning_portfolio_evidence_access','/rpc/retained_course_file_access')))"#,
    ),
    Projection::new(
        "access_file_request",
        r#"select v.id,d.id document_id,v.object_path,v.original_name,v.mime_type,v.sha256
 from private.access_file_keys a join private.client_course_requests r on r.id=a.target
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 left join (public.document_versions v join public.documents d on d.id=v.document_id and d.kind='material' and d.scope='personal'
 and d.deleted_at is null and not exists(select from private.learning_file_fences f where f.id=d.id))
 on v.id=a.version_key and v.status='clean'
 where a.route='/rpc/client_request_document_access' and (exists(select from private.reader_grants where permission='finance.gross.read')
 or exists(select from private.dashboard_memberships m where m.organisation_id=o.id))
 and exists(select from private.client_request_briefs b cross join lateral jsonb_array_elements(b.content->'documents') item
 where b.request_id=r.id and item->>'version_id'=a.version_key::text)"#,
    ),
    built_view!("access_file_portfolio", verified::portfolio()),
    built_view!("access_file_chat", verified::chat()),
    Projection::new(
        "access_file_retained_run",
        r#"select r.id,o.id org from private.access_file_keys a
 join public.course_runs r on r.id=a.run_key and r.organisation_id=a.org join public.organisations o on o.id=a.org
 where a.route='/rpc/retained_course_file_access' and a.admin and a.internal
 and (o.archived_at is not null or not exists(select from private.company_premium_settings p where p.organisation_id=o.id and p.enabled and p.activation))"#,
    ),
    Projection::new(
        "access_file_retained",
        r#"select v.id version_id,v.original_name,v.mime_type,v.size_bytes,v.sha256,r.id run_id
 from private.access_file_retained_run r cross join private.access_file_keys a
 join (select 'material' kind,id,run_id,version_id from private.course_resources where category='material'
 union all select 'exam',id,run_id,version_id from private.course_exam_documents) f on f.id=a.target and f.kind=a.kind and f.version_id=a.version_key
 join public.document_versions v on v.id=f.version_id join public.documents d on d.id=v.document_id and d.deleted_at is null
 where f.run_id=r.id and not exists(select from private.learning_file_fences b where b.id=d.id) and v.status='clean'
 and v.sha256 ~ '^[0-9a-f]{64}$' and v.size_bytes between 1 and 104857600 and (f.kind<>'exam' or v.mime_type='application/pdf')"#,
    ),
    Projection::new(
        "access_file_material",
        r#"select v.id,d.id document_id,v.original_name,v.object_path,v.sha256,v.mime_type
 from private.access_file_keys a join private.course_resources x on x.id=a.target and x.removed_at is null
 join private.learning_file_context c on c.id=x.run_id and (c.manager or c.teacher or c.client or c.learner)
 join public.document_versions v on v.id=x.version_id and v.status='clean'
 join private.learning_file_documents d on d.id=v.document_id and d.deleted_at is null and d.unfenced
 where a.route='/rpc/course_document_access' and a.kind='resource' and (a.internal or v.sha256 ~ '^[0-9a-f]{64}$')
 and (c.manager or c.teacher or x.audience='all' or (c.client and x.audience='client') or (c.learner and x.audience='participants'))
 and (c.premium or (x.category='material' and d.kind='material' and not exists(select from private.course_attendance_evidence e where e.resource_id=x.id or e.version_id=v.id)
 and not exists(select from private.course_exam_documents e where e.version_id=v.id)))
 and not exists(select from private.deletion_operations op where op.status<>'completed' and (op.target_id in(x.id,v.id,c.id,d.id,d.owner_id,d.uploaded_by,c.organisation_id,x.created_by)
 or exists(select from jsonb_array_elements(op.scope) e where e->>'table'='private.course_resources')))"#,
    ),
    // Include in the installer's optional website attachment exclusion list.
    Projection::new(
        "access_file_exam_revisions",
        r#"select allowance.revision
 from private.access_file_keys a
 join private.course_exam_documents e on e.id=a.target and e.removed_at is null and e.audience='students'
 join private.learning_file_context c on c.id=e.run_id
 join private.course_exam_settings s on s.run_id=c.id and s.required
 join private.course_timed_exams t on t.run_id=c.id and t.published_at is null
 join private.course_exam_time_revisions allowance on allowance.run_id=c.id and allowance.participant_id=a.id
 where c.learner and c.premium and t.starts_at<=statement_timestamp() and a.route='/rpc/course_document_access' and a.kind='exam'"#,
    ),
    Projection::new(
        "access_file_exam_window",
        r#"select c.id,a.id actor,t.version,t.ends_at,allowance.revision,allowance.extra_minutes::integer
 from private.access_file_keys a
 join private.course_exam_documents e on e.id=a.target and e.removed_at is null and e.audience='students'
 join private.learning_file_context c on c.id=e.run_id
 join private.course_exam_settings s on s.run_id=c.id and s.required
 join private.course_timed_exams t on t.run_id=c.id and t.published_at is null
 join private.course_exam_time_revisions allowance on allowance.run_id=c.id and allowance.participant_id=a.id
 where allowance.revision=nullif(current_setting('luminovia.exam_revision',true),'')::integer
 and not exists(select from private.course_exam_time_revisions newer where newer.run_id=c.id
 and newer.participant_id=a.id and newer.revision>allowance.revision)
 and c.learner and c.premium and allowance.extra_minutes>0 and t.starts_at<=statement_timestamp() and a.route='/rpc/course_document_access' and a.kind='exam'"#,
    ),
    Projection::new(
        "access_file_exam",
        r#"select v.id,d.id document_id,v.original_name,v.object_path,v.sha256,v.mime_type
 from private.access_file_keys a join private.course_exam_documents e on e.id=a.target and e.removed_at is null
 join private.learning_file_context c on c.id=e.run_id and c.premium
 join public.document_versions v on v.id=e.version_id and v.status='clean' and v.sha256 is not null and v.mime_type='application/pdf'
 join public.documents d on d.id=v.document_id and d.deleted_at is null
 left join private.course_exam_settings settings on settings.run_id=c.id
 left join private.course_timed_exams t on t.run_id=c.id
 where a.route='/rpc/course_document_access' and a.kind='exam'
 and ((e.audience='exam_staff' and (c.manager or c.teacher))
 or (e.audience='students' and (c.manager or c.teacher or c.client or (c.learner and settings.required
 and (t.run_id is null or (t.published_at is null and statement_timestamp()>=t.starts_at
 and (statement_timestamp()<t.ends_at or exists(select from private.access_file_exam_window win
 where win.id=c.id and win.actor=a.id and win.version=t.version
 and win::text=current_setting('luminovia.exam_window_key',true)
 and statement_timestamp()<nullif(current_setting('luminovia.exam_window_end',true),'')::timestamptz))))
 and not exists(select from public.document_versions newer join private.course_exam_documents x on x.version_id=newer.id
 where newer.document_id=d.id and newer.version>v.version and x.run_id=c.id and x.audience='students')))))
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and (a.internal or (v.sha256 ~ '^[0-9a-f]{64}$' and nullif(btrim(v.scanner_version),'') is not null
 and not exists(select from private.support_attachments x where x.document_id=d.id)
 and not exists(select from private.accounting_customer_invoices x where x.document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes x where x.document_id=d.id)
 and ((e.audience='students' and settings.required and not exists(select from private.course_exam_documents x where x.version_id=v.id and x.audience='exam_staff'))
 or (e.audience='exam_staff' and d.kind='material' and not exists(select from private.academy_course_material_intake x
 join public.document_versions u on u.id=x.version_id where u.document_id=d.id and (x.purpose<>'exam_staff' or x.run_id<>c.id))
 and not exists(select from private.course_resources x join public.document_versions u on u.id=x.version_id where u.document_id=d.id and x.removed_at is null)
 and not exists(select from private.course_exam_documents x join public.document_versions u on u.id=x.version_id where u.document_id=d.id and (x.audience<>'exam_staff' or x.run_id<>c.id))))))"#,
    ),
    built_view!("access_file_scan", verified::scan()),
    Projection::new(
        "access_file_brand",
        r#"select b.name,b.short_name,b.theme_color,r.name release_name,r.short_name release_short_name,r.theme_color release_color
 from private.access_file_keys a cross join private.installation_identity i join private.installation_verified_licence l using(installation_id)
 cross join private.academy_public_branding b left join private.academy_pdf_release_brand r on r.installation_id=i.installation_id and r.release_commit=l.terms->>'release_commit'
 where a.route='/rpc/course_document_access' and a.kind in ('attendance','completion') and not a.internal and i.singleton and b.singleton"#,
    ),
    Projection::new(
        "access_file_completion",
        r#"select r.id,r.snapshot,r.created_at,r.academy_pdf_brand from private.access_file_keys a
 join private.course_completion_records r on r.id=a.target and r.revoked_at is null
 join private.learning_file_context c on c.id=r.run_id and c.premium and (c.manager or c.teacher or c.learner or c.client)
 where a.route='/rpc/course_document_access' and a.kind='completion' and (r.user_id=a.id or c.manager or
 ((c.teacher or c.client) and exists(select from public.course_enrolments e join public.profiles p on p.id=e.user_id and p.active
 join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active'
 where e.user_id=r.user_id and e.course_run_id=c.id and e.status in ('enrolled','completed'))))"#,
    ),
    Projection::new(
        "access_file_report",
        r#"select c.id,c.title,s.id session_id from private.access_file_keys a
 left join public.course_sessions s on s.id=a.target and ((a.internal and a.kind='attendance_session') or (not a.internal and a.kind='attendance'))
 join private.learning_file_context c on c.id=coalesce(s.course_run_id,a.target)
 where a.route='/rpc/course_document_access' and (c.manager or c.teacher or c.client)
 and (s.id is not null or (a.kind='attendance' and a.internal and c.premium))"#,
    ),
    Projection::new(
        "access_file_minutes",
        r#"select t.user_id,t.minutes from private.access_file_report r
 join private.course_attendance t on t.session_id=r.session_id join private.learning_file_context c on c.id=r.id
 join public.course_enrolments e on e.user_id=t.user_id and e.course_run_id=c.id and e.status in ('enrolled','completed')
 where c.manager or exists(select from public.profiles p join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active'
 where p.id=t.user_id and p.active)"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
        "access_file_lock_",
        "exists(select from private.access_file_retained_run)",
        &[
            (
                "actor",
                "id",
                "public.profiles",
                "id=auth.uid() and active",
                "select,update(id)",
            ),
            (
                "role",
                "user_id",
                "public.user_roles",
                "user_id=auth.uid() and role='admin'",
                "select,update(user_id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                "id in(select org from private.access_file_retained_run)",
                "select,update(id)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                "id in(select id from private.access_file_retained_run)",
                "select,update(id)",
            ),
        ],
    )?;
    c.install("access_file_","actor_id=auth.uid()",&[
 ("audit","actor_id,action,resource_id,details","public.audit_events",
 "(action='course.chat_inspected' and exists(select from private.access_file_chat f join private.access_file_keys a on a.org=f.organisation_id where f.run_id=resource_id and a.admin and a.internal))
 or (action='course.retained_file_download_authorized' and resource_id in(select run_id from private.access_file_retained))","insert")
 ])
}
