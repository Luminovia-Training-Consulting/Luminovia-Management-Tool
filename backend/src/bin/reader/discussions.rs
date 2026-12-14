//! Course chat has distinct read-only company access and active poster
//! membership. Inspection is a separate, audited administrative path.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "discussion_actor",
        r#"select a.id,a.participant,a.operational,i.edition='internal' internal,
 i.edition='internal' or statement_timestamp()<i.expires_at writable,
 exists(select from private.reader_roles u where u.role='admin' and (i.edition='internal' or
 (exists(select from auth.users x where x.id=a.id and x.email_confirmed_at is not null)
 and exists(select from public.role_permissions p where p.role=u.role and p.permission='courses.manage')))) admin,
 current_setting('request.path',true) route,
 nullif(current_setting('luminovia.discussion_run',true),'')::uuid run_key,
 nullif(current_setting('luminovia.discussion_room',true),'')::uuid room_key,
 nullif(current_setting('luminovia.discussion_org',true),'')::uuid org_key,
 nullif(current_setting('luminovia.discussion_user',true),'')::uuid user_key,
 nullif(current_setting('luminovia.discussion_doc',true),'')::uuid doc_key,
 nullif(current_setting('luminovia.discussion_version',true),'')::uuid version_key,
 current_setting('luminovia.discussion_global',true)='true' global_write
 from private.reader_identity a cross join private.reader_installation i
 where ((i.edition='internal' and i.enabled) or (i.edition<>'internal' and i.installed_release=i.licensed_release
 and i.starts_at<=statement_timestamp() and statement_timestamp()<i.grace_until))
 and ((a.operational and current_setting('request.path',true) in ('/rpc/course_chat_protection','/rpc/set_course_chat_protection'))
 or (a.operational and i.edition='internal' and current_setting('request.path',true) in ('/rpc/inspect_company_course_chat','/rpc/resolve_participant_chat_origin'))
 or (i.edition='internal' and (a.operational or a.participant) and current_setting('request.path',true)='/rpc/import_chat_archive')
 or (i.edition='internal' and a.operational and exists(select from private.reader_roles where role in ('owner','admin','management','client'))
 and current_setting('request.path',true)='/rpc/import_chat_message_drafts')
 or ((a.operational or a.participant) and current_setting('request.path',true) in ('/rpc/course_chat_rooms','/rpc/course_chat_messages','/rpc/send_course_chat_message','/rpc/send_course_chat_attachment')))"#,
    ),
    Projection::new(
        "discussion_course",
        r#"select c.id,c.organisation_id,c.manager,c.client,c.teacher,c.learner,c.edition,c.installed_release,
 a.internal,a.writable,a.route,a.room_key,a.user_key,a.doc_key,a.version_key,
 (c.manager or c.teacher or (a.internal and c.client)
 or (c.learner and ((a.internal and a.participant) or (not a.internal and exists(select from auth.users u where u.id=a.id and u.email_confirmed_at is not null))))) eligible
 from private.learning_file_context c join private.discussion_actor a on
 ((a.route='/rpc/course_chat_rooms' and c.id=a.run_key) or (a.route in ('/rpc/course_chat_messages','/rpc/send_course_chat_message','/rpc/send_course_chat_attachment','/rpc/resolve_participant_chat_origin','/rpc/import_chat_archive','/rpc/import_chat_message_drafts')
 and exists(select from public.chat_rooms r where r.id=a.room_key and r.kind='participant_course' and r.course_run_id=c.id)))
 where c.premium and (c.manager or c.teacher or c.client or c.learner)"#,
    ),
    Projection::new(
        "discussion_rooms",
        r#"select r.id,r.title,r.course_run_id,r.owner_id,c.organisation_id,c.route,c.internal,c.edition,c.installed_release,
 c.manager,c.user_key,c.doc_key,c.version_key,c.writable and c.eligible and m.user_id is not null can_post
 from private.discussion_course c join public.chat_rooms r on r.kind='participant_course' and r.course_run_id=c.id
 left join public.chat_members m on m.room_id=r.id and m.user_id=auth.uid() and m.removed_at is null
 where (c.route='/rpc/course_chat_rooms' or r.id=c.room_key)
 and ((c.internal and c.client and c.route in ('/rpc/course_chat_rooms','/rpc/course_chat_messages'))
 or (c.eligible and m.user_id is not null))"#,
    ),
    Projection::new(
        "discussion_inspection",
        r#"select r.id,r.organisation_id,
 exists(select from private.company_premium_settings s join public.organisations o on o.id=s.organisation_id
 where o.id=r.organisation_id and o.archived_at is null and s.enabled and s.activation) premium
 from private.discussion_actor a join public.course_runs r on r.id=a.run_key and r.organisation_id=a.org_key
 where a.route='/rpc/inspect_company_course_chat' and a.internal and a.admin"#,
    ),
    Projection::new(
        "discussion_messages",
        r#"select m.id,m.room_id,m.sender_id,p.display_name sender_name,r.title room_title,
 m.created_at,m.deleted_at,case when m.deleted_at is null then m.body end body,
 case when m.deleted_at is null then m.document_id end document_id,r.course_run_id,a.internal
 from public.messages m join public.profiles p on p.id=m.sender_id
 join public.chat_rooms r on r.id=m.room_id and r.kind='participant_course' cross join private.discussion_actor a
 where (a.route='/rpc/course_chat_messages' and m.room_id in(select id from private.discussion_rooms)
 and not exists(select from private.chat_hidden_messages h where h.message_id=m.id and h.user_id=a.id))
 or (a.route='/rpc/inspect_company_course_chat' and r.course_run_id in(select id from private.discussion_inspection)
 and m.deleted_at is null and m.body<>'')"#,
    ),
    Projection::new(
        "discussion_files",
        r#"select m.id message_id,v.id version_id,v.original_name name,v.size_bytes
 from private.discussion_messages m join public.documents d on d.id=m.document_id and d.room_id=m.room_id
 join public.document_versions v on v.id=d.current_version_id and v.document_id=d.id
 where d.deleted_at is null and d.scope='room' and d.kind='chat' and d.message_only and d.status='clean'
 and v.version=1 and v.status='clean' and v.sha256 is not null and not exists(select from private.learning_file_fences f where f.id=d.id)
 and (m.internal or (v.sha256 ~ '^[0-9a-f]{64}$' and (v.scanner_version like 'ClamAV %'
 or v.scanner_version='Luminovia file format validation v1' or (v.scanner_version='Academy file validation v1 (no malware scan)'
 and exists(select from private.reader_installation where edition in ('customer-managed','customer-self-hosted'))))
 and d.uploaded_by=m.sender_id and d.owner_id=m.sender_id and v.uploaded_by=m.sender_id
 and exists(select from private.academy_course_material_intake x where x.version_id=v.id and x.purpose='course_chat'
 and x.room_id=m.room_id and x.run_id=m.course_run_id and x.expected_sha256=v.sha256)))"#,
    ),
    Projection::new(
        "discussion_protection",
        r#"select a.run_key,c.organisation_id,a.admin,a.internal,a.route,a.writable,a.global_write
 from private.discussion_actor a left join private.learning_file_context c on c.id=a.run_key and c.premium
 where a.route in ('/rpc/course_chat_protection','/rpc/set_course_chat_protection')
 and ((a.run_key is null and a.admin) or (c.id is not null and (a.admin or c.client)))
 and (a.route='/rpc/course_chat_protection' or (a.writable and ((a.global_write and a.admin) or (not a.global_write and c.id is not null))))"#,
    ),
    Projection::new(
        "discussion_settings",
        r#"select s.organisation_id is null platform,s.enabled,s.version
 from private.course_chat_protection_settings s join private.discussion_protection p on s.organisation_id is null or s.organisation_id=p.organisation_id"#,
    ),
    Projection::new(
        "discussion_managed",
        r#"select r.id,r.course_run_id,r.owner_id,r.user_key from private.discussion_rooms r
 where r.internal and r.route='/rpc/resolve_participant_chat_origin' and r.can_post and (r.manager or r.owner_id=auth.uid())"#,
    ),
    Projection::new(
        "discussion_assignment",
        r#"select r.owner_id=m.user_id owned,
 exists(select from public.jobs j join public.job_claims c on c.job_id=j.id where j.course_run_id=r.course_run_id and c.lecturer_id=m.user_id and c.status='confirmed') assigned,
 exists(select from public.course_enrolments e where e.course_run_id=r.course_run_id and e.user_id=m.user_id and e.status in ('enrolled','completed')) enrolled
 from private.discussion_managed r join public.chat_members m on m.room_id=r.id and m.user_id=r.user_key and m.removed_at is null"#,
    ),
    Projection::new(
        "discussion_poster",
        r#"select * from private.discussion_rooms where can_post and route in ('/rpc/send_course_chat_message','/rpc/send_course_chat_attachment','/rpc/import_chat_archive','/rpc/import_chat_message_drafts')"#,
    ),
    Projection::new(
        "discussion_upload",
        r#"select d.id,v.id version_id
 from private.discussion_poster r join public.documents d on d.id=r.doc_key and d.room_id=r.id
 join public.document_versions v on v.id=r.version_key and v.document_id=d.id and d.current_version_id=v.id and v.version=1
 where r.route='/rpc/send_course_chat_attachment' and d.owner_id=auth.uid() and d.uploaded_by=auth.uid()
 and d.scope='room' and d.kind='chat' and d.message_only and d.deleted_at is null
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and d.status='clean' and v.status='clean' and v.sha256 is not null
 and (r.internal or (v.uploaded_by=auth.uid() and v.sha256 ~ '^[0-9a-f]{64}$'
 and (v.scanner_version like 'ClamAV %' or v.scanner_version='Luminovia file format validation v1'
 or (r.edition in ('customer-managed','customer-self-hosted') and v.scanner_version='Academy file validation v1 (no malware scan)'))
 and exists(select from private.academy_course_material_intake x where x.version_id=v.id and x.room_id=r.id
 and x.run_id=r.course_run_id and x.purpose='course_chat' and x.expected_sha256=v.sha256 and x.release_commit=r.installed_release)))"#,
    ),
    Projection::new(
        "course_chat_write_scope",
        r#"select id room_id from private.discussion_poster
 where route in ('/rpc/send_course_chat_message','/rpc/import_chat_message_drafts')
 or (route='/rpc/send_course_chat_attachment' and exists(select from private.discussion_upload))"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("discussion_","exists(select from private.discussion_actor where writable)",&[
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((action='course.chat_inspected' and resource_id in(select id from private.discussion_inspection)) or (action='chat.membership_origin_resolved' and resource_id in(select id from private.discussion_managed)) or (action='course_chat.protection_changed' and exists(select from private.discussion_protection p where p.route='/rpc/set_course_chat_protection' and ((p.global_write and resource_id is null) or (not p.global_write and resource_id=p.organisation_id)))))","insert")
 ])?;
    c.install("discussion_","exists(select from private.discussion_poster) or exists(select from private.discussion_protection where route='/rpc/set_course_chat_protection')",&[
 ("identity","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("actor_lock","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("run","id","public.course_runs","archived_at is null and id in(select course_run_id from private.discussion_poster union all select run_key from private.discussion_protection)","select,update(id)"),
 ("company","id","public.organisations","archived_at is null and id in(select organisation_id from private.discussion_poster union all select organisation_id from private.discussion_protection)","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","enabled and activation and organisation_id in(select organisation_id from private.discussion_poster union all select organisation_id from private.discussion_protection)","select,update(organisation_id)")
 ])?;
    c.install("discussion_","exists(select from private.discussion_poster)",&[
 ("learner","user_id","private.company_participant_memberships","user_id=auth.uid() and status='active' and organisation_id=(select organisation_id from private.discussion_poster)","select,update(user_id)"),
 ("enrolment","user_id","public.course_enrolments","user_id=auth.uid() and status in ('enrolled','completed') and course_run_id=(select course_run_id from private.discussion_poster)","select,update(user_id)"),
 ("room","id","public.chat_rooms","id=(select id from private.discussion_poster) and kind='participant_course'","select,update(id)"),
 ("member","room_id","public.chat_members","room_id=(select id from private.discussion_poster) and user_id=auth.uid() and removed_at is null","select,update(room_id)"),
 ("document","id","public.documents","id=(select id from private.discussion_upload)","select,update(id)"),
 ("version","id","public.document_versions","id=(select version_id from private.discussion_upload)","select,update(id)")
 ])?;
    c.install("discussion_","exists(select from private.discussion_protection where route='/rpc/set_course_chat_protection')",&[
 ("client","user_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null and organisation_id=(select organisation_id from private.discussion_protection)","select,update(user_id)"),
 ("change","organisation_id,enabled,version","private.course_chat_protection_settings","exists(select from private.discussion_protection p where (p.global_write and course_chat_protection_settings.organisation_id is null) or (not p.global_write and course_chat_protection_settings.organisation_id=p.organisation_id))","select,insert(organisation_id),update(enabled,version)")
 ])?;
    c.install("discussion_","exists(select from private.discussion_managed)",&[
 ("manage","id","public.chat_rooms","kind='participant_course' and id=(select id from private.discussion_managed)","select,update(id)"),
 ("origin","room_id,user_id,manual,assignment,unknown","private.participant_chat_origins","(room_id,user_id) in(select id,user_key from private.discussion_managed) and exists(select from private.discussion_assignment)","select,insert,update(manual,assignment,unknown)")
 ])
}
