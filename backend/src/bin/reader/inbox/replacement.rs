use super::Projection;
// Only offers with a receipt for this account are candidates for a deep link.
pub(crate) const REPLACEMENTS: &[Projection] = &[
    Projection::new(
        "notice_replacements",
        r#"select o.id,j.title,o.status,c.status as assignment,j.status as job_status,
 j.lifecycle_version,o.job_version,auth.uid() in (c.lecturer_id,repl.lecturer_id) as involved,
 exists(select from private.reader_grants where permission='jobs.manage') as manager,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) as teacher,
 exists(select from private.reader_unblocked_jobs u where u.id=j.id) as unblocked,
 o.mode='open' or auth.uid()=any(o.invited_user_ids) as invited,
 exists(select from public.invoice_items it where it.claim_id=c.id) as invoiced,
 exists(select from public.job_claims own where own.job_id=j.id and own.lecturer_id=auth.uid() and own.status='confirmed') as assigned,
 exists(select from private.emergency_assignment_days e where e.source_claim_id=c.id) as emergency,
 exists(select from private.company_lecturer_decisions d join public.job_claims orig on orig.id=d.claim_id
 where orig.job_id=j.id and orig.lecturer_id=auth.uid() and d.decision='rejected' and d.rejection_released_at is null) as rejected
 from private.replacement_offers o join public.job_claims c on c.id=o.original_claim_id
 join public.jobs j on j.id=c.job_id left join public.job_claims repl on repl.id=o.replacement_claim_id
 where (current_setting('request.path',true) in ('/rpc/replacement_marketplace','/rpc/claim_replacement')
 and (auth.uid() in (c.lecturer_id,repl.lecturer_id) or exists(select from private.reader_grants where permission='jobs.manage')
 or (o.status='open' and (o.mode='open' or auth.uid()=any(o.invited_user_ids)) and exists(select from private.reader_teacher_jobs v where v.id=j.id))))
 or exists(select from private.notice_items n where n.resource_id=o.id and n.kind in ('replacement_available','replacement_completed'))"#,
    ),
    Projection::new(
        "notice_replacement_slots",
        r#"select o.id,s.starts_at,s.ends_at from private.notice_replacements o
 join private.replacement_offers src on src.id=o.id join public.job_claims c on c.id=src.original_claim_id
 join public.job_sessions s on s.job_id=c.job_id"#,
    ),
    Projection::new(
        "notice_busy",
        r#"select starts_at,ends_at from public.assignment_sessions where lecturer_id=auth.uid() and released_at is null
 union all select starts_at,ends_at from public.personal_events where user_id=auth.uid()
 union all select starts_at,ends_at from public.lecturer_availability where user_id=auth.uid() and kind='unavailable'"#,
    ),
    Projection::new(
        "notice_teacher",
        r#"select exists(select from private.lecturer_takeover_exemptions where lecturer_id=auth.uid()) as exempt,
 exists(select from public.documents d join public.document_versions v on v.document_id=d.id and v.id=d.current_version_id
 where d.owner_id=auth.uid() and d.kind='cv' and d.scope='personal' and d.deleted_at is null and d.status='clean' and v.status='clean') as cv"#,
    ),
    Projection::new(
        "notice_agreements",
        r#"select id,version,parent_contract_id,effective_from,expires_at,status,revoked_at
 from public.contracts where user_id=auth.uid()"#,
    ),
];
