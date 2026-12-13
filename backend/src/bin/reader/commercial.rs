use super::{
    Projection,
    commands::{Commands, Definition},
};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "commercial_scope",
        r#"select p.id,
        exists(select from private.reader_grants where permission='contracts.manage') as manage,
        exists(select from private.reader_grants where permission='contracts.read') as records,
        exists(select from private.reader_grants where permission='finance.manage') as finance,
        exists(select from private.reader_grants where permission='finance.gross.read') as gross,
        exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) as lecturer
        from public.profiles p where p.id=auth.uid() and (select operational from private.reader_identity)"#,
    ),
    Projection::new(
        "commercial_accounts",
        r#"select p.id,p.display_name from public.profiles p cross join private.commercial_scope a
        where a.id=p.id or ((a.manage or a.records or a.finance) and p.active
        and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer','admin','owner')))"#,
    ),
    Projection::new(
        "commercial_contracts",
        r#"select c.id,c.user_id,p.display_name as user_name,c.title,c.kind,
        c.parent_contract_id,c.status,c.effective_from,c.expires_at,c.version,c.document_version_id,v.document_id,c.document_sha256,
        x.created_at as acknowledged_at,c.created_at from public.contracts c join public.profiles p on p.id=c.user_id
        left join public.document_versions v on v.id=c.document_version_id
        left join public.contract_acceptances x on x.contract_id=c.id and x.user_id=c.user_id
        cross join private.commercial_scope a where a.manage or a.records or c.user_id=a.id"#,
    ),
    Projection::new(
        "spend_companies",
        r#"select o.id,o.name from public.organisations o cross join private.commercial_scope a
        where a.gross or exists(select from private.dashboard_memberships m where m.organisation_id=o.id)"#,
    ),
    Projection::new(
        "spend_requests",
        r#"select r.organisation_id,r.payload->>'currency' as currency,r.job_id,r.status,
        j.status as job_status,r.payload ? 'own_lecturers_only' as internal,r.payload->>'gross_total_amount' as requested,
        o.gross_total_amount,j.capacity,r.id,r.created_at,r.payload,o.gross_amount from private.client_course_requests r
        join private.spend_companies a on a.id=r.organisation_id left join public.jobs j on j.id=r.job_id
        left join private.job_commission_offers o on o.job_id=r.job_id and o.organisation_id=r.organisation_id"#,
    ),
    Projection::new(
        "spend_offers",
        r#"select o.organisation_id,o.currency,o.job_id,j.status,o.gross_total_amount,j.capacity
        from private.job_commission_offers o join private.spend_companies a on a.id=o.organisation_id
        join public.jobs j on j.id=o.job_id where not exists(select from private.client_course_requests r where r.job_id=j.id)"#,
    ),
    Projection::new(
        "spend_claims",
        r#"select l.organisation_id,l.job_id,l.currency,l.gross_total_amount,p.id as teacher,p.display_name
        from private.claim_revenue_ledger l join private.spend_companies a on a.id=l.organisation_id
        join public.job_claims c on c.id=l.claim_id and c.status='confirmed'
        join public.profiles p on p.id=l.lecturer_id"#,
    ),
    Projection::new(
        "spend_teachers",
        r#"select c.job_id,c.id,c.created_at,p.id as teacher,p.display_name from public.job_claims c
        join public.profiles p on p.id=c.lecturer_id where c.status='confirmed'
        and exists(select from private.spend_requests r where r.job_id=c.job_id)"#,
    ),
    Projection::new(
        "spend_members",
        r#"select o.id,o.name,o.time_zone from public.organisations o
        join private.dashboard_memberships m on m.organisation_id=o.id"#,
    ),
    Projection::new(
        "spend_ledger",
        r#"select l.organisation_id,l.accepted_at,l.currency,l.gross_total_amount
        from private.claim_revenue_ledger l join private.dashboard_memberships m on m.organisation_id=l.organisation_id"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let definitions:&[Definition]=&[
        ("status","id,user_id,status,expires_at,revoked_at","public.contracts",
         "(select manage from private.commercial_scope)","select,update(status,revoked_at)"),
        ("receipts","id,user_id,contract_id,client_id,document_sha256","public.contract_acceptances",
          "user_id=auth.uid() and exists(select from private.commercial_contracts c where c.id=contract_id and c.user_id=auth.uid()
           and c.document_version_id is not null and c.document_sha256=contract_acceptances.document_sha256)",
          "select,insert(user_id,contract_id,client_id,document_sha256)"),
        ("activity","actor_id,action,resource_id,details","public.audit_events",
         "actor_id=auth.uid() and ((action='contract.status_changed' and exists(select from private.commercial_status s where s.id=resource_id))
           or (action='contract.receipt_acknowledged' and exists(select from private.commercial_receipts r where r.contract_id=resource_id)))",
          "insert"),
    ];
    access.install(
        "commercial_",
        "exists(select from private.commercial_scope)",
        definitions,
    )
}
