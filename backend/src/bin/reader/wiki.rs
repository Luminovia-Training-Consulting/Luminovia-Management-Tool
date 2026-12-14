//! Draft and published revisions can diverge. Every dependent lookup starts
//! at the same reader-visible page version, including attachment downloads.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "wiki_reader_actor",
        r#"select a.id,a.courses,a.wiki,current_setting('request.path',true) route,
 nullif(current_setting('luminovia.wiki_target',true),'')::uuid page_key,
 nullif(current_setting('luminovia.wiki_company',true),'')::uuid org_key,
 nullif(current_setting('luminovia.wiki_version',true),'')::uuid version_key,
 nullif(current_setting('luminovia.wiki_link',true),'')::uuid link_key
 from private.knowledge_actor a where a.staff and current_setting('request.path',true) in
 ('/rpc/wiki_pages_list','/rpc/wiki_page','/rpc/wiki_page_history','/rpc/wiki_attachments','/rpc/wiki_attachment_access',
 '/rpc/wiki_course_templates','/rpc/wiki_course_template_choices','/rpc/save_wiki_page','/rpc/manage_wiki_attachment')"#,
    ),
    Projection::new(
        "wiki_reader_pages",
        r#"select p.id,p.owner_id,p.archived,p.updated_at,p.published_version,
 case when p.owner_id=a.id or a.wiki then p.current_version else p.published_version end version,
 p.owner_id=a.id or a.wiki editor,a.route,a.org_key,a.link_key
 from public.wiki_pages p cross join private.wiki_reader_actor a
 where (p.owner_id=a.id or a.wiki or (not p.archived and p.published_version is not null))
 and (a.route='/rpc/wiki_pages_list' or p.id=a.page_key
 or (a.route='/rpc/wiki_attachment_access' and exists(select from private.wiki_revision_attachments x where x.id=a.link_key and x.page_id=p.id
 and x.revision=case when p.owner_id=a.id or a.wiki then p.current_version else p.published_version end)))"#,
    ),
    Projection::new(
        "wiki_reader_current",
        r#"select p.id,r.title,r.locale,r.category_id,c.label_de category_label_de,c.label_en category_label_en,
 p.owner_id,u.display_name owner_name,p.archived,p.editor,p.version,p.published_version,p.updated_at,
 r.content_text,case when p.route='/rpc/wiki_page' then r.content end content
 from private.wiki_reader_pages p join public.wiki_revisions r on r.page_id=p.id and r.version=p.version
 join public.knowledge_categories c on c.id=r.category_id join public.profiles u on u.id=p.owner_id
 where p.route in ('/rpc/wiki_page','/rpc/wiki_pages_list')"#,
    ),
    Projection::new(
        "wiki_reader_history",
        r#"select r.version,r.title,r.locale,u.display_name editor_name,r.created_at,r.published,r.content
 from private.wiki_reader_pages p join public.wiki_revisions r on r.page_id=p.id
 join public.profiles u on u.id=r.editor_id where p.route='/rpc/wiki_page_history' and (p.editor or r.published)"#,
    ),
    Projection::new(
        "wiki_reader_attachments",
        r#"select x.id,x.version_id,v.original_name name,v.mime_type,v.sha256
 from private.wiki_reader_pages p join private.wiki_revision_attachments x on x.page_id=p.id and x.revision=p.version
 join public.document_versions v on v.id=x.version_id and v.status='clean' and v.sha256 is not null
 join private.learning_file_documents d on d.id=v.document_id and d.unfenced and d.deleted_at is null and d.status='clean'
 and d.scope='personal' and d.kind='material'
 where p.route='/rpc/wiki_attachments' or (p.route='/rpc/wiki_attachment_access' and x.id=p.link_key)"#,
    ),
    Projection::new(
        "wiki_reader_templates",
        r#"select t.id,t.title,t.archived_at is not null archived
 from private.wiki_reader_pages p cross join private.wiki_reader_actor a cross join public.course_templates t
 where ((p.route='/rpc/wiki_course_template_choices' and p.editor and not p.archived and p.version is distinct from p.published_version and t.archived_at is null)
 or (p.route='/rpc/wiki_course_templates' and exists(select from private.wiki_revision_course_templates x
 where x.page_id=p.id and x.revision=p.version and x.template_id=t.id)))
 and ((p.org_key is not null and t.owner_organisation_id=p.org_key and p.org_key in(select organisation_id from private.dashboard_memberships))
 or (p.org_key is null and (a.courses or (
 (not exists(select from private.reader_roles where role='client')
 or (t.owner_organisation_id is null and (t.building_block_id is not null or not exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id is not null))))
 and (t.owner_organisation_id in(select organisation_id from private.reader_lms_clients)
 or (t.owner_organisation_id is null and exists(select from private.reader_lms_clients m
 where exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id=m.organisation_id)
 and not exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id is distinct from m.organisation_id)))
 or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and exists(select from public.course_runs r join public.jobs j on j.course_run_id=r.id
 join public.job_claims c on c.job_id=j.id and c.lecturer_id=a.id and c.status='confirmed'
 where r.template_id=t.id and (t.owner_organisation_id is null or t.owner_organisation_id=r.organisation_id)
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id))))))))"#,
    ),
    Projection::new(
        "wiki_author_revisions",
        r#"select r.created_at from public.wiki_revisions r join private.wiki_reader_actor a
 on a.route='/rpc/save_wiki_page' and r.editor_id=a.id"#,
    ),
    Projection::new(
        "wiki_author_file",
        r#"select d.id,v.id version_id from private.wiki_reader_actor a
 join public.document_versions v on v.id=a.version_key and v.status='clean' and v.sha256 is not null
 join private.learning_file_documents d on d.id=v.document_id and d.owner_id=a.id and d.scope='personal' and d.kind='material'
 and d.unfenced and d.deleted_at is null and d.status='clean'
 where a.route='/rpc/manage_wiki_attachment'"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("wiki_author_","exists(select from private.wiki_reader_actor where route='/rpc/save_wiki_page')",&[
 ("category","id","public.knowledge_categories","kind='wiki' and not archived","select,update(id)"),
 ("create","id,owner_id,current_version","public.wiki_pages","owner_id=auth.uid() and current_version=1 and id=(select page_key from private.wiki_reader_actor)","insert"),
 ("page","id,current_version,published_version,archived,updated_at","public.wiki_pages","id=(select page_key from private.wiki_reader_actor) and ((owner_id=auth.uid() and not archived) or (select wiki from private.wiki_reader_actor))","select,update(current_version,published_version,archived,updated_at)"),
 ("revision","page_id,version,title,locale,category_id,content,content_text,editor_id,published","public.wiki_revisions","page_id in(select id from private.wiki_author_page) and editor_id=auth.uid() and (not published or (select wiki from private.wiki_reader_actor)) and category_id in(select id from private.wiki_author_category)","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='wiki.revision_saved' and resource_id in(select id from private.wiki_author_page)","insert")
 ])?;
    c.install("wiki_edit_","exists(select from private.wiki_reader_actor where route='/rpc/manage_wiki_attachment')",&[
 ("page","id,current_version,published_version","public.wiki_pages","not archived and id=(select page_key from private.wiki_reader_actor) and (owner_id=auth.uid() or (select wiki from private.wiki_reader_actor))","select,update(id)"),
 ("document","id","public.documents","id in(select id from private.wiki_author_file)","select,update(id)"),
 ("versions","id","public.document_versions","id in(select version_id from private.wiki_author_file)","select,update(id)"),
 ("links","page_id,revision,version_id","private.wiki_revision_attachments","(page_id,revision) in(select id,current_version from private.wiki_edit_page where current_version is distinct from published_version)","select,delete"),
 ("attach","page_id,revision,version_id,added_by","private.wiki_revision_attachments","(page_id,revision) in(select id,current_version from private.wiki_edit_page where current_version is distinct from published_version) and added_by=auth.uid() and version_id in(select version_id from private.wiki_author_file)","insert")
 ])
}
