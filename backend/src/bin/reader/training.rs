//! Management-only inputs. Filter each data domain by its own permission.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "training_actor",
        r#"select a.time_zone,a.gross,exists(select from private.reader_grants where permission='courses.manage') as courses,
 exists(select from private.reader_grants where permission='availability.read_shared') as capacity from private.analytics_actor a where a.jobs"#,
    ),
    Projection::new(
        "training_shares",
        r#"select s.id,s.user_id,p.display_name,s.starts_at,s.ends_at,s.kind
 from public.lecturer_availability s join public.profiles p on p.id=s.user_id and p.active
 where s.share_with_management and exists(select from private.training_actor where capacity)
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))"#,
    ),
    Projection::new(
        "training_booked",
        r#"select s.lecturer_id,s.starts_at,s.ends_at from public.assignment_sessions s
 join public.job_claims c on c.id=s.claim_id and c.status='confirmed'
 where s.released_at is null and exists(select from private.training_shares a where a.user_id=s.lecturer_id
 and a.kind='available' and a.starts_at<s.ends_at and a.ends_at>s.starts_at)"#,
    ),
    Projection::new(
        "training_receivables",
        r#"select i.id,i.number,i.total_amount,i.currency,i.issued_on,i.due_on,i.organisation_id,o.name
 from private.settlement_invoices i join public.organisations o on o.id=i.organisation_id
 where i.gross and exists(select from private.training_actor where gross)"#,
    ),
    Projection::new(
        "training_runs",
        r#"select r.id,r.organisation_id,o.name,r.template_id,t.title,r.time_zone,r.venue,r.delivery_type
 from public.course_runs r join public.course_templates t on t.id=r.template_id
 left join public.organisations o on o.id=r.organisation_id
 where r.archived_at is null and exists(select from private.training_actor where courses)
 and (r.published or exists(select from public.jobs j where j.course_run_id=r.id and j.status in ('published','filled')))"#,
    ),
    Projection::new(
        "training_topics",
        r#"select r.id as run_id,t.id,t.label_de,t.label_en from private.training_runs r
 join public.course_template_topics l on l.template_id=r.template_id join public.topics t on t.id=l.topic_id"#,
    ),
    Projection::new(
        "readiness_runs",
        r#"select r.id,r.organisation_id,t.title,r.time_zone,r.venue,r.delivery_type,
 case when exists(select from private.reader_customer_runs cr where cr.id=r.id) then o.name end as organisation_name
 from public.course_runs r join public.course_templates t on t.id=r.template_id
 left join public.organisations o on o.id=r.organisation_id
 where r.archived_at is null and (select operational from private.reader_identity) and (exists(select from private.reader_grants where permission='courses.manage')
 or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) and exists(select from public.jobs j join public.job_claims c on c.job_id=j.id
 where j.course_run_id=r.id and c.lecturer_id=auth.uid() and c.status='confirmed')))"#,
    ),
    Projection::new(
        "readiness_next_jobs",
        r#"select j.id as job_id,r.id as run_id,s.ends_at
 from private.readiness_runs r join public.jobs j on j.course_run_id=r.id
 join public.job_claims c on c.job_id=j.id and c.lecturer_id=auth.uid() and c.status='confirmed'
 join public.assignment_sessions s on s.claim_id=c.id and s.released_at is null
 where exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) and exists(select from private.reader_visible_jobs vj where vj.id=j.id)
 and exists(select from private.installation_identity where edition='internal')"#,
    ),
    Projection::new(
        "training_slots",
        r#"select r.id as run_id,s.id,s.starts_at,s.ends_at from private.readiness_runs r
 join public.course_sessions s on s.course_run_id=r.id"#,
    ),
    Projection::new(
        "training_positions",
        r#"select j.id,j.course_run_id as run_id,j.capacity,s.course_session_id,s.starts_at,s.ends_at,
 exists(select from public.job_claims c join private.partial_teaching_replacements h on h.replacement_claim_id=c.id where c.job_id=j.id) as cover
 from public.jobs j join public.job_sessions s on s.job_id=j.id
 join private.training_runs r on r.id=j.course_run_id where j.status in ('published','filled')"#,
    ),
    Projection::new(
        "training_allocations",
        r#"select j.course_run_id as run_id,j.id as job_id,c.id as claim_id,c.lecturer_id,
 s.id,s.starts_at,s.ends_at,exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer')) as teacher
 from private.readiness_runs r join public.jobs j on j.course_run_id=r.id and j.status<>'archived'
 join public.job_claims c on c.job_id=j.id and c.status='confirmed'
 join public.profiles p on p.id=c.lecturer_id and p.active
 join public.assignment_sessions s on s.claim_id=c.id and s.released_at is null
 where exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))
 or (exists(select from public.user_roles u where u.user_id=p.id and u.role='admin')
 and exists(select from public.user_roles u join public.role_permissions x on x.role=u.role
 where u.user_id=p.id and x.permission='jobs.manage'))"#,
    ),
    Projection::new(
        "training_staff_slots",
        r#"select j.course_run_id as run_id,j.id as job_id,s.course_session_id,s.starts_at,s.ends_at
 from private.readiness_runs r join public.jobs j on j.course_run_id=r.id and j.status<>'archived'
 join public.job_sessions s on s.job_id=j.id"#,
    ),
    Projection::new(
        "training_receipts",
        r#"select a.run_id,a.issue,a.fingerprint from private.training_control_acknowledgements a
 join private.training_runs r on r.id=a.run_id where a.actor_id=auth.uid()"#,
    ),
    Projection::new(
        "training_escalations",
        r#"select e.run_id,e.issue,e.fingerprint,t.id,t.state,t.due_at,t.created_at,t.display_name
 from private.training_control_escalations e join private.training_runs r on r.id=e.run_id
 join private.work_visible t on t.id=e.task_id and t.scope='operations'
 where t.state in ('open','doing','done')"#,
    ),
    Projection::new(
        "training_settings",
        r#"select r.id as run_id,r.time_zone,r.venue,r.delivery_type,
 s.preparation_deadline,s.meeting_url,s.confirmed_schedule,s.confirmed_staffing,l.company_platform,l.url,d.defaults,d.overrides_enabled,
 e.required,e.without_exam_version,e.version,
 exists(select from private.course_text_exam_versions t where t.run_id=r.id) as written,
 exists(select from private.course_timed_exams t where t.run_id=r.id) as timed,
 exists(select from private.course_exam_documents x join public.document_versions v on v.id=x.version_id
 join public.documents doc on doc.id=v.document_id
 where x.run_id=r.id and x.removed_at is null and x.audience='students'
 and v.status='clean' and v.sha256 is not null and v.mime_type='application/pdf' and doc.deleted_at is null
 and not exists(select from public.document_versions successor join private.course_exam_documents later
 on later.version_id=successor.id and later.run_id=r.id and later.audience='students'
 where successor.document_id=v.document_id and successor.version>v.version)) as paper
 from private.readiness_runs r left join private.course_readiness_settings s on s.course_run_id=r.id
 left join private.course_meeting_links l on l.course_run_id=r.id left join private.training_course_delivery d on d.course_run_id=r.id
 left join private.course_exam_settings e on e.run_id=r.id"#,
    ),
    Projection::new(
        "training_overrides",
        r#"select s.run_id,s.id,o.config from private.training_slots s
 join private.training_session_delivery o on o.course_session_id=s.id"#,
    ),
    Projection::new(
        "training_contacts",
        r#"select r.id as run_id,c.id,c.name,c.email,c.phone,w.contact_id as own_id,
 d.organisation_id as configured,d.contact_id as default_id from private.readiness_runs r
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 join public.organisation_contacts c on c.organisation_id=o.id and c.archived_at is null
 left join private.course_workspace_settings w on w.run_id=r.id
 left join private.company_dispatch_settings d on d.organisation_id=o.id"#,
    ),
    Projection::new(
        "training_prepared",
        r#"select r.id as run_id,p.lecturer_id,p.teaching_day,p.schedule_key
 from private.readiness_runs r join private.course_prepared_days p on p.course_run_id=r.id"#,
    ),
    Projection::new(
        "training_access_checks",
        r#"select r.id as run_id,p.lecturer_id,p.access_key
 from private.readiness_runs r join private.course_access_preparation p on p.course_run_id=r.id"#,
    ),
    Projection::new(
        "training_outlines",
        r#"select r.id as run_id,t.lecturer_id
 from private.readiness_runs r join private.course_teaching_outlines t on t.course_run_id=r.id
 join public.document_versions v on v.id=t.version_id and v.uploaded_by=t.lecturer_id
 join public.documents d on d.id=v.document_id and d.scope='personal' and d.kind='material'
 where d.owner_id=t.lecturer_id and d.uploaded_by=t.lecturer_id and d.deleted_at is null
 and v.status='clean' and v.sha256 ~ '^[0-9a-f]{64}$'
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
 or (op.status<>'completed' and ((op.kind='account' and op.target_id in (d.owner_id,d.uploaded_by))
 or (op.kind='job' and op.target_id=d.job_id) or (op.kind='chat_room' and op.target_id=d.room_id))))
 and not exists(select from public.document_versions dv join private.deletion_storage_fences fence
 on fence.path=dv.object_path and fence.bucket in ('portal-clean','portal-quarantine') where dv.document_id=d.id)
 and not exists(select from private.company_invoice_intakes where document_id=d.id and status='pending')
 and not exists(select from private.support_attachments where document_id=d.id)
 and not exists(select from private.accounting_customer_invoices where document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes where document_id=d.id)
 and (exists(select from private.installation_identity where edition='internal')
 or (not exists(select from private.course_exam_documents x join public.document_versions dv on dv.id=x.version_id where dv.document_id=d.id)
 and not exists(select from private.academy_course_material_intake x join public.document_versions dv on dv.id=x.version_id
 where x.purpose in ('student_exam','exam_staff','attendance_evidence') and dv.document_id=d.id)))"#,
    ),
];
