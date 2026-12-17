//! Strict registries take precedence over ordinary ownership. A personal
//! annotation is always joined by both document and authenticated account.
use super::{
    Projection,
    commands::{Commands, uid},
};
use crate::file_receipts;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "book_documents",
        r#"select v.id,v.document_id from public.document_versions v
 join public.documents d on d.id=v.document_id and d.deleted_at is null and d.kind='invoice' and d.scope='personal'
 where exists(select from private.book_invoices i where i.document_version_id=v.id and i.user_id=d.owner_id)
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and not exists(select from private.support_attachments x where x.document_id=d.id)
 and not exists(select from private.accounting_customer_invoices x where x.document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes x where x.document_id=d.id)
 and not exists(select from private.company_invoice_intakes x where x.document_id=d.id)"#,
    ),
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
    Projection::new(
        "filing_visible",
        r#"select d.id,d.owner_id,d.uploaded_by,d.scope,d.kind,d.room_id,d.job_id,d.original_name,
 d.mime_type,d.size_bytes,d.status,d.current_version_id,d.created_at,d.deleted_at,d.client_id,d.message_only
 from private.filing_actor a cross join public.documents d
 where (a.internal or a.route in ('/rpc/file_delivery_metadata','/rpc/document_index')) and (a.route in ('/rpc/document_index','/rpc/document_discovery','/rpc/unified_search','/rpc/export_chat_archive','/rpc/read_chat_archive') or (a.route in ('/rpc/rename_document','/rpc/save_document_organisation','/rpc/file_delivery_metadata') and d.id=a.target))
 and d.deleted_at is null and d.kind in ('material','chat','cv','certificate','contract','invoice','avatar')
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and case
 when exists(select from private.accounting_customer_credit_notes n where n.document_id=d.id) then
 a.gross and d.status='clean' and d.kind='invoice'
 when exists(select from private.company_invoice_intakes x where x.document_id=d.id) then
 d.status='clean' and exists(select from private.company_invoice_intakes x
 join public.document_versions v on v.id=x.document_version_id and v.document_id=x.document_id
 where x.document_id=d.id and x.status in ('pending','approved') and v.status='clean' and d.current_version_id=v.id
 and (a.gross or (a.jobs and exists(select from private.reader_roles where role='management')
 and exists(select from private.reader_grants where permission='organisations.manage'))
 or x.organisation_id in(select organisation_id from private.dashboard_memberships)))
 when exists(select from private.accounting_customer_invoices i where i.document_id=d.id) then
 d.status='clean' and d.kind='invoice' and exists(select from private.accounting_customer_invoices i
 where i.document_id=d.id and (a.gross or i.organisation_id in(select organisation_id from private.dashboard_memberships)))
 when d.kind='material' and d.scope in ('job_before','job_after') and not exists(select from private.reader_visible_jobs j where j.id=d.job_id) then false
 when d.scope='personal' and d.kind='certificate' and d.uploaded_by=a.id and d.owner_id in(select id from private.filing_certificate_targets) then true
 else (d.scope not in ('job_before','job_after') or a.jobs or a.teacher)
 and (d.scope<>'personal' or d.kind<>'contract' or d.owner_id=a.id
 or (d.uploaded_by=a.id and exists(select from private.reader_grants where permission='contracts.manage')))
 and (not d.message_only or (d.scope='room' and d.kind='chat' and d.room_id in(select id from private.reader_task_rooms)
 and (d.owner_id=a.id or exists(select from public.messages m where m.document_id=d.id and m.room_id=d.room_id and m.deleted_at is null))))
 and case
 when exists(select from private.support_attachments x where x.document_id=d.id) then
 exists(select from private.support_attachments x join private.support_tickets t on t.id=x.ticket_id
 where x.document_id=d.id and (a.support or (not x.internal and t.requester_id=a.id)))
 when d.scope='room' then d.room_id in(select id from private.reader_task_rooms)
 when d.scope='personal' then d.owner_id=a.id or (d.kind='cv' and a.users)
 or (d.kind='contract' and exists(select from private.reader_grants where permission='contracts.read'))
 or (d.kind='invoice' and exists(select from private.reader_grants where permission='finance.manage'))
 else a.jobs or exists(select from public.job_claims c where c.job_id=d.job_id and c.lecturer_id=a.id and c.status='confirmed')
 or (d.scope='job_before' and a.teacher and exists(select from public.jobs j where j.id=d.job_id and j.status='published'))
 end end"#,
    ),
    Projection::new(
        "filing_shared",
        r#"select d.id from private.filing_actor a cross join public.documents d
 where (a.route='/rpc/document_index' or (a.route='/rpc/file_delivery_metadata' and a.target=d.id))
 and d.deleted_at is null and not exists(select from private.learning_file_fences f where f.id=d.id)
 and (a.internal and d.scope='personal' and d.kind='material' and d.status='clean'
 and exists(select from public.document_versions cur where cur.id=d.current_version_id and cur.document_id=d.id
 and cur.status='clean'
 and ((a.jobs and exists(select from private.reader_grants where permission='courses.manage')
 and (exists(select from private.training_block_internal_documents n where n.document_version_id=cur.id and n.sha256=cur.sha256)
 or exists(select from private.training_block_document_links l where l.document_version_id=cur.id and l.sha256=cur.sha256)))
 or (a.teacher and exists(select from private.training_block_document_links l
 join private.reader_visible_jobs j on j.id=l.job_id
 join public.job_claims c on c.job_id=l.job_id and c.lecturer_id=a.id and c.status='confirmed'
 where l.document_version_id=cur.id and l.sha256=cur.sha256 and l.release_to_lecturers)))))"#,
    ),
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
    Projection::new(
        "filing_delivery",
        // Preserve the existing view columns. A version request can only
        // supply that version's facts, never inherit a newer clean status.
        r#"select item.id,d.owner_id,d.scope,d.kind,d.room_id,d.job_id,d.current_version_id,
 item.original_name,item.mime_type,item.size_bytes,item.status,item.object_path,item.sha256
 from private.filing_actor a join public.documents d on d.id=a.target
 cross join lateral (
   select d.id,d.original_name,d.mime_type,d.size_bytes,d.status,null::text object_path,null::text sha256
   where a.version_key is null
   union all
   select v.id,v.original_name,v.mime_type,v.size_bytes,v.status,v.object_path,v.sha256
   from public.document_versions v where v.document_id=d.id and v.id=a.version_key
 ) item
 where a.route='/rpc/file_delivery_metadata'
 and d.deleted_at is null and not exists(select from private.learning_file_fences f where f.id=d.id)
 and (exists(select from private.filing_visible x where x.id=d.id)
 or (exists(select from private.filing_shared x where x.id=d.id) and (a.version_key is null or a.version_key=d.current_version_id)))"#,
    ),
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
    let not_exists =
        |schema: &'static str, table: &'static str, alias: &'static str, column: &'static str| {
            Expr::not(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as((schema, table), alias)
                    .and_where(Expr::col((alias, column)).equals(("d", "id")))
                    .take(),
            ))
        };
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
        .and_where(not_exists(
            "private",
            "support_attachments",
            "x",
            "document_id",
        ))
        .and_where(not_exists(
            "private",
            "accounting_customer_invoices",
            "x",
            "document_id",
        ))
        .and_where(not_exists(
            "private",
            "accounting_customer_credit_notes",
            "x",
            "document_id",
        ))
        .and_where(Expr::not(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_invoice_intakes"), "x")
                .and_where(Expr::col(("x", "document_id")).equals(("d", "id")))
                .and_where(Expr::col(("x", "status")).eq("pending"))
                .take(),
        )))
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
