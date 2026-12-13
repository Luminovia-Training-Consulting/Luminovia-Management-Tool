use super::Projection;
pub(crate) const GENERAL: &[Projection] = &[
    Projection::new(
        "notice_invites",
        r#"select e.id,e.ends_at from private.invite_events e join private.invite_roster r on r.event_id=e.id where r.recipient_id=auth.uid() and not r.withdrawn"#,
    ),
    Projection::new(
        "notice_invoices",
        r#"select i.id,i.number,i.status,i.user_id=a.id as mine
 from public.invoices i cross join private.notice_actor a where a.edition='internal' and not a.participant
 and (i.user_id=a.id or (i.status='submitted' and exists(select from private.reader_grants where permission='finance.manage')))"#,
    ),
    Projection::new(
        "notice_contacts",
        r#"select m.organisation_id from public.client_organisation_memberships m
 join public.organisations o on o.id=m.organisation_id and o.archived_at is null
 join private.notice_actor a on a.id=m.user_id and a.edition='internal'
 where m.removed_at is null and exists(select from private.reader_roles where role='client')"#,
    ),
    Projection::new(
        "notice_orders",
        r#"select n.id,x.id as request_id,x.payload->>'title' as request_title,
 j.title as job_title,linked.id as linked_id,j.status as job_status,c.status as assignment_status
 from private.customer_order_receipts r join private.notice_items n on n.id=r.notification_id
 join private.notice_contacts m on m.organisation_id=r.organisation_id
 join auth.users u on u.id=auth.uid() and u.email_confirmed_at is not null
 left join private.client_course_requests x on x.id=r.request_id
 left join public.job_claims c on c.id=r.claim_id left join public.jobs j on j.id=c.job_id
 left join private.reader_job_owners owner on owner.job_id=j.id
 left join private.client_course_requests linked on linked.job_id=j.id and linked.organisation_id=r.organisation_id
 where r.organisation_id=coalesce(x.organisation_id,owner.organisation_id)
 and length(u.email)<=254 and u.email ~ '^[^[:space:]<>@,;]+@[^[:space:]<>@,;]+\.[^[:space:]<>@,;]+$'"#,
    ),
    Projection::new(
        "notice_contracts",
        r#"select id,title from public.contracts where user_id=auth.uid()"#,
    ),
    Projection::new(
        "notice_announcements",
        r#"select r.id,r.title_en,r.title_de,r.starts_at,r.ends_at
 from private.announcement_revisions r join private.portal_announcements a on a.published_revision_id=r.id
 where a.archived_at is null and exists(select from private.announcement_publications p where p.revision_id=r.id)
 and (r.audience_roles='{}' or exists(select from private.reader_roles where role=any(r.audience_roles)))"#,
    ),
    Projection::new(
        "notice_topics",
        r#"select t.id,t.label_en,t.label_de,l.valid_until from public.lecturer_topics l
 join public.topics t on t.id=l.topic_id where l.user_id=auth.uid() and l.verified and l.valid_until is not null"#,
    ),
    Projection::new(
        "notice_support",
        r#"select id,title from private.support_tickets where requester_id=auth.uid()
 or exists(select from private.reader_grants where permission='support.manage')"#,
    ),
    Projection::new(
        "notice_forum",
        r#"select id,title from public.forum_threads where (select staff from private.personal_capabilities)
 and (not archived or owner_id=auth.uid() or exists(select from private.reader_grants where permission='forum.moderate'))"#,
    ),
    Projection::new(
        "notice_tasks",
        r#"select t.id,t.title,exists(select from private.training_control_escalations x where x.task_id=t.id) as escalation
 from private.work_visible t"#,
    ),
    Projection::new(
        "notice_preparation",
        r#"select t.id,t.course_run_id,t.title from private.course_readiness_tasks t
 join private.readiness_runs r on r.id=t.course_run_id where t.archived_at is null and t.responsible_user_id=auth.uid()"#,
    ),
    Projection::new(
        "notice_timesheets",
        r#"select t.id,j.title,t.starts_at,p.time_zone from private.teaching_timesheets t
 join public.assignment_sessions s on s.id=t.session_id join public.job_claims c on c.id=s.claim_id
 join public.jobs j on j.id=c.job_id join public.profiles p on p.id=auth.uid()
 where t.lecturer_id=p.id or exists(select from private.reader_grants where permission='finance.manage')"#,
    ),
    Projection::new(
        "notice_delivery",
        r#"select e.id,s.id as session_id,j.title from private.delivery_events e
 join public.assignment_sessions s on s.id=e.session_id join public.job_claims c on c.id=s.claim_id
 join public.jobs j on j.id=c.job_id left join public.course_runs r on r.id=j.course_run_id
 join private.delivery_records d on d.session_id=s.id where c.lecturer_id=auth.uid()
 or exists(select from private.reader_grants where permission in ('courses.manage','finance.manage'))
 or (d.status='confirmed' and exists(select from private.notice_contacts m where m.organisation_id=r.organisation_id))"#,
    ),
];
