//! Course file visibility is independent of knowing a version or resource ID.
//! Intermediate document and course facts are only consumed through narrower views.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn learning_file_documents() -> SelectStatement {
    let invoice = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "company_invoice_intakes"))
            .and_where(Expr::col("document_id").equals(("d", "id")))
            .take(),
    );
    Query::select()
        .columns([
            ("d", "id"),
            ("d", "owner_id"),
            ("d", "kind"),
            ("d", "uploaded_by"),
            ("d", "scope"),
            ("d", "deleted_at"),
            ("d", "status"),
            ("d", "current_version_id"),
            ("d", "original_name"),
        ])
        .expr_as(crate::file_receipts::unfenced(), "unfenced")
        .expr_as(
            Expr::col(("d", "message_only")).not().and(invoice.not()),
            "restorable",
        )
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(crate::file_receipts::outside_support_and_billing())
        .and_where(
            Expr::col(("i", "edition"))
                .eq("internal")
                .or(crate::outline_dao::outside_exam_and_attendance()),
        )
        .take()
}
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "learning_file_fences",
        r#"select d.id from public.documents d
 where exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
 or (op.status<>'completed' and ((op.kind='account' and op.target_id in (d.owner_id,d.uploaded_by))
 or (op.kind='job' and op.target_id=d.job_id) or (op.kind='chat_room' and op.target_id=d.room_id))))
 or exists(select from public.document_versions dv join private.deletion_storage_fences fence
 on fence.path=dv.object_path and fence.bucket in ('portal-clean','portal-quarantine') where dv.document_id=d.id)"#,
    ),
    // The installer appends the optional website attachment registry exclusion.
    built_view!("learning_file_documents", learning_file_documents()),
    Projection::new(
        "learning_file_personal",
        r#"select d.id,d.original_name,d.deleted_at,d.restorable from private.learning_file_documents d
 join public.document_versions v on v.id=d.current_version_id and v.document_id=d.id
 where d.owner_id=auth.uid() and d.scope='personal' and d.kind='material' and d.status='clean' and d.unfenced
 and v.status='clean' and v.sha256 is not null and (select operational from private.reader_identity)
 and (select edition='internal' from private.reader_installation)"#,
    ),
    Projection::new(
        "learning_file_context",
        r#"select r.id,r.organisation_id,t.title,i.edition,i.installed_release,
 case when exists(select from private.reader_customer_runs visible where visible.id=r.id) then o.name end organisation_name,
 i.edition='internal' or statement_timestamp()<i.expires_at writable,
 case when i.edition='internal' then exists(select from private.company_premium_settings p where p.organisation_id=o.id and p.enabled and p.activation)
 else coalesce(i.modules='["lms"]'::jsonb,false) end premium,
 exists(select from private.reader_grants where permission='courses.manage') manager,
 exists(select from private.reader_lms_clients x where x.organisation_id=o.id) client,
 exists(select from public.course_enrolments e join public.user_roles u on u.user_id=e.user_id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=e.user_id and m.organisation_id=o.id and m.status='active'
 where e.course_run_id=r.id and e.user_id=auth.uid() and e.status in ('enrolled','completed')) learner,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and not exists(select from private.reader_company_blocks b where b.organisation_id=o.id)
 and exists(select from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id=r.id and c.lecturer_id=auth.uid() and c.status='confirmed'
 and (i.edition='internal' or exists(select from private.academy_course_instructors x where x.claim_id=c.id and x.course_id=r.id and x.instructor_id=auth.uid() and x.released_at is null))) teacher
 from public.course_runs r join public.course_templates t on t.id=r.template_id
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null cross join private.reader_installation i
 where r.archived_at is null and not exists(select from private.reader_fenced_runs f where f.id=r.id)
 and ((i.edition='internal' and i.enabled) or (i.edition<>'internal' and i.installed_release=i.licensed_release
 and i.starts_at<=statement_timestamp() and statement_timestamp()<i.grace_until))"#,
    ),
    Projection::new(
        "learning_file_publishers",
        r#"select id,organisation_id,title,edition,installed_release,writable,premium,manager,client,teacher
 from private.learning_file_context where manager or teacher or client"#,
    ),
    Projection::new(
        "learning_file_resources",
        r#"select r.id,r.run_id,r.category,r.audience,r.ownership_kind,r.created_by=auth.uid() mine,
 c.title,c.organisation_id,c.organisation_name,c.edition,c.manager,c.teacher,c.client,c.premium,c.writable,
 v.id version_id,v.original_name,v.version,v.status::text status,v.sha256 is not null hashed,v.sha256 ~ '^[0-9a-f]{64}$' valid_hash,
 nullif(btrim(v.scanner_version),'') is not null scanned,d.deleted_at,d.unfenced,
 d.owner_id=auth.uid() and d.uploaded_by=auth.uid() and v.uploaded_by=auth.uid() and d.scope='personal' and d.kind='material' owned,
 d.kind='material' and v.status='clean' and d.deleted_at is null
 and not exists(select from private.course_attendance_evidence e where e.version_id=v.id or e.resource_id=r.id)
 and not exists(select from private.course_exam_documents e where e.version_id=v.id) standard_file
 from private.course_resources r join private.learning_file_context c on c.id=r.run_id
 join public.document_versions v on v.id=r.version_id join private.learning_file_documents d on d.id=v.document_id
 where r.removed_at is null and d.unfenced and not exists(select from private.deletion_operations op where op.status<>'completed'
 and op.target_id in(r.id,r.run_id,r.version_id,r.created_by,c.organisation_id))
 and (c.manager or c.teacher or (c.client and r.audience in ('all','client')) or (c.learner and r.audience in ('all','participants')))"#,
    ),
    Projection::new(
        "learning_file_visible",
        r#"select r.* from private.learning_file_resources r
 where premium or (standard_file and category='material')"#,
    ),
    Projection::new(
        "learning_file_history",
        r#"select m.resource_id,m.revision,m.content,m.changed_at from private.course_material_metadata_revisions m
 join private.learning_file_visible r on r.id=m.resource_id where r.manager or r.teacher"#,
    ),
    Projection::new(
        "learning_file_revisions",
        "select r.id,m.revision from private.learning_file_visible r
 join private.course_material_metadata_revisions m on m.resource_id=r.id",
    ),
    Projection::new(
        "learning_file_metadata",
        "select r.id,m.revision,m.content from private.learning_file_visible r
 join private.course_material_metadata_revisions m on m.resource_id=r.id
 where not exists(select from private.course_material_metadata_revisions newer
 where newer.resource_id=r.id and newer.revision>m.revision)",
    ),
    Projection::new(
        "learning_file_pin_versions",
        "select p.run_id,p.revision from private.learning_file_publishers c
 join private.lms_course_competency_pins p on p.run_id=c.id where c.manager or c.teacher",
    ),
    Projection::new(
        "learning_file_pinned_framework",
        r#"select p.run_id,p.revision,p.framework_id,p.framework_revision,d.content->'competencies' competencies
 from private.learning_file_publishers c join private.lms_course_competency_pins p on p.run_id=c.id
 join private.lms_competency_framework_revisions d on d.framework_id=p.framework_id and d.revision=p.framework_revision
 where c.manager or c.teacher"#,
    ),
    Projection::new(
        "learning_file_retained_scope",
        r#"select r.id,o.id org from public.course_runs r join public.organisations o on o.id=r.organisation_id
 where r.id=nullif(current_setting('luminovia.material_run',true),'')::uuid and o.id=nullif(current_setting('luminovia.material_org',true),'')::uuid
 and current_setting('request.path',true)='/rpc/inspect_retained_course_files'
 and exists(select from private.reader_roles where role='admin') and exists(select from private.reader_installation where edition='internal' and enabled)
 and (o.archived_at is not null or not exists(select from private.company_premium_settings p where p.organisation_id=o.id and p.enabled and p.activation))"#,
    ),
    Projection::new(
        "learning_file_retained",
        r#"select f.kind,f.id,v.id version_id,v.version,v.original_name,f.audience,f.withdrawn
 from (select 'material' kind,id,run_id,version_id,audience,removed_at is not null withdrawn from private.course_resources where category='material'
 union all select 'exam',id,run_id,version_id,audience,removed_at is not null from private.course_exam_documents) f
 join private.learning_file_retained_scope s on s.id=f.run_id join public.document_versions v on v.id=f.version_id
 join public.documents d on d.id=v.document_id and d.deleted_at is null
 where not exists(select from private.learning_file_fences b where b.id=d.id) and v.status='clean'
 and v.sha256 ~ '^[0-9a-f]{64}$' and v.size_bytes between 1 and 104857600 and (f.kind<>'exam' or v.mime_type='application/pdf')"#,
    ),
    Projection::new(
        "learning_file_writer",
        r#"select a.* from private.learning_file_publishers a where a.writable
 and a.id=any(nullif(current_setting('luminovia.material_runs',true),'')::uuid[])
 and ((current_setting('request.path',true)='/rpc/academy_course_material_action' and a.edition<>'internal')
 or (current_setting('request.path',true) in ('/rpc/set_course_material_metadata','/rpc/reuse_course_material') and (a.manager or a.teacher)))"#,
    ),
    Projection::new(
        "learning_file_withdraw_standard",
        r#"select r.id from private.course_resources r
 join private.learning_file_writer a on a.id=r.run_id join public.document_versions v on v.id=r.version_id
 join private.learning_file_documents d on d.id=v.document_id
 where r.id=nullif(current_setting('luminovia.material_resource',true),'')::uuid and r.created_by=auth.uid()
 and r.removed_at is null and r.category='material' and d.kind='material' and d.deleted_at is null and v.status='clean'
 and not exists(select from private.course_attendance_evidence e where e.resource_id=r.id or e.version_id=v.id)
 and not exists(select from private.course_exam_documents e where e.version_id=v.id)"#,
    ),
    Projection::new(
        "learning_file_version",
        r#"select v.id,d.id document_id,
 not exists(select from private.course_attendance_evidence e where e.version_id=v.id)
 and not exists(select from private.course_exam_documents e where e.version_id=v.id) standard_file
 from private.learning_file_documents d join public.document_versions v on v.document_id=d.id
 where v.id=nullif(current_setting('luminovia.material_version',true),'')::uuid and d.unfenced and d.deleted_at is null
 and v.status='clean' and exists(select from private.learning_file_writer a where
 ((current_setting('request.path',true)='/rpc/set_course_material_metadata' and exists(select from private.learning_file_visible r
 where r.version_id=v.id and r.run_id=a.id and (r.manager or r.teacher)) and (a.edition='internal' or v.sha256 ~ '^[0-9a-f]{64}$'))
 or (d.kind='material' and d.scope='personal' and d.owner_id=auth.uid() and d.uploaded_by=auth.uid() and v.uploaded_by=auth.uid()
 and v.sha256 ~ '^[0-9a-f]{64}$' and (a.edition='internal' or nullif(btrim(v.scanner_version),'') is not null)
 and (current_setting('request.path',true)='/rpc/reuse_course_material' or
 ((a.teacher and not exists(select from private.academy_course_material_intake x where x.version_id=v.id))
 or exists(select from private.academy_course_material_intake x where x.version_id=v.id and x.run_id=a.id and x.purpose='material'
 and x.release_commit=a.installed_release and x.expected_sha256=v.sha256))))))"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("material_restore_","current_setting('request.path',true)='/rpc/restore_personal_material' and (select operational from private.reader_identity)",&[
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("file","id,deleted_at","public.documents","id=nullif(current_setting('luminovia.material_document',true),'')::uuid and id in(select id from private.learning_file_personal where restorable)","select,update(deleted_at)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='document.restored' and resource_id in(select id from private.material_restore_file where deleted_at is null)","insert")
 ])?;
    c.install("material_inspect_","exists(select from private.learning_file_retained_scope)",&[
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("role","role","public.user_roles","user_id=auth.uid() and role='admin'","select,update(role)"),
 ("company","id","public.organisations","id=(select org from private.learning_file_retained_scope)","select,update(id)"),
 ("run","id","public.course_runs","id=(select id from private.learning_file_retained_scope)","select,update(id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.retained_files_inspected' and resource_id=(select id from private.learning_file_retained_scope)","insert")
 ])?;
    c.install("material_lock_","exists(select from private.learning_file_writer)",&[
 ("identity","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("runs","id","public.course_runs","id in(select id from private.learning_file_writer)","select,update(id)"),
 ("companies","id","public.organisations","id in(select organisation_id from private.learning_file_writer)","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.learning_file_writer) and enabled and activation","select,update(organisation_id)"),
 ("clients","organisation_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id in(select organisation_id from private.learning_file_writer)","select,update(organisation_id)"),
 ("claims","id","public.job_claims","lecturer_id=auth.uid() and status='confirmed' and job_id in(select id from public.jobs where course_run_id in(select id from private.learning_file_writer))","select,update(id)"),
 ("document","id","public.documents","id=(select document_id from private.learning_file_version)","select,update(id)"),
 ("version","id","public.document_versions","id=(select id from private.learning_file_version)","select,update(id)"),
 ("source","id","private.course_resources","id=nullif(current_setting('luminovia.material_resource',true),'')::uuid and run_id in(select id from private.learning_file_writer) and version_id in(select id from private.learning_file_version) and removed_at is null","select,update(id)")
 ])?;
    c.install("material_publish_","current_setting('request.path',true) in('/rpc/academy_course_material_action','/rpc/reuse_course_material') and exists(select from private.learning_file_writer)",&[
 ("shares","id,run_id,version_id,audience,category,ownership_kind,created_by,removed_at","private.course_resources","run_id=nullif(current_setting('luminovia.material_run',true),'')::uuid and run_id in(select id from private.learning_file_writer) and version_id=(select id from private.learning_file_version) and audience=current_setting('luminovia.material_audience',true)","select,insert,update(category,removed_at)"),
 ("withdraw","id,version_id,run_id,ownership_kind,category,removed_at","private.course_resources","current_setting('request.path',true)='/rpc/academy_course_material_action' and run_id in(select id from private.learning_file_writer) and id=nullif(current_setting('luminovia.material_resource',true),'')::uuid and created_by=auth.uid() and version_id in(select v.id from public.document_versions v join public.documents d on d.id=v.document_id where d.owner_id=auth.uid() and d.uploaded_by=auth.uid() and v.uploaded_by=auth.uid() and d.scope='personal' and d.kind='material')","select,update(removed_at)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((action='course.resource_share' and resource_id in(select id from private.material_publish_shares)) or (action='course.resource_remove' and resource_id in(select id from private.material_publish_withdraw)))","insert")
 ])?;
    c.install("material_edit_","current_setting('request.path',true) in ('/rpc/set_course_material_metadata','/rpc/reuse_course_material') and exists(select from private.learning_file_writer)",&[
 ("revisions","resource_id,revision,content,changed_by","private.course_material_metadata_revisions","changed_by=auth.uid() and resource_id in(select id from private.material_lock_source)","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.material_metadata_revised' and resource_id in(select id from private.material_lock_source)","insert")
 ])
}
