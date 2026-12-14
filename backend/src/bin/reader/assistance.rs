//! Scope every ticket, message, linked resource and current announcement to its reader.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "assist_actor",
        r#"select i.id,
 exists(select from private.reader_grants where permission='support.manage') support,
 exists(select from private.reader_grants where permission='announcements.manage') announcements,
 exists(select from private.reader_grants where permission='courses.manage') courses,
 exists(select from private.reader_grants where permission='organisations.manage') companies
 from private.reader_identity i where i.operational"#,
    ),
    Projection::new(
        "assist_notices",
        r#"select r.id,r.announcement_id,r.revision,r.title_de,r.title_en,r.body_de,r.body_en,r.important,r.starts_at,r.ends_at,r.time_zone,p.published_at,ack.acknowledged_at
 from private.portal_announcements a join private.announcement_revisions r on r.id=a.published_revision_id
 join private.announcement_publications p on p.revision_id=r.id
 left join private.announcement_acknowledgements ack on ack.revision_id=r.id and ack.user_id=auth.uid()
 where exists(select from private.assist_actor) and a.archived_at is null and r.starts_at<=now() and now()<r.ends_at
 and (cardinality(r.audience_roles)=0 or exists(select from private.reader_roles where role=any(r.audience_roles)))"#,
    ),
    Projection::new(
        "assist_admin",
        "select id,version,archived_at,updated_at,draft_revision_id,published_revision_id from private.portal_announcements where (select announcements from private.assist_actor)",
    ),
    Projection::new(
        "assist_revisions",
        "select r.id,r.announcement_id,r.revision,r.title_de,r.title_en,r.body_de,r.body_en,r.important,r.audience_roles,r.starts_at,r.ends_at,r.time_zone,r.created_by,r.created_at from private.announcement_revisions r join private.assist_admin a on a.id=r.announcement_id where r.id in (a.draft_revision_id,a.published_revision_id)",
    ),
    Projection::new(
        "assist_publications",
        "select p.revision_id,p.published_at from private.announcement_publications p join private.assist_admin a on a.published_revision_id=p.revision_id",
    ),
    Projection::new(
        "assist_recipients",
        r#"select p.id,r.id revision_id from public.profiles p cross join private.assist_revisions r join private.assist_publications b on b.revision_id=r.id
 where p.active and r.important and current_setting('request.path',true)='/rpc/manage_announcement'
 and (cardinality(r.audience_roles)=0 or exists(select from public.user_roles u where u.user_id=p.id and u.role=any(r.audience_roles)))"#,
    ),
    Projection::new(
        "assist_organisations",
        "select o.id,o.name label from public.organisations o cross join private.assist_actor a where a.companies or o.id in(select organisation_id from private.dashboard_memberships)",
    ),
    Projection::new(
        "assist_claims",
        "select c.id,j.title label,c.created_at,c.lecturer_id=a.id mine from public.job_claims c join public.jobs j on j.id=c.job_id cross join private.assist_actor a where c.lecturer_id=a.id or a.courses",
    ),
    // A participant-only account cannot be an operational support actor.
    Projection::new(
        "assist_courses",
        r#"select r.id,t.title label,r.created_at from public.course_runs r join public.course_templates t on t.id=r.template_id cross join private.assist_actor a cross join private.installation_identity i
 where a.courses or r.organisation_id in(select organisation_id from private.reader_lms_clients)
 or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and (exists(select from public.jobs j join public.job_claims c on c.job_id=j.id where j.course_run_id=r.id and c.lecturer_id=a.id and c.status='confirmed'
 and (i.edition='internal' or exists(select from private.academy_course_instructors x where x.course_id=r.id and x.claim_id=c.id and x.instructor_id=a.id and x.released_at is null)))
 or (i.edition<>'internal' and r.published and r.archived_at is null
 and (r.teaching_language is null or exists(select from private.lecturer_matching_preferences m where m.user_id=a.id and r.teaching_language=any(m.teaching_languages)))
 and not exists(select from public.jobs j join public.job_claims c on c.job_id=j.id where j.course_run_id=r.id and c.status='confirmed')
 and (with recursive selected(topic_id,offer) as (
 select q.topic_id,true from public.jobs j join public.job_requirements q on q.job_id=j.id where j.course_run_id=r.id and j.status='published'
 union select q.topic_id,true from public.course_template_topics q where q.template_id=r.template_id
 union select q.topic_id,false from public.lecturer_topics q join public.topics t on t.id=q.topic_id where q.user_id=a.id and t.archived_at is null),
 tree(topic_id,offer,ancestor) as (select topic_id,offer,topic_id from selected union select d.topic_id,d.offer,t.parent_id from tree d join public.topics t on t.id=d.ancestor where t.parent_id is not null),
 areas as (select topic_id,offer,coalesce(min(case ancestor when 'fbb0c720-bcdf-4c96-aac4-16931325ba01' then 1 when 'fbb0c720-bcdf-4c96-aac4-16931325ba02' then 2 else 3 end),3) area from tree group by topic_id,offer)
 select not exists(select from selected where offer) or exists(select from areas x join areas y using(area) where x.offer and not y.offer)))))"#,
    ),
    Projection::new(
        "assist_staff",
        r#"select p.id,p.display_name name from public.profiles p where p.active and (select support from private.assist_actor) and exists(select from public.user_roles u join public.role_permissions rp on rp.role=u.role where u.user_id=p.id and rp.permission='support.manage')"#,
    ),
    Projection::new(
        "assist_tickets",
        r#"select t.id,t.title,t.description,t.category,t.status,t.priority,t.version,t.created_at,t.updated_at,t.resolved_at,t.closed_at,
 p.display_name requester_name,t.assigned_to,s.display_name assigned_name,a.support can_manage,t.requester_id=a.id mine,
 c.id course_run_id,j.id claim_id,o.id organisation_id
 from private.support_tickets t join public.profiles p on p.id=t.requester_id left join public.profiles s on s.id=t.assigned_to
 cross join private.assist_actor a left join private.assist_courses c on c.id=t.course_run_id left join private.assist_claims j on j.id=t.claim_id and (j.mine or a.support)
 left join private.assist_organisations o on o.id=t.organisation_id where t.requester_id=a.id or a.support"#,
    ),
    Projection::new(
        "assist_messages",
        "select m.ticket_id,m.id,p.display_name author_name,m.body,m.internal,m.created_at from private.support_messages m join private.assist_tickets t on t.id=m.ticket_id join public.profiles p on p.id=m.author_id where not m.internal or t.can_manage",
    ),
    Projection::new(
        "assist_events",
        "select e.ticket_id,e.id,p.display_name actor_name,e.action,e.reason,e.previous_status,e.new_status,e.created_at from private.support_events e join private.assist_tickets t on t.id=e.ticket_id join public.profiles p on p.id=e.actor_id where not e.internal or t.can_manage",
    ),
    Projection::new(
        "assist_files",
        "select x.ticket_id,x.id,x.document_id,x.version_id,v.original_name name,x.internal,x.created_at from private.support_attachments x join private.assist_tickets t on t.id=x.ticket_id join public.document_versions v on v.id=x.version_id where not x.internal or t.can_manage",
    ),
    Projection::new(
        "assist_report",
        "select category,status,created_at,resolved_at from private.support_tickets where (select support from private.assist_actor)",
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("assist_lock_","current_setting('request.path',true) in ('/rpc/manage_announcement','/rpc/acknowledge_announcement','/rpc/create_support_ticket','/rpc/update_support_ticket') and exists(select from private.assist_actor)",&[
 ("account","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("audit","actor_id,action,resource_id","public.audit_events","actor_id=auth.uid() and ((action in ('announcement.draft_saved','announcement.published','announcement.archived','announcement.recovered') and resource_id in(select id from private.assist_admin)) or (action in ('support.created','support.reply','support.internal_note','support.status','support.reopen','support.priority','support.assign','support.links','support.attach') and resource_id in(select id from private.assist_tickets)))","insert")
 ])?;
    c.install("assist_ack_","current_setting('request.path',true)='/rpc/acknowledge_announcement'",&[
 ("current","published_revision_id","private.portal_announcements","published_revision_id in(select id from private.assist_notices)","select,update(published_revision_id)"),
 ("receipts","user_id,revision_id,acknowledged_at","private.announcement_acknowledgements","user_id=auth.uid() and revision_id in(select id from private.assist_notices)","select,insert(user_id,revision_id)"),
 ("messages","resource_id,read_at","public.notifications","user_id=auth.uid() and kind='portal_announcement' and resource_id in(select id from private.assist_notices)","select,update(read_at)")
 ])?;
    c.install("assist_edit_","current_setting('request.path',true)='/rpc/manage_announcement' and (select announcements from private.assist_actor)",&[
 ("notices","id,version,created_by,draft_revision_id,published_revision_id,updated_at,archived_at","private.portal_announcements","true","select,insert(created_by),update(version,draft_revision_id,published_revision_id,updated_at,archived_at)"),
 ("revisions","id,announcement_id,revision,title_de,title_en,body_de,body_en,important,audience_roles,starts_at,ends_at,time_zone,created_by","private.announcement_revisions","created_by=auth.uid()","select(id),insert(announcement_id,revision,title_de,title_en,body_de,body_en,important,audience_roles,starts_at,ends_at,time_zone,created_by)"),
 ("publications","revision_id,published_by","private.announcement_publications","published_by=auth.uid() and revision_id in(select draft_revision_id from private.assist_admin where archived_at is null)","insert"),
 ("notifications","user_id,kind,resource_id,id,created_at","public.notifications","kind='portal_announcement' and (user_id,resource_id) in(select id,revision_id from private.assist_recipients)","select(id,created_at),insert(user_id,kind,resource_id)"),
 ("requests","actor_id,request_id,payload,result","private.announcement_requests","actor_id=auth.uid()","select,insert")
 ])?;
    support_commands(c)
}

fn support_commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("assist_write_","current_setting('request.path',true) in ('/rpc/create_support_ticket','/rpc/update_support_ticket') and exists(select from private.assist_actor)",&[
 ("requests","actor_id,request_id,signature,ticket_id,created_at","private.support_requests","actor_id=auth.uid()","select,insert"),
 ("tickets","id,requester_id,title,description,category,course_run_id,claim_id,organisation_id,created_at","private.support_tickets","requester_id=auth.uid()","select(id,created_at),insert(requester_id,title,description,category,course_run_id,claim_id,organisation_id)"),
 ("events","ticket_id,actor_id,action,reason,previous_status,new_status,internal","private.support_events","actor_id=auth.uid() and ticket_id in(select id from private.assist_tickets where not internal or can_manage)","insert"),
 ("staff","id","public.profiles","active and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role where u.user_id=profiles.id and r.permission='support.manage')","select"),
 ("alerts","user_id,kind,resource_id,created_at,read_at","public.notifications","kind='support_update' and user_id<>auth.uid() and resource_id in(select id from private.assist_tickets) and (user_id in(select id from private.assist_write_staff) or exists(select from private.support_tickets t where t.id=notifications.resource_id and t.requester_id=notifications.user_id))","select,insert(user_id,kind,resource_id),update(created_at,read_at)")
 ])?;
    c.install("assist_update_","current_setting('request.path',true)='/rpc/update_support_ticket' and exists(select from private.assist_actor)",&[
 ("ticket","id,requester_id,status,priority,version,assigned_to,updated_at,closed_at,resolved_at,course_run_id,claim_id,organisation_id","private.support_tickets","id=nullif(current_setting('luminovia.support_ticket',true),'')::uuid and (requester_id=auth.uid() or (select support from private.assist_actor))","select,update(version,updated_at)"),
 ("manager","id,priority,assigned_to,course_run_id,claim_id,organisation_id","private.support_tickets","id in(select id from private.assist_update_ticket) and (select support from private.assist_actor)","select,update(priority,assigned_to,course_run_id,claim_id,organisation_id)"),
 ("status","id,status,resolved_at,closed_at","private.support_tickets","id in(select id from private.assist_update_ticket)","select,update(status,resolved_at,closed_at)"),
 ("messages","ticket_id,author_id,body,internal","private.support_messages","author_id=auth.uid() and ticket_id in(select id from private.assist_update_ticket) and (not internal or (select support from private.assist_actor))","insert"),
 ("documents","id,current_version_id","public.documents","owner_id=auth.uid() and uploaded_by=auth.uid() and scope='personal' and kind='material' and status='clean' and deleted_at is null and not exists(select from private.course_resources r join public.document_versions v on v.id=r.version_id where v.document_id=documents.id)","select,update(id)"),
 ("versions","id,document_id,status,sha256,version","public.document_versions","document_id in(select id from private.assist_update_documents)","select"),
 ("files","ticket_id,document_id,version_id,attached_by,internal","private.support_attachments","attached_by=auth.uid() and ticket_id in(select id from private.assist_update_ticket) and (not internal or (select support from private.assist_actor)) and (document_id,version_id) in(select id,current_version_id from private.assist_update_documents)","insert")
 ])
}
