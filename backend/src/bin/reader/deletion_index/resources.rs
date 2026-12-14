//! Registry keys select fixed relations. Subject restrictions come before
//! the administrative fallback, including for chats and personal records.
pub(super) const ROWS: &str = r#"select d.id,d.label from private.deletion_index_actor a cross join lateral (
 select p.id,p.display_name::text label from public.profiles p
 where a.kind='account' and a.roles and p.id<>a.id and (a.authority_rank=3 or
 (a.authority_rank>0 and not exists(select from public.user_roles u where u.user_id=p.id and
 (u.role in ('management','admin') or (a.authority_rank=1 and u.role in ('client','participant','guest','lecturer','senior_lecturer'))))))
 union all select e.id,null from public.personal_events e where a.kind='personal_event' and e.user_id=a.id
 union all select e.id,null from public.lecturer_availability e where a.kind='availability' and e.user_id=a.id
 union all select v.id,null from private.saved_job_views v where a.kind='saved_job_view' and v.user_id=a.id
 union all select c.id,null from public.contracts c where a.kind='contract' and a.contracts and (c.user_id=a.id or a.read_contracts)
 union all select i.id,null from public.invoices i where a.kind='invoice' and a.finance
 union all select p.id,null from public.payment_records p join public.invoices i on i.id=p.invoice_id where a.kind='payment' and a.finance
 union all select r.id,null from public.chat_rooms r where a.kind='chat_room'
 and r.id in(select id from private.reader_task_rooms)
 and (r.owner_id=a.id or (r.kind in ('participant_course','lecturer_course') and a.courses))
 union all select m.id,null from public.messages m join public.chat_rooms r on r.id=m.room_id
 where a.kind='message' and r.id in(select id from private.reader_task_rooms)
 and (m.sender_id=a.id or (r.kind<>'dm' and (r.owner_id=a.id or a.moderate)))
 union all select d.id,null from public.documents d
 where a.kind='document' and d.kind not in ('organisation_contract','portfolio_evidence','expense_receipt')
 and (d.owner_id=a.id or (
 a.manager and a.jobs and d.scope in ('job_before','job_after') and d.kind='material'
 and d.job_id in(select id from private.reader_visible_jobs)
 and exists(select from private.learning_file_documents f where f.id=d.id and f.unfenced and f.restorable and f.deleted_at is null)
 ))
 union all select j.id,j.title from public.jobs j where a.kind='job'
 and (a.manager or exists(select from private.reader_job_owners w join private.dashboard_memberships m
 on m.organisation_id=w.organisation_id where w.job_id=j.id))
 union all select c.id,c.name from public.organisation_contacts c where a.kind='organisation_contact' and (a.manager or a.companies)
 union all select r.id,t.title from public.course_runs r left join public.course_templates t on t.id=r.template_id
 where a.kind='course_run' and (a.manager or a.courses or exists(select from private.reader_deletion_courses d
 where d.id=r.id and d.kind='course_run' and d.organisation_id=r.organisation_id))
 union all select t.id,t.title from public.course_templates t
 where a.kind='course_template' and (a.manager or exists(select from private.reader_deletion_courses d
 where d.id=t.id and d.kind='course_template' and d.organisation_id=t.owner_organisation_id))
 union all select o.id,o.name from public.organisations o where a.kind='organisation' and a.manager
 union all select q.id,q.label_de from public.topics q where a.kind='topic' and a.manager
 union all select b.id,b.title from public.building_blocks b where a.kind='building_block' and a.manager
 union all select c.id,null from public.job_claims c where a.kind='assignment' and a.manager
 union all select s.id,null from public.course_sessions s where a.kind='course_session' and a.manager
 union all select w.id,null from public.wiki_pages w where a.kind='wiki_page' and a.manager
 union all select t.id,null from public.forum_threads t where a.kind='forum_thread' and a.manager
 union all select p.id,null from public.forum_posts p where a.kind='forum_post' and a.manager
 union all select c.id,null from private.resource_comments c where a.kind='resource_comment' and a.manager
 union all select c.id,null from public.course_reviews c where a.kind='course_review' and a.manager
 union all select n.id,null from private.portal_announcements n where a.kind='announcement' and a.manager
 union all select e.id,null from public.global_events e where a.kind='global_event' and a.manager
 ) d where a.route='/rpc/deletion_resources'"#;
