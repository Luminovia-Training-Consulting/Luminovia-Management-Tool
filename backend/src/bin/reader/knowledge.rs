use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "knowledge_actor",
        r#"select a.id,a.target,a.jobs,a.courses,a.verify,
 exists(select from private.reader_grants where permission='wiki.manage') wiki,
 exists(select from private.reader_grants where permission='forum.moderate') moderator,
 exists(select from private.reader_grants where permission='taxonomy.manage') editor,
 exists(select from private.reader_roles where role in ('admin','owner','management','senior_lecturer','lecturer')) staff
 from private.catalogue_actor a"#,
    ),
    Projection::new(
        "knowledge_categories",
        r#"select c.id,c.slug,c.label_de,c.label_en,c.archived,c.kind from public.knowledge_categories c cross join private.knowledge_actor a
 where a.staff and (not c.archived or (c.kind='forum' and a.moderator) or (c.kind='wiki' and a.wiki))"#,
    ),
    Projection::new(
        "knowledge_topics",
        r#"select t.id,t.kind,t.label_de,t.label_en,t.description_de,t.description_en,t.aliases,t.archived_at,t.version,t.parent_id
 from public.topics t cross join private.knowledge_actor a where a.editor or t.archived_at is null"#,
    ),
    Projection::new(
        "knowledge_courses",
        r#"select ct.topic_id,t.id,t.title from public.course_template_topics ct join public.course_templates t on t.id=ct.template_id
 cross join private.knowledge_actor a where a.courses or t.owner_organisation_id in(select organisation_id from private.reader_lms_clients)
 or (t.owner_organisation_id is null and exists(select from private.reader_lms_clients c where
 exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id=c.organisation_id) and
 not exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id is distinct from c.organisation_id)))
 or exists(select from public.course_runs r where r.template_id=t.id and (t.owner_organisation_id is null or t.owner_organisation_id=r.organisation_id)
 and ((exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and exists(select from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id=r.id and c.status='confirmed' and c.lecturer_id=a.id))
 or exists(select from private.learning_file_context f where f.id=r.id and f.learner and f.premium)))"#,
    ),
    Projection::new(
        "knowledge_module",
        r#"select b.organisation_id,b.module_key,a.target,
 exists(select from public.profiles p join public.user_roles u on u.user_id=p.id and u.role in ('lecturer','senior_lecturer') where p.id=a.target and p.active) teacher
 from private.training_block_imports b join private.knowledge_actor a on a.jobs and a.courses and a.verify
 where b.job_id::text=current_setting('luminovia.module_job',true)"#,
    ),
    Projection::new(
        "knowledge_activity",
        r#"select c.id,s.ends_at from private.knowledge_module m join private.training_block_imports b using(organisation_id,module_key)
 join public.job_claims c on c.job_id=b.job_id and c.lecturer_id=m.target and c.status='confirmed'
 join public.assignment_sessions s on s.claim_id=c.id and s.released_at is null"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("knowledge_write_","current_setting('request.path',true)='/rpc/save_knowledge_category'",&[
 ("categories","id,kind,slug,label_de,label_en,archived","public.knowledge_categories","(kind='wiki' and (select wiki from private.knowledge_actor)) or (kind='forum' and (select moderator from private.knowledge_actor))","select,insert,update(slug,label_de,label_en,archived)")
 ])?;
    c.install("knowledge_write_","current_setting('request.path',true) in ('/rpc/save_taxonomy_topic','/rpc/set_taxonomy_topic_archived') and (select editor from private.knowledge_actor)",&[
 ("topics","id,label_de,label_en,description_de,description_en,kind,parent_id,aliases,archived_at,version","public.topics","true","select,insert,update(label_de,label_en,description_de,description_en,kind,parent_id,aliases,archived_at,version)")
 ])?;
    c.install("knowledge_write_","current_setting('request.path',true)='/rpc/set_training_module_qualification'",&[
 ("qualifications","organisation_id,module_key,lecturer_id,state","private.training_module_qualifications","(organisation_id,module_key,lecturer_id) in(select organisation_id,module_key,target from private.knowledge_module)","select,insert,update(state)")
 ])
}
