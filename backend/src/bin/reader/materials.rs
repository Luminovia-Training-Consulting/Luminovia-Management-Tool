//! Package and curriculum visibility. No file contents, storage keys, or
//! other learners' progress cross the database boundary.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reader_materials_scope",
        r#"select r.id,r.organisation_id,i.edition,
 exists(select from private.reader_grants where permission='courses.manage') manager,
 exists(select from public.jobs j join public.job_claims c on c.job_id=j.id
 where j.course_run_id=r.id and c.lecturer_id=auth.uid() and c.status='confirmed'
 and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id)
 and (i.edition='internal' or exists(select from private.academy_course_instructors t where t.course_id=r.id
 and t.claim_id=c.id and t.instructor_id=auth.uid() and t.released_at is null))) teacher,
 exists(select from public.course_enrolments e join public.user_roles u on u.user_id=e.user_id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=e.user_id and m.organisation_id=r.organisation_id and m.status='active'
 where e.user_id=auth.uid() and e.course_run_id=r.id and e.status in ('enrolled','completed')) learner,
 ((i.edition='internal' and exists(select from private.company_premium_settings p where p.organisation_id=r.organisation_id and p.enabled and p.activation))
 or (i.edition<>'internal' and coalesce(l.terms->'modules'='["lms"]'::jsonb,false))) premium,
 (i.edition='internal' or statement_timestamp()<l.expires_at) writable
 from public.course_runs r join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 cross join private.installation_identity i left join private.platform_lms_settings s using(singleton)
 left join private.installation_verified_licence l using(installation_id) left join private.academy_course_access a using(installation_id)
 where r.archived_at is null and not exists(select from private.reader_fenced_runs f where f.id=r.id)
 and exists(select from private.reader_identity where operational or participant)
 and ((i.edition='internal' and s.enabled) or (i.edition<>'internal' and l.starts_at<=statement_timestamp()
 and statement_timestamp()<l.grace_until and l.terms->>'release_commit'=a.release_commit))
 and (r.id=nullif(current_setting('luminovia.materials_run',true),'')::uuid or
 (current_setting('request.path',true)='/rpc/course_curriculum_catalogue' and r.published
 and r.organisation_id=(select organisation_id from public.course_runs where id=nullif(current_setting('luminovia.materials_run',true),'')::uuid)))"#,
    ),
    Projection::new(
        "materials_course",
        r#"select s.*,s.teacher or s.manager as staff from private.reader_materials_scope s
 where (s.teacher or s.manager or s.learner) and s.id=nullif(current_setting('luminovia.materials_run',true),'')::uuid"#,
    ),
    Projection::new(
        "materials_clean",
        r#"select v.id,v.sha256,v.status,v.mime_type,v.scanner_version,d.status as document_status,d.kind
 from public.document_versions v join public.documents d on d.id=v.document_id and d.current_version_id=v.id
 where d.deleted_at is null and (exists(select from private.course_h5p_packages h join private.materials_course c on c.id=h.run_id where h.version_id=v.id)
 or exists(select from private.course_scorm_packages p join private.materials_course c on c.id=p.run_id where p.version_id=v.id))
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
 or (op.status<>'completed' and ((op.kind='account' and op.target_id in(d.owner_id,d.uploaded_by))
 or (op.kind='job' and op.target_id=d.job_id) or (op.kind='chat_room' and op.target_id=d.room_id))))
 and not exists(select from public.document_versions dv join private.deletion_storage_fences fence
 on fence.path=dv.object_path and fence.bucket in ('portal-clean','portal-quarantine') where dv.document_id=d.id)"#,
    ),
    Projection::new(
        "materials_h5p",
        r#"select p.version_id,p.title,p.expected_sha256,p.practice,p.published_at,p.withdrawn_at,
 x.version_id as progress,x.completed_at,x.best_score
 from private.course_h5p_packages p join private.materials_course c on c.id=p.run_id
 left join private.course_h5p_progress x on x.version_id=p.version_id and x.user_id=auth.uid()
 where c.staff or (p.published_at is not null and p.withdrawn_at is null and (p.practice or c.premium))"#,
    ),
    Projection::new(
        "materials_scorm",
        r#"select p.version_id,p.title,p.expected_sha256,p.playback,p.lessons,p.published_at,p.withdrawn_at
 from private.course_scorm_packages p join private.materials_course c on c.id=p.run_id
 where c.staff or (p.published_at is not null and p.withdrawn_at is null and (p.playback='static' or c.premium))"#,
    ),
    Projection::new(
        "materials_completed",
        r#"select x.version_id,x.item_id from private.course_scorm_progress x
 join private.materials_scorm p on p.version_id=x.version_id where x.user_id=auth.uid()"#,
    ),
    Projection::new(
        "materials_resume",
        r#"select x.version_id,x.item_id,x.revision,x.cmi,x.total_elapsed_cs
 from private.course_scorm_runtime_state x join private.materials_scorm p on p.version_id=x.version_id
 where x.user_id=auth.uid() and exists(select from private.materials_course where learner and premium)"#,
    ),
    Projection::new(
        "materials_revisions",
        r#"select r.version,r.content,r.published_at from private.course_content_revisions r
 join private.materials_course c on c.id=r.course_run_id where c.staff or exists(select from public.course_enrolments e
 where e.course_run_id=c.id and e.user_id=auth.uid() and e.status in ('enrolled','completed') and e.course_content_version=r.version)"#,
    ),
    Projection::new(
        "materials_draft",
        r#"select d.version,d.base_version,d.content,r.state,r.publish_at
 from private.course_content_drafts d join private.materials_course c on c.id=d.course_run_id and c.staff
 left join private.course_curriculum_reviews r on r.run_id=d.course_run_id and r.published_version=d.base_version and r.draft_version=d.version"#,
    ),
    Projection::new(
        "materials_source_scope",
        r#"select s.id,t.title,exists(select from private.course_content_revisions v where v.course_run_id=s.id) as published_content from private.reader_materials_scope s
 join public.course_runs r on r.id=s.id and r.published join public.course_templates t on t.id=r.template_id
 join private.materials_course c on c.staff and c.premium and c.id<>r.id and c.organisation_id=r.organisation_id
 where (s.manager or s.teacher) and s.premium and current_setting('request.path',true)='/rpc/course_curriculum_catalogue'"#,
    ),
    Projection::new(
        "materials_source_versions",
        "select s.id,v.version from private.materials_source_scope s
 left join private.course_content_revisions v on v.course_run_id=s.id",
    ),
    Projection::new(
        "materials_source_payload",
        "select s.id,s.title,v.version,v.content from private.materials_source_scope s
 join private.course_content_revisions v on v.course_run_id=s.id",
    ),
    built_view!("materials_resources", materials_resources()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("materials_lock_","current_setting('request.path',true) in ('/rpc/course_content_action','/rpc/course_h5p_action',
 '/rpc/course_scorm_action','/rpc/save_course_scorm_runtime') and exists(select from private.materials_course where writable)",&[
 ("installation","singleton","private.installation_identity","singleton","select,update(singleton)"),
 ("run","id","public.course_runs","id in(select id from private.materials_course)","select,update(id)"),
 ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
 ("company","id","public.organisations","id in(select organisation_id from private.materials_course)","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.materials_course) and enabled and activation","select,update(organisation_id)"),
 ("account","id","auth.users","id=auth.uid()","select,update(id)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("client","user_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id in(select organisation_id from private.materials_course)","select,update(user_id)"),
 ("claims","id","public.job_claims","lecturer_id=auth.uid() and status='confirmed' and job_id in(select j.id from public.jobs j join private.materials_course c on c.id=j.course_run_id)","select,update(id)"),
 ("learner","user_id","public.course_enrolments","user_id=auth.uid() and status in ('enrolled','completed') and course_run_id in(select id from private.materials_course where learner)","select,update(user_id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id in(select id from private.materials_course where staff)
 and (action like 'course.content.%' or action in ('course.scorm_publish','course.scorm_withdraw','course.h5p_publish','course.h5p_withdraw'))","insert"),
 ])?;
    c.install("materials_edit_","current_setting('request.path',true)='/rpc/course_content_action' and exists(select from private.materials_course where staff and writable)",&[
 ("draft","course_run_id,version,base_version,content,updated_by,updated_at","private.course_content_drafts","course_run_id in(select id from private.materials_course)","select,insert,update(version,base_version,content,updated_by,updated_at),delete"),
 ("reviews","run_id,published_version,draft_version,state,publish_at,scheduler_id","private.course_curriculum_reviews","run_id in(select id from private.materials_course)","select,insert,update(state,publish_at,scheduler_id)"),
 ("versions","course_run_id,version,content,published_by","private.course_content_revisions","course_run_id in(select id from private.materials_course) and published_by=auth.uid()","insert"),
 ("enrolled","user_id,course_content_version","public.course_enrolments","status='enrolled' and course_run_id in(select id from private.materials_course)","select,update(course_content_version)"),
 ])?;
    c.install("materials_do_","current_setting('request.path',true)='/rpc/course_h5p_action'",&[
 ("h5p","version_id","private.course_h5p_packages","run_id in(select id from private.materials_course where writable) and version_id in(select version_id from private.materials_h5p)","select,update(version_id)"),
 ("practice","version_id,title,practice,published_at,withdrawn_at","private.course_h5p_packages","run_id in(select id from private.materials_course where writable and staff)","select,update(title,practice,published_at,withdrawn_at)"),
 ("score","version_id,user_id,completed_at,best_score,updated_at","private.course_h5p_progress","user_id=auth.uid() and version_id in(select version_id from private.materials_h5p where published_at is not null and withdrawn_at is null) and exists(select from private.materials_course where writable and learner)","select,insert,update(completed_at,best_score,updated_at)"),
 ])?;
    c.install("materials_do_","current_setting('request.path',true) in ('/rpc/course_scorm_action','/rpc/save_course_scorm_runtime')",&[
 ("scorm","version_id","private.course_scorm_packages","run_id in(select id from private.materials_course where writable) and version_id in(select version_id from private.materials_scorm)","select,update(version_id)"),
 ("publish","version_id,title,lessons,published_at,playback,withdrawn_at","private.course_scorm_packages","current_setting('request.path',true)='/rpc/course_scorm_action' and run_id in(select id from private.materials_course where staff and writable)","select,update(title,lessons,published_at,playback,withdrawn_at)"),
 ("completed","version_id,user_id,item_id,reportable","private.course_scorm_progress","user_id=auth.uid() and version_id in(select version_id from private.materials_scorm where published_at is not null and withdrawn_at is null) and exists(select from private.materials_course where learner and writable)","select,insert"),
 ("runtime","version_id,user_id,item_id,revision,cmi,session_id,session_elapsed_cs,total_elapsed_cs","private.course_scorm_runtime_state",
 "current_setting('request.path',true)='/rpc/save_course_scorm_runtime' and user_id=auth.uid() and version_id in(select version_id from private.materials_scorm where playback='runtime' and published_at is not null and withdrawn_at is null)
 and exists(select from private.materials_course where learner and premium and writable)","select,insert,update(revision,cmi,session_id,session_elapsed_cs,total_elapsed_cs)"),
 ])
}

// Shared by the course materials and welcome-resource projections.
// Both callers bind resources as x, versions as v, documents as d, and context as c.
pub(super) fn material_file_filters() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, extension::postgres::PgBinOper};
    let allowed = Expr::col(("c", "edition"))
        .eq("internal")
        .or(crate::outline_dao::outside_exam_and_attendance());
    Expr::col(("x", "removed_at"))
        .is_null()
        .and(Expr::col(("x", "category")).eq("material"))
        .and(Expr::col(("x", "audience")).is_in(["all", "participants"]))
        .and(Expr::col(("v", "status")).eq("clean"))
        .and(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and(Expr::col(("d", "deleted_at")).is_null())
        .and(crate::file_receipts::outside_support_and_billing())
        .and(allowed)
        .and(crate::outline_dao::deletion_operation().not())
        .and(crate::outline_dao::storage_fence().not())
}

fn materials_resources() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType, Query};

    let scoped_run = |relation| {
        Expr::col(("x", "run_id")).in_subquery(
            Query::select()
                .column("id")
                .from(("private", relation))
                .take(),
        )
    };
    let evidence = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_attendance_evidence"), "e")
            .and_where(
                Expr::col(("e", "resource_id"))
                    .equals(("x", "id"))
                    .or(Expr::col(("e", "version_id")).equals(("v", "id"))),
            )
            .take(),
    );
    let exam = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .columns([("x", "id"), ("x", "run_id"), ("x", "version_id")])
        .from_as(("private", "course_resources"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("x", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_materials_scope"),
            "c",
            Expr::col(("c", "id")).equals(("x", "run_id")).and(
                Expr::col(("c", "teacher"))
                    .or(Expr::col(("c", "manager")))
                    .or(Expr::col(("c", "learner"))),
            ),
        )
        .and_where(scoped_run("materials_course").or(scoped_run("materials_source_scope")))
        .and_where(material_file_filters())
        .and_where(
            Expr::col(("c", "premium")).or(Expr::col(("d", "kind"))
                .eq("material")
                .and(evidence.not())
                .and(exam.not())),
        )
        .take()
}
