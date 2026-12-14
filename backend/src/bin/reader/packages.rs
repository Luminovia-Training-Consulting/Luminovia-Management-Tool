use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "package_imports",
        r#"select i.package_sha256,i.package_position,i.question_id,i.attribution,r.content
 from private.lms_h5p_question_imports i join private.assessment_course a on a.organisation_id=i.organisation_id and a.staff and a.writable
 left join private.course_bank_question_revisions r on r.question_id=i.question_id and r.revision=1
 where current_setting('request.path',true) in ('/rpc/course_h5p_collection_import','/rpc/course_h5p_question_import')"#,
    ),
    Projection::new(
        "package_download",
        r#"select a.edition,v.size_bytes::bigint bytes,v.original_name,c.sha256,c.status,c.mime_type,c.scanner_version,c.document_status,c.kind,p.expected_sha256,p.h5p
 from private.materials_course a cross join private.materials_clean c join public.document_versions v on v.id=c.id
 join (select version_id,true h5p,practice standard,expected_sha256 from private.materials_h5p where published_at is not null and withdrawn_at is null and current_setting('request.path',true)='/rpc/course_h5p_download'
 union all select version_id,false,playback='static',expected_sha256 from private.materials_scorm where published_at is not null and withdrawn_at is null and current_setting('request.path',true)='/rpc/course_scorm_download') p on p.version_id=c.id
 where (a.staff or a.learner) and (p.standard or a.premium) and c.id::text=current_setting('luminovia.package_version',true)"#,
    ),
    Projection::new(
        "package_attachment",
        r#"select a.edition,e.round_number,v.size_bytes::bigint bytes,v.sha256,v.status,v.mime_type,v.scanner_version,d.status document_status,d.kind,u.expected_sha256
 from private.assessment_course a join private.lms_peer_entries e on e.run_id=a.id join private.lms_peer_rounds r on r.run_id=e.run_id and r.round_number=e.round_number
 join private.learning_portfolio_uploads u on u.version_id=e.attachment_version
 join public.document_versions v on v.id=u.version_id and v.uploaded_by=e.user_id
 join private.learning_file_documents d on d.id=v.document_id and d.current_version_id=v.id and d.owner_id=e.user_id and d.unfenced and d.deleted_at is null
 where current_setting('request.path',true)='/rpc/course_peer_feedback_attachment' and v.id::text=current_setting('luminovia.package_version',true)
 and exists(select from public.profiles p join public.user_roles role on role.user_id=p.id and role.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.status='active' and m.organisation_id=a.organisation_id
 join public.course_enrolments enrol on enrol.user_id=p.id and enrol.course_run_id=a.id and enrol.status in ('enrolled','completed') where p.id=e.user_id and p.active)
 and (a.staff or (a.learner and (e.user_id=auth.uid() or (r.stage='reviewing' and e.approved and exists(
 select from private.lms_peer_matches x join private.lms_peer_entries reviewer on reviewer.id=x.reviewer_entry
 where x.author_entry=e.id and x.run_id=e.run_id and x.round_number=e.round_number and reviewer.user_id=auth.uid())))))"#,
    ),
    Projection::new(
        "package_wiki_scope",
        r#"select t.owner_organisation_id,a.courses,exists(select from private.reader_roles where role='client') client,
 t.building_block_id is not null building_block,exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id is not null) company_run,
 exists(select from private.reader_lms_clients where organisation_id=t.owner_organisation_id) owned,
 t.owner_organisation_id is null and exists(select from private.reader_lms_clients c where
 exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id=c.organisation_id)
 and not exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id is distinct from c.organisation_id)) exclusive_client,
 exists(select from public.course_runs r join public.jobs j on j.course_run_id=r.id join public.job_claims claim on claim.job_id=j.id
 where r.template_id=t.id and (t.owner_organisation_id is null or t.owner_organisation_id=r.organisation_id)
 and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and claim.lecturer_id=a.id and claim.status='confirmed') current_teacher,
 exists(select from public.course_runs r join private.learning_file_context f on f.id=r.id and f.learner and f.premium
 where r.template_id=t.id and (t.owner_organisation_id is null or t.owner_organisation_id=r.organisation_id)
 and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))) learner
 from public.course_templates t cross join private.knowledge_actor a where a.staff and current_setting('request.path',true)='/rpc/manage_wiki_course_template'
 and t.id::text=current_setting('luminovia.wiki_template',true)"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("package_write_","current_setting('request.path',true) in ('/rpc/course_h5p_question_import','/rpc/course_h5p_collection_import') and exists(select from private.assessment_course where staff and writable)",&[
 ("heads","id,organisation_id,author_id,revision","private.course_bank_questions","author_id=auth.uid() and revision=1 and organisation_id in(select organisation_id from private.assessment_course)","select,insert"),
 ("revisions","question_id,revision,content,topic,difficulty,archived,created_by","private.course_bank_question_revisions","created_by=auth.uid() and revision=1 and not archived and difficulty='introductory' and question_id in(select id from private.package_write_heads)","insert"),
 ("imports","organisation_id,package_sha256,package_position,question_id,attribution,imported_by","private.lms_h5p_question_imports","imported_by=auth.uid() and organisation_id in(select organisation_id from private.assessment_course) and question_id in(select id from private.package_write_heads)","insert")
 ])?;
    c.install(
        "package_write_",
        "current_setting('request.path',true)='/rpc/report_course_xapi_delivery'",
        &[(
            "status",
            "run_id,through,reported_at,submitted,retries,failure",
            "private.course_xapi_delivery_status",
            "run_id in(select id from private.assessment_course where writable and manager)",
            "select,insert,update(through,reported_at,submitted,retries,failure)",
        )],
    )?;
    c.install("package_academy_","current_setting('request.path',true) in ('/rpc/academy_create_course_draft','/rpc/academy_learning_action') and exists(select from private.reader_installation where edition<>'internal' and starts_at<=statement_timestamp() and expires_at>statement_timestamp() and licensed_release=installed_release)",&[
 ("installation","singleton","private.installation_identity","singleton","select,update(singleton)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role,user_id","public.user_roles","user_id=auth.uid()","select,update(user_id)")
 ])?;
    c.install("package_academy_","current_setting('request.path',true)='/rpc/academy_create_course_draft' and exists(select from private.package_academy_profile) and exists(select from private.editor_actor where manager)",&[
 ("drafts","actor_id,request_id,request_digest,run_id","private.academy_course_draft_requests","actor_id=auth.uid()","select,insert"),
 ("companies","id","public.organisations","archived_at is null","select,update(id)")
 ])?;
    c.install("package_academy_","current_setting('request.path',true)='/rpc/academy_learning_action' and exists(select from private.package_academy_profile)",&[
 ("members","user_id","private.company_participant_memberships","user_id=auth.uid() and status='active' and organisation_id in(select organisation_id from private.ws_writer)","select,update(user_id)"),
 ("enrolled","user_id","public.course_enrolments","user_id=auth.uid() and status in ('enrolled','completed') and course_run_id in(select id from private.ws_writer where learner)","select,update(user_id)"),
 ("preparation","actor_id,request_id,course_id,item_id,digest","private.academy_preparation_requests","actor_id=auth.uid() and exists(select from private.ws_writer where manager and operation='preparation_create')","select,insert")
 ])?;
    c.install("package_wiki_","current_setting('request.path',true)='/rpc/manage_wiki_course_template' and exists(select from private.knowledge_actor where staff)",&[
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id","public.user_roles","user_id=auth.uid() and role='client'","select,update(user_id)"),
 ("members","organisation_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null","select,update(organisation_id)"),
 ("companies","id","public.organisations","archived_at is null and id in(select organisation_id from private.dashboard_memberships)","select,update(id)"),
 ("pages","id,current_version,published_version","public.wiki_pages","not archived and id::text=current_setting('luminovia.wiki_target',true) and (owner_id=auth.uid() or (select wiki from private.knowledge_actor))","select,update(id)"),
 ("templates","id,archived_at","public.course_templates","id::text=current_setting('luminovia.wiki_template',true)","select,update(id)"),
 ("links","page_id,revision,template_id","private.wiki_revision_course_templates","exists(select from private.package_wiki_pages p where p.id=page_id and p.current_version=revision and p.published_version is distinct from p.current_version)","select,insert,delete")
 ])
}
