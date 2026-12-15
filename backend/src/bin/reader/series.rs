//! Scope financial evidence by claim before resolving payments or approvals.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "series_versions",
        "select c.id,c.mine,m.version from private.case_claims c left join private.assignment_amendments m on m.claim_id=c.id",
    ),
    Projection::new(
        "series_terms",
        r#"select c.id,c.title,c.status,c.currency,c.mine,c.total_amount,c.invoiced,
        source.contract_id,source.created_at,amendment.version,amendment.id as amendment,amendment.accepted->>'total_amount' as amended,c.company_internal
        from private.case_claims c join public.job_claims source on source.id=c.id
        left join private.assignment_amendments amendment on amendment.claim_id=c.id"#,
    ),
    Projection::new(
        "series_contracts",
        r#"select c.id as claim_id,a.id,a.version,a.kind,a.effective_from,a.expires_at,a.revoked_at
        from private.case_claims c join public.contracts a on a.user_id=c.lecturer_id
        where a.document_version_id is not null and a.status<>'draft' and (select finance from private.case_actor)"#,
    ),
    Projection::new(
        "series_exceptions",
        r#"select a.id,a.claim_id,a.amount,a.due_on,a.contract_version,a.currency,a.approved_at,a.basis,
        a.revoked_at,c.mine from private.invoice_exception_approvals a join private.case_claims c on c.id=a.claim_id"#,
    ),
    Projection::new(
        "series_approvals",
        r#"select a.id,a.claim_id,a.currency,a.kind,a.contract_version,a.gross_amount,a.credit_amount,
        a.due_on,a.approved_at,a.note,a.basis,a.credited_payment_ids,a.revoked_at,c.mine
        from private.invoice_series_approvals a join private.case_claims c on c.id=a.claim_id"#,
    ),
    Projection::new(
        "series_corrections",
        r#"select a.id,a.claim_id,a.currency,a.contract_version,a.reviewed_total,a.credited,a.due_on,
        a.note,a.proposed_at,a.responded_at,a.dispute_note,a.withdrawn_at,a.withdrawal_note,a.accepted,
        a.basis,a.credited_payment_ids,c.mine from private.invoice_series_corrections a join private.case_claims c on c.id=a.claim_id"#,
    ),
    Projection::new(
        "series_repayments",
        r#"select r.correction_id,r.id,r.amount,r.received_on,r.reference,r.recorded_at,r.voided_at,r.void_note
        from private.invoice_series_repayments r join private.series_corrections a on a.id=r.correction_id"#,
    ),
    Projection::new(
        "series_items",
        r#"select item.claim_id,item.interim,i.id,i.status,i.number,i.series_approval_id
        from public.invoice_items item join private.case_claims c on c.id=item.claim_id
        join public.invoices i on i.id=item.invoice_id where item.active"#,
    ),
    Projection::new(
        "series_payments",
        r#"select item.claim_id,p.id,p.invoice_id,i.number,p.amount,p.paid_at,p.voided_at,item.active,item.interim
        from public.invoice_items item join private.case_claims c on c.id=item.claim_id
        join public.invoices i on i.id=item.invoice_id join public.payment_records p on p.invoice_id=i.id"#,
    ),
];

pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    let manager = "(select finance from private.case_actor)";
    let defs:&[super::commands::Definition]=&[
        ("zone","time_zone","public.profiles","id=auth.uid() and (select finance from private.case_actor)","select"),
        ("exception","id,claim_id,contract_id,request_id,contract_version,basis,amount,currency,due_on,approved_by,approval_note,revoked_at,revoked_by,revocation_note",
          "private.invoice_exception_approvals",manager,
          "select,insert(claim_id,contract_id,request_id,contract_version,basis,amount,currency,due_on,approved_by,approval_note),update(revoked_at,revoked_by,revocation_note)"),
        ("entry","id,claim_id,contract_id,contract_version,kind,currency,gross_amount,credit_amount,credited_payment_ids,due_on,basis,note,approved_by,client_id,revoked_at,revoked_by,revocation_note",
          "private.invoice_series_approvals",manager,
          "select,insert(claim_id,contract_id,contract_version,kind,currency,gross_amount,credit_amount,credited_payment_ids,due_on,basis,note,approved_by,client_id),update(revoked_at,revoked_by,revocation_note)"),
        ("correction","id,claim_id,contract_id,contract_version,currency,reviewed_total,credited,credited_payment_ids,basis,due_on,note,proposed_by,client_id,withdrawn_at,withdrawn_by,withdrawal_note,accepted",
          "private.invoice_series_corrections","(select finance from private.case_actor) and exists(select from private.case_claims c where c.id=claim_id and not c.mine)",
          "select,insert(claim_id,contract_id,contract_version,currency,reviewed_total,credited,credited_payment_ids,basis,due_on,note,proposed_by,client_id),update(withdrawn_at,withdrawn_by,withdrawal_note)"),
        ("response","id,claim_id,basis,credited_payment_ids,withdrawn_at,responded_at,accepted,dispute_note","private.invoice_series_corrections",
          "(select lecturer from private.case_actor) and exists(select from private.case_claims c where c.id=claim_id and c.mine)",
          "select,update(responded_at,accepted,dispute_note)"),
        ("repayment","id,correction_id,amount,received_on,reference,recorded_by,client_id,voided_at,voided_by,void_note","private.invoice_series_repayments",
          "exists(select from private.series_write_correction c where c.id=correction_id)",
          "select,insert(correction_id,amount,received_on,reference,recorded_by,client_id),update(voided_at,voided_by,void_note)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events",
         "actor_id=auth.uid() and (
          (action in ('invoice.exception_approved','invoice.exception_revoked') and exists(select from private.series_write_exception where id=resource_id))
          or (action in ('invoice.series_approved','invoice.series_revoked') and exists(select from private.series_write_entry where id=resource_id))
          or (action in ('invoice.series_correction_proposed','invoice.series_correction_withdrawn') and exists(select from private.series_write_correction where id=resource_id))
          or (action in ('invoice.series_correction_acknowledged','invoice.series_correction_disputed') and exists(select from private.series_write_response where id=resource_id))
          or (action in ('invoice.series_repayment_recorded','invoice.series_repayment_voided') and exists(select from private.series_write_repayment where id=resource_id)))",
         "insert"),
    ];
    access.install(
        "series_write_",
        "exists(select from private.case_actor)",
        defs,
    )
}
