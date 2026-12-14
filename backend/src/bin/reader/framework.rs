//! Limited document evidence for the framework agreement workflow. The
//! separate file gateway continues to authorize all access to PDF bytes.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "framework_permissions",
        r#"select
        exists(select from private.reader_grants where permission='finance.gross.read') as gross,
        exists(select from private.reader_roles where role='client') as client,
        exists(select from private.reader_roles where role in ('admin','management')) as staff,
        exists(select from private.reader_grants where permission='organisations.manage') and
        exists(select from private.reader_grants where permission='contracts.manage') as manage
        from private.installation_identity where singleton and edition='internal' and (select operational from private.reader_identity)"#,
    ),
    Projection::new(
        "framework_companies",
        r#"select o.id,o.time_zone,o.name,p.staff and p.manage as reviewer,
        p.gross or m.organisation_id is not null as listed,p.client,
        (p.client and m.organisation_id is not null) or (not p.client and p.manage) as dossier
        from public.organisations o cross join private.framework_permissions p
        left join private.dashboard_memberships m on m.organisation_id=o.id
        where o.archived_at is null and (p.gross or m.organisation_id is not null or (not p.client and p.manage))"#,
    ),
    Projection::new(
        "framework_evidence",
        r#"select f.organisation_id,d.id,d.created_at,d.original_name,
        f.shared_with_company,v.scanner_version,r.approved,r.valid_until
        from private.organisation_contract_files f join private.framework_companies c on c.id=f.organisation_id
        join public.documents d on d.id=f.document_id and d.current_version_id=f.version_id
        join public.document_versions v on v.id=f.version_id and v.document_id=d.id
        left join private.organisation_contract_reviews r on r.document_id=d.id
        where f.retained_at is not null and d.kind='organisation_contract' and d.deleted_at is null
        and d.status='clean' and v.status='clean' and v.mime_type='application/pdf' and v.version=1 and v.sha256=f.expected_sha256
        and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
            or (op.status<>'completed' and op.target_id in (d.owner_id,d.uploaded_by,d.job_id,d.room_id,f.organisation_id,d.current_version_id)))
        and not exists(select from private.deletion_storage_fences fence where fence.path=v.object_path
            and fence.bucket in ('portal-clean','portal-quarantine'))"#,
    ),
    Projection::new(
        "framework_status",
        r#"select f.organisation_id,f.shared_with_company,f.scanner_version,f.approved,f.valid_until
        from private.framework_evidence f join private.framework_companies c on f.organisation_id=c.id where c.listed"#,
    ),
    Projection::new(
        "framework_files",
        r#"select f.* from private.framework_evidence f join private.framework_companies c
        on f.organisation_id=c.id where c.dossier and (not c.client or f.shared_with_company)"#,
    ),
    Projection::new(
        "contract_staff",
        r#"select exists(select from private.reader_grants where permission='contracts.manage')
        and exists(select from private.reader_roles where role in ('admin','management'))
        and (select operational from private.reader_identity) as allowed"#,
    ),
    Projection::new(
        "contract_accounts",
        r#"select id from public.profiles p where p.active
        and (select allowed from private.contract_staff)
        and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer','admin','owner'))"#,
    ),
    Projection::new(
        "contract_candidates",
        r#"select d.owner_id,d.id as document_id,d.created_at,v.id as version_id,v.original_name,v.sha256
        from public.documents d join public.document_versions v on v.document_id=d.id and v.id=d.current_version_id
        where (select allowed from private.contract_staff) and d.scope='personal' and d.kind='contract' and d.deleted_at is null
        and d.status='clean' and v.status='clean' and v.mime_type='application/pdf' and v.sha256 is not null
        and not exists(select from public.contracts registered where registered.document_version_id=v.id)
        and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
          or (op.status<>'completed' and op.target_id in (d.owner_id,d.uploaded_by,d.job_id,d.room_id,v.id)))
        and not exists(select from private.deletion_storage_fences fence where fence.path=v.object_path
          and fence.bucket in ('portal-clean','portal-quarantine'))"#,
    ),
];

pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    let definitions: &[super::commands::Definition] = &[
        (
            "decisions",
            "document_id,approved,valid_until",
            "private.organisation_contract_reviews r",
            "exists(select from private.framework_files f join private.framework_companies c on f.organisation_id=c.id where c.reviewer and f.id=r.document_id)",
            "select,insert,update(approved,valid_until)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events a",
            "actor_id=auth.uid() and action='organisation.contract_reviewed' and exists(select from private.framework_decisions r where r.document_id=a.resource_id)",
            "insert",
        ),
    ];
    access.install("framework_", "true", definitions)?;
    let definitions: &[super::commands::Definition] = &[
        (
            "versions",
            "id,user_id,status,effective_from,expires_at,version,title,kind,parent_contract_id,document_version_id,document_sha256,registered_by,client_id",
            "public.contracts",
            "true",
            "select,insert(user_id,status,effective_from,expires_at,version,title,kind,parent_contract_id,document_version_id,document_sha256,registered_by,client_id)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            "actor_id=auth.uid() and action='contract.executed_version_registered' and exists(select from private.contract_versions v where v.id=resource_id and v.registered_by=auth.uid())",
            "insert",
        ),
        (
            "notice",
            "user_id,kind,resource_id,id,created_at",
            "public.notifications",
            "kind='contract_available' and exists(select from private.contract_versions v where v.id=resource_id and v.user_id=notifications.user_id and v.registered_by=auth.uid())",
            "select(id,created_at),insert(user_id,kind,resource_id)",
        ),
    ];
    access.install(
        "contract_",
        "(select allowed from private.contract_staff)",
        definitions,
    )
}
