//! Strict registries take precedence over ordinary ownership. A personal
//! annotation is always joined by both document and authenticated account.
use super::{
    Projection,
    commands::{Commands, uid},
};
use crate::file_receipts;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
#[path = "files_admin/visibility.rs"]
mod visibility;
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("book_documents", visibility::book_documents()),
    Projection::new(
        "filing_actor",
        r#"select a.id,i.edition='internal' internal,current_setting('request.path',true) route,
 nullif(current_setting('luminovia.filing_target',true),'')::uuid target,
 nullif(current_setting('luminovia.filing_version',true),'')::uuid version_key,
 nullif(current_setting('luminovia.filing_session',true),'')::uuid session_key,
 exists(select from private.reader_grants where permission='jobs.manage') jobs,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) teacher,
 exists(select from private.reader_grants where permission='finance.gross.read') gross,
 exists(select from private.reader_grants where permission='support.manage') support,
 exists(select from private.reader_grants where permission='users.manage') users
 from private.reader_identity a cross join private.reader_installation i where a.operational
 and ((i.edition='internal' and current_setting('request.path',true) in ('/rpc/document_discovery','/rpc/unified_search','/rpc/export_chat_archive','/rpc/read_chat_archive','/rpc/rename_document',
 '/rpc/save_document_organisation','/rpc/save_course_teaching_outline'))
 or current_setting('request.path',true) in ('/rpc/attach_course_session_evidence','/rpc/file_delivery_metadata','/rpc/document_index'))"#,
    ),
    // An admin may manage any other account. Management can only manage
    // lower roles, and lecturers cannot outrank a lecturer target.
    Projection::new(
        "filing_certificate_targets",
        r#"select p.id from public.profiles p cross join private.filing_actor a
 where a.internal and a.users and p.active and p.id<>a.id
 and exists(select from private.reader_grants where permission='qualifications.verify')
 and exists(select from private.reader_grants where permission='users.roles.manage')
 and exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer'))
 and (exists(select from private.reader_roles where role='admin')
 or (exists(select from private.reader_roles where role='management')
 and not exists(select from public.user_roles where user_id=p.id and role in ('admin','management'))))"#,
    ),
    // Installer also excludes the optional website attachment registry.
    built_view!("filing_visible", visibility::filing_visible()),
    built_view!("filing_shared", visibility::filing_shared()),
    Projection::new(
        "filing_catalog",
        r#"select d.id,d.owner_id,d.uploaded_by,d.scope,d.kind,d.room_id,d.job_id,d.original_name,
 d.mime_type,d.size_bytes,d.status,d.current_version_id,d.created_at,d.deleted_at,d.client_id,
 own.id is null as current_only
 from public.documents d left join private.filing_visible own on own.id=d.id
 where current_setting('request.path',true)='/rpc/document_index'
 and (own.id is not null or exists(select from private.filing_shared x where x.id=d.id))"#,
    ),
    Projection::new(
        "filing_versions",
        r#"select v.id,v.document_id,v.version,v.status,v.created_at,v.original_name,v.mime_type,v.size_bytes,v.sha256,
 d.owner_id,d.kind,d.scope,d.job_id,d.status document_status,d.current_version_id
 from private.filing_catalog d join public.document_versions v on v.document_id=d.id
 where not d.current_only or v.id=d.current_version_id"#,
    ),
    built_view!("filing_delivery", visibility::filing_delivery()),
    Projection::new(
        "filing_search",
        r#"select d.*,o.tags personal_tags,o.folder personal_folder,o.version personal_version
 from private.filing_visible d left join private.document_organisation o on o.document_id=d.id and o.user_id=auth.uid()
 where current_setting('request.path',true)='/rpc/document_discovery'"#,
    ),
    Projection::new(
        "filing_outline",
        r#"select r.id run_id,v.id version_id,d.id document_id
 from private.filing_actor a join public.course_runs r on r.id=a.target and r.archived_at is null
 join public.document_versions v on v.id=a.version_key and v.uploaded_by=a.id and v.status='clean' and v.sha256 ~ '^[0-9a-f]{64}$'
 join private.learning_file_documents d on d.id=v.document_id and d.unfenced and d.deleted_at is null
 and d.owner_id=a.id and d.uploaded_by=a.id and d.scope='personal' and d.kind='material'
 where a.route='/rpc/save_course_teaching_outline' and a.internal
 and (a.teacher or (a.jobs and exists(select from private.reader_roles where role='admin')))
 and exists(select from public.course_sessions s where s.course_run_id=r.id and s.ends_at>now())
 and exists(select from public.jobs j join public.job_claims c on c.job_id=j.id and c.lecturer_id=a.id and c.status='confirmed'
 join public.assignment_sessions s on s.claim_id=c.id and s.released_at is null where j.course_run_id=r.id and j.status<>'archived')"#,
    ),
    Projection::new(
        "filing_course",
        r#"select c.id,c.organisation_id,a.internal,c.installed_release,c.edition,a.session_key,a.version_key
 from private.filing_actor a join private.learning_file_context c on c.id=a.target
 join public.course_sessions s on s.id=a.session_key and s.course_run_id=c.id
 where a.route='/rpc/attach_course_session_evidence' and c.premium and c.writable
 and (c.manager or c.teacher or (c.client and (a.internal or not exists(select from private.reader_roles where role in ('management','lecturer','senior_lecturer')))))"#,
    ),
    // Academy uploads are dedicated evidence and cannot be ordinary course materials.
    built_view!("filing_evidence", filing_evidence()),
];

fn filing_evidence() -> SelectStatement {
    let intake = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "academy_course_material_intake"), "x")
        .and_where(Expr::col(("x", "run_id")).equals(("c", "id")))
        .and_where(Expr::col(("x", "session_id")).equals(("c", "session_key")))
        .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
        .and_where(Expr::col(("x", "purpose")).eq("attendance_evidence"))
        .and_where(Expr::col(("x", "expected_sha256")).equals(("v", "sha256")))
        .and_where(Expr::col(("x", "release_commit")).equals(("c", "installed_release")))
        .take();
    Query::select()
        .expr_as(Expr::col(("c", "id")), "run_id")
        .columns([("c", "internal")])
        .expr_as(Expr::col(("c", "session_key")), "session_id")
        .expr_as(Expr::col(("d", "id")), "document_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .from_as(("private", "filing_course"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("c", "version_key")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .and_where(Expr::col(("d", "owner_id")).eq(uid()))
        .and_where(Expr::col(("d", "uploaded_by")).eq(uid()))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(Expr::col(("d", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(file_receipts::unfenced())
        .and_where(file_receipts::outside_support_and_billing())
        .and_where(
            Expr::col(("c", "internal"))
                .eq(true)
                .or(Expr::col(("v", "uploaded_by"))
                    .eq(uid())
                    .and(Expr::col(("v", "version")).eq(1))
                    .and(file_receipts::accepted(Expr::col(("c", "edition"))))
                    .and(Expr::exists(intake))),
        )
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("filing_","exists(select from private.filing_actor where route not in ('/rpc/document_index','/rpc/file_delivery_metadata','/rpc/document_discovery','/rpc/unified_search','/rpc/export_chat_archive','/rpc/read_chat_archive'))",&[
 ("actor_lock","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and exists(select from private.filing_actor a where (a.route='/rpc/rename_document' and resource_id=a.target and action in ('document.deleted','document.renamed')) or (a.route='/rpc/save_document_organisation' and resource_id=a.target and action='document.personal_organisation_changed') or (a.route='/rpc/save_course_teaching_outline' and resource_id=a.target and action='course.teaching_outline_saved') or (a.route='/rpc/attach_course_session_evidence' and resource_id=a.session_key and action='course.attendance_evidence_attached'))","insert"),
 ])?;
    c.install("filing_","current_setting('request.path',true)='/rpc/rename_document'",&[
 ("owned","id,original_name,deleted_at","public.documents","id in(select id from private.filing_visible) and owner_id=auth.uid()","select,update(original_name,deleted_at)"),
 ("archive","id,deleted_at","public.documents","id in(select id from private.filing_visible) and owner_id<>auth.uid() and scope in ('job_before','job_after') and kind='material' and job_id is not null and (select jobs from private.filing_actor)","select,update(deleted_at)")
 ])?;
    // Only the current mutation target, through its existing write scope.
    // A reference to any historical version protects the document. Never
    // expose contract or invoice IDs, dates, counts or counterparties.
    c.install("filing_", "current_setting('request.path',true)='/rpc/rename_document'", &[
        ("protected","id","public.documents",
        "id in(select id from private.filing_owned union all select id from private.filing_archive)
         and exists(select from public.document_versions v where v.document_id=documents.id
             and (exists(select from public.contracts c where c.document_version_id=v.id)
                 or exists(select from public.invoices i where i.document_version_id=v.id)))",
        "select(id)")
    ])?;
    c.install("filing_","current_setting('request.path',true)='/rpc/save_document_organisation'",&[
 ("label_lock","id","public.documents","id in(select id from private.filing_visible) and deleted_at is null","select,update(id)"),
 ("labels","user_id,document_id,tags,folder,version,updated_at","private.document_organisation","user_id=auth.uid() and document_id in(select id from private.filing_visible)","select,insert(user_id,document_id,tags,folder),update(tags,folder,version,updated_at)")
 ])?;
    c.install("filing_","exists(select from private.filing_outline) or exists(select from private.filing_evidence)",&[
 ("document","id","public.documents","owner_id=auth.uid() and id in(select document_id from private.filing_outline union all select document_id from private.filing_evidence)","select,update(id)"),
 ("version","id","public.document_versions","id in(select version_id from private.filing_outline union all select version_id from private.filing_evidence)","select,update(id)")
 ])?;
    c.install("filing_","exists(select from private.filing_outline)",&[
 ("outline_run","id","public.course_runs","id=(select run_id from private.filing_outline) and archived_at is null","select,update(id)"),
 ("outlines","course_run_id,lecturer_id,version_id,revision,updated_at","private.course_teaching_outlines","course_run_id=(select run_id from private.filing_outline) and lecturer_id=auth.uid()","select,insert(course_run_id,lecturer_id,version_id,revision),update(version_id,revision,updated_at)")
 ])?;
    c.install("filing_","exists(select from private.filing_course)",&[
 ("identity","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("run","id","public.course_runs","id=(select id from private.filing_course) and archived_at is null","select,update(id)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("company","id","public.organisations","id=(select organisation_id from private.filing_course) and archived_at is null","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id=(select organisation_id from private.filing_course) and enabled and activation","select,update(organisation_id)"),
 ("clients","organisation_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id=(select organisation_id from private.filing_course)","select,update(organisation_id)"),
 ("session","id","public.course_sessions","(id,course_run_id) in(select session_key,id from private.filing_course)","select,update(id)")
 ])?;
    c.install("filing_","exists(select from private.filing_evidence)",&[
 ("resources","id,run_id,version_id,audience,category,created_by,removed_at","private.course_resources","audience='client' and (run_id,version_id) in(select run_id,version_id from private.filing_evidence where internal)","select,insert(run_id,version_id,audience,category,created_by),update(removed_at)"),
 ("attachments","id,session_id,resource_id,version_id,attached_by,source","private.course_attendance_evidence","(session_id,version_id) in(select session_id,version_id from private.filing_evidence where internal or course_attendance_evidence.source='academy_scan')","select"),
 ("attach_internal","id,session_id,resource_id,version_id,attached_by","private.course_attendance_evidence","attached_by=auth.uid() and (session_id,version_id) in(select session_id,version_id from private.filing_evidence where internal) and resource_id in(select id from private.filing_resources where removed_at is null)","select,insert(session_id,resource_id,version_id,attached_by)"),
 ("attach_scan","id,session_id,version_id,attached_by,source","private.course_attendance_evidence","attached_by=auth.uid() and source='academy_scan' and (session_id,version_id) in(select session_id,version_id from private.filing_evidence where not internal)","select,insert(session_id,version_id,attached_by,source)")
 ])
}
