use super::Projection;
// An old receipt alone never grants access to the job or company.
pub(crate) const ASSIGNMENTS: &[Projection] = &[
    Projection::new(
        "notice_enquiries",
        r#"select id from private.website_enquiries where exists(select from private.reader_grants where permission='organisations.manage')"#,
    ),
    Projection::new(
        "notice_jobs",
        r#"select j.id,j.status,j.title,j.course_run_id,j.claim_deadline,j.urgent_reopened_at,
 exists(select from private.reader_unblocked_jobs u where u.id=j.id) as unblocked,
 exists(select from private.job_waitlist w where w.job_id=j.id and w.user_id=auth.uid()) as waiting
 from public.jobs j join private.reader_visible_jobs v on v.id=j.id"#,
    ),
    Projection::new(
        "notice_job_access",
        r#"select distinct n.resource_id as id from private.notice_items n
 join private.reader_unblocked_jobs u on u.id=n.resource_id where n.kind in ('job_matching','job_reopened','job_waitlist_available')"#,
    ),
    Projection::new(
        "notice_claim_facts",
        r#"select c.id,c.job_id,j.title,c.status,
 exists(select from private.reader_visible_jobs v where v.id=c.job_id) as visible,
 exists(select from public.claim_events ev where ev.claim_id=c.id and ev.event_type='substituted_out') as replaced,
 a.claim_id as appeal,a.decision,a.decision_reason
 from public.job_claims c join public.jobs j on j.id=c.job_id
 left join private.assignment_removal_appeals a on a.claim_id=c.id where c.lecturer_id=auth.uid()"#,
    ),
    Projection::new(
        "notice_removal_keys",
        r#"select e.resource_id claim_id,e.id,e.created_at from public.audit_events e
 join public.job_claims c on c.id=e.resource_id
 where c.lecturer_id=auth.uid() and c.status='cancelled' and e.action='claim.cancelled'
 and nullif(btrim(e.details->>'reason'),'') is not null"#,
    ),
    Projection::new(
        "notice_removal_details",
        r#"select k.claim_id,k.id,e.details->>'reason' reason,e.actor_id<>auth.uid() appealable
 from private.notice_removal_keys k join public.audit_events e on e.id=k.id
 where not exists(select from private.notice_removal_keys newer
 where newer.claim_id=k.claim_id and (newer.created_at,newer.id)>(k.created_at,k.id))"#,
    ),
    Projection::new(
        "notice_sessions",
        r#"select s.id,c.job_id,c.title from public.assignment_sessions s
 join private.notice_claim_facts c on c.id=s.claim_id and c.visible where c.status='confirmed' and s.released_at is null"#,
    ),
    Projection::new(
        "notice_appeals",
        r#"select a.claim_id as id,j.title from private.assignment_removal_appeals a
 join public.job_claims c on c.id=a.claim_id join public.jobs j on j.id=c.job_id where a.decision is null
 and exists(select from private.reader_grants where permission='jobs.manage')"#,
    ),
    Projection::new(
        "notice_substitutions",
        r#"select s.id,s.quote->>'title' as title,s.expires_at,s.status
 from private.job_substitutions s join public.job_claims c on c.id=s.original_claim_id where
 auth.uid() in (s.target_user_id,s.proposed_by,c.lecturer_id) or exists(select from private.reader_grants where permission='jobs.manage')"#,
    ),
    Projection::new(
        "notice_partial",
        r#"select s.id,j.id as job_id,j.title from private.partial_teaching_replacements s
 join public.job_claims c on c.id=s.source_claim_id join public.jobs j on j.id=c.job_id
 where c.lecturer_id=auth.uid() or exists(select from private.reader_grants where permission='jobs.manage')"#,
    ),
    Projection::new(
        "notice_withdrawals",
        r#"select w.id,j.id as job_id,j.title from private.assignment_withdrawals w
 join public.job_claims c on c.id=w.claim_id join private.notice_jobs j on j.id=c.job_id
 where w.lecturer_id=auth.uid() or exists(select from private.reader_grants where permission='jobs.manage')"#,
    ),
    Projection::new(
        "notice_changes",
        r#"select r.id,r.original->>'title' as title from private.assignment_change_requests r
 join public.job_claims c on c.id=r.claim_id join public.jobs j on j.id=c.job_id left join public.course_runs run on run.id=j.course_run_id
 left join private.claim_revenue_ledger l on l.claim_id=c.id left join private.notice_contacts m on m.organisation_id=coalesce(l.organisation_id,run.organisation_id)
 where (r.requester_id=auth.uid() and m.organisation_id is not null and
 (r.company_review_patch is null or r.company_review_organisation_id=m.organisation_id))
 or (r.company_review_patch is null and c.lecturer_id=auth.uid() and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')))
 or (exists(select from private.reader_grants where permission='jobs.manage') and
 (r.company_review_patch is null or exists(select from private.reader_roles where role in ('admin','owner','management'))))"#,
    ),
    Projection::new(
        "notice_offers",
        r#"select j.id,j.title,j.status,j.claim_deadline,j.urgent_reopened_at,r.id as run_id,
 r.teaching_language,p.teaching_languages as languages,m.teaching_languages as required,m.qualification_topics::text[] as qualifications,
 m.document_evidence_required as evidence,
 exists(select from private.lecturer_takeover_exemptions x where x.lecturer_id=auth.uid()) as exempt
 from private.notice_jobs j join public.jobs job on job.id=j.id
 join private.course_offer_mail_publications b on b.job_id=j.id and b.portal_notice
 join public.course_runs r on r.id=j.course_run_id and r.archived_at is null
 join private.notification_preferences u on u.user_id=auth.uid() and u.job_updates
 left join private.lecturer_matching_preferences p on p.user_id=u.user_id
 left join private.job_matching_requirements m on m.job_id=j.id
 where j.unblocked and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and (not (job.company_internal or r.own_lecturers_only) or exists(select from private.company_lecturers t
 where t.organisation_id=r.organisation_id and t.lecturer_id=auth.uid()))"#,
    ),
    Projection::new(
        "notice_offer_slots",
        r#"select j.id,s.course_session_id as slot,s.starts_at,s.ends_at
 from private.notice_offers j join public.job_sessions s on s.job_id=j.id"#,
    ),
    Projection::new(
        "notice_offer_plan",
        r#"select j.id,c.id as slot,c.starts_at,c.ends_at
 from private.notice_offers j join public.course_sessions c on c.course_run_id=j.run_id"#,
    ),
    Projection::new(
        "notice_offer_requirements",
        r#"select req.job_id as id,req.topic_id from private.notice_offers j join public.job_requirements req on req.job_id=j.id"#,
    ),
    Projection::new(
        "notice_taxonomy",
        r#"select id,parent_id,archived_at from public.topics where exists(select from private.notice_offers) or exists(select from private.reader_identity where operational)"#,
    ),
    Projection::new(
        "notice_credentials",
        r#"select t.topic_id,t.verified,t.valid_until,
 exists(select from private.qualification_states s join private.qualification_events a on a.user_id=s.user_id and a.topic_id=s.topic_id
 and a.version=s.version and a.evidence_id=s.evidence_id and a.action='attest' and a.verified and a.basis='document_evidence'
 join private.qualification_evidence e on e.id=s.evidence_id and e.withdrawn_at is null
 join public.document_versions v on v.id=e.document_version_id and v.status='clean' and v.sha256=e.sha256
 join public.documents d on d.id=v.document_id and d.deleted_at is null and d.owner_id=t.user_id and d.kind='certificate' and d.scope='personal'
 where s.user_id=t.user_id and s.topic_id=t.topic_id) as evidence from public.lecturer_topics t where t.user_id=auth.uid()"#,
    ),
];
