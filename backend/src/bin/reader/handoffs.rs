use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "waiting_own",
        r#"select w.job_id,w.joined_at,j.title,j.status,v.id is not null as visible,
 r.teaching_language,p.teaching_languages as languages,m.teaching_languages as required,m.qualification_topics::text[] as qualifications,
 m.document_evidence_required as evidence,
 exists(select from private.lecturer_takeover_exemptions x where x.lecturer_id=auth.uid()) as exempt
 from private.job_waitlist w join private.reader_teacher_jobs u on u.id=w.job_id
 join public.jobs j on j.id=w.job_id left join private.reader_visible_jobs v on v.id=j.id
 left join public.course_runs r on r.id=j.course_run_id
 left join private.lecturer_matching_preferences p on p.user_id=w.user_id
 left join private.job_matching_requirements m on m.job_id=w.job_id
 where w.user_id=auth.uid()"#,
    ),
    Projection::new(
        "waiting_subjects",
        r#"select s.job_id,s.topic_id from private.waiting_own w join public.job_requirements s using(job_id)"#,
    ),
    Projection::new(
        "waiting_times",
        r#"select t.job_id,t.ends_at from private.waiting_own w join public.job_sessions t using(job_id)"#,
    ),
    Projection::new(
        "handoff_history",
        r#"select s.id,s.job_id,s.original_claim_id,s.target_user_id,target.display_name target_name,proposer.display_name proposer_name,
 s.target_user_id=a.id recipient,s.proposed_by=a.id proposer,c.lecturer_id=a.id original,a.manager,
 s.pricing_context is not null priced,s.reason,s.status,s.expires_at,s.created_at,s.accepted_claim_id,
 exists(select from private.reader_customer_jobs j where j.id=s.job_id) released,
 exists(select from private.reader_grants where permission='finance.gross.read') gross
 from private.job_substitutions s join public.job_claims c on c.id=s.original_claim_id cross join private.market_actor a
 join public.profiles target on target.id=s.target_user_id join public.profiles proposer on proposer.id=s.proposed_by
 where s.target_user_id=a.id or s.proposed_by=a.id or c.lecturer_id=a.id or a.manager"#,
    ),
    Projection::new(
        "handoff_quotes",
        r#"select s.id,s.quote,s.quote_hash from private.job_substitutions s join private.handoff_history h using(id)
 where h.gross or (h.recipient and h.priced)"#,
    ),
    Projection::new(
        "handoff_terms",
        r#"select s.id,s.quote - array['amount','total_amount','currency','rate_unit','terms','terms_version'] as terms
 from private.job_substitutions s join private.handoff_history h using(id)
 where not (h.gross or (h.recipient and h.priced))"#,
    ),
    Projection::new(
        "handoff_source",
        r#"select c.id,c.job_id,c.lecturer_id,c.status,c.currency,c.rate_unit,c.amount,c.total_amount,c.terms,c.terms_version,
 j.title,j.customer_name,j.location,j.delivery_type,j.time_zone,j.status job_status,j.capacity,j.lifecycle_version,j.requires_contract,j.company_internal,
 r.organisation_id,r.own_lecturers_only,r.archived_at,
 o.pricing_mode,o.organisation_id as customer,o.gross_amount,o.gross_total_amount,o.currency as gross_currency,
 o.platform_percent,o.platform_total_amount,o.regular_percent,o.senior_percent,o.policy_version,o.platform_percent_override,
 o.platform_share_fixed_total,o.platform_share_per_teaching_day,o.training_components,o.training_creation_preset,
 l.claim_id as ledger,l.organisation_id as booked_customer,l.currency as booked_currency,l.gross_amount as booked_rate,l.gross_total_amount as booked_total,
 l.platform_percent as booked_percent,l.platform_total_amount as booked_platform,l.lecturer_net_amount as booked_net,l.lecturer_net_total_amount as booked_fee,
 exists(select from public.invoice_items i where i.claim_id=c.id) invoiced
 from private.release_target a join public.job_claims c on c.id=a.id join public.jobs j on j.id=c.job_id
 left join public.course_runs r on r.id=j.course_run_id left join private.job_commission_offers o on o.job_id=j.id
 left join private.claim_revenue_ledger l on l.claim_id=c.id
 where current_setting('request.path',true) in ('/rpc/request_replacement','/rpc/claim_replacement','/rpc/substitution_candidates','/rpc/propose_job_substitution','/rpc/respond_job_substitution')"#,
    ),
    Projection::new(
        "handoff_dates",
        r#"select t.id,t.starts_at,t.ends_at,t.released_at,d.defaults->>'mode' as mode,d.overrides_enabled,ov.config->>'mode' as override_mode
 from private.release_target a join public.assignment_sessions t on t.claim_id=a.id
 left join public.job_sessions s on s.job_id=a.job_id and s.starts_at=t.starts_at and s.ends_at=t.ends_at
 left join private.training_course_delivery d on d.course_run_id=a.course_run_id
 left join private.training_session_delivery ov on ov.course_session_id=s.course_session_id"#,
    ),
    Projection::new(
        "handoff_parties",
        r#"select s.id,s.job_id,s.original_claim_id,s.target_user_id,s.proposed_by,c.lecturer_id,
 exists(select from public.profiles p join public.user_roles u on u.user_id=p.id join public.role_permissions rp on rp.role=u.role
 where p.id=s.proposed_by and p.active and rp.permission='jobs.manage') proposer_can_manage
 from private.job_substitutions s join private.handoff_history h using(id) join public.job_claims c on c.id=s.original_claim_id"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("handoff_close_","exists(select from private.release_target)",&[
 ("pending","id,status,resolved_at,target_user_id","private.job_substitutions","original_claim_id=(select id from private.release_target)","select,update(status,resolved_at)"),
 ("notice","user_id,kind,resource_id","public.notifications","kind='substitution_closed' and exists(select from private.handoff_close_pending x where x.id=notifications.resource_id and x.target_user_id=notifications.user_id)","select,insert"),
 ("market","id,status,version","private.replacement_offers","original_claim_id=(select id from private.release_target) and current_setting('request.path',true) in ('/rpc/respond_job_substitution','/rpc/report_assignment_sick_day')","select,update(status,version)"),
 ("events","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='replacement.superseded_by_directed_handover' and resource_id in (select id from private.handoff_close_market)","insert")
 ])?;
    c.install("handoff_write_","exists(select from private.market_actor) and current_setting('request.path',true) in ('/rpc/request_replacement','/rpc/claim_replacement','/rpc/propose_job_substitution','/rpc/respond_job_substitution')",&[
 ("people","id,active","public.profiles","true","select,update(id)"),
 ("offers","id,job_id,original_claim_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,pricing_context,status,expires_at,accepted_claim_id,accept_request_id,resolved_at","private.job_substitutions","proposed_by=auth.uid() or target_user_id=auth.uid() or exists(select from private.release_claims c where c.id=job_substitutions.original_claim_id) or (select manager from private.market_actor)","select,update(status,resolved_at,accepted_claim_id,accept_request_id)"),
 ("new","id,job_id,original_claim_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,pricing_context,expires_at","private.job_substitutions","proposed_by=auth.uid() and original_claim_id=(select id from private.release_target) and job_id=(select job_id from private.release_target)","insert,select(id)"),
 ("jobs","id","public.jobs","id in (select job_id from private.handoff_parties) or id=(select job_id from private.release_target)","select,update(id)"),
 ("claims","id,status,lecturer_id,job_id","public.job_claims","id in (select original_claim_id from private.handoff_parties) or id=(select id from private.release_target) or lecturer_id=auth.uid()","select,update(id)"),
 ("notices","user_id,kind,resource_id","public.notifications","kind in ('substitution_proposed','substitution_closed') and exists(select from private.handoff_parties p where p.id=notifications.resource_id and notifications.user_id in (p.target_user_id,p.proposed_by,p.lecturer_id))","select,insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('assignment.substitution_proposed','assignment.substitution_accepted','assignment.substitution_decline','assignment.substitution_withdraw')","insert"),
 ("waiting","user_id,job_id","private.job_waitlist","user_id=auth.uid() and job_id=(select job_id from private.release_target)","select,delete")
 ])?;
    c.install("waiting_","exists(select from private.market_actor) and current_setting('request.path',true)='/rpc/set_job_waitlist'",&[
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("interests","user_id,job_id","private.job_waitlist","user_id=auth.uid()","select,delete"),
 ("notices","user_id,kind,resource_id","public.notifications","user_id=auth.uid() and kind='job_waitlist_available'","select,delete")
 ])
}

pub(super) fn separate_writers(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    for (table, name, handler) in [
        (
            "public.job_claims",
            "close_cancelled_substitutions",
            "close_cancelled_substitutions",
        ),
        (
            "public.job_claims",
            "supersede_assignment_withdrawals",
            "supersede_assignment_withdrawals",
        ),
        (
            "private.job_substitutions",
            "reconcile_directed_marketplace_offer",
            "reconcile_directed_marketplace_offer_trigger",
        ),
    ] {
        let shape = format!("CREATE TRIGGER {name} AFTER UPDATE OF status ON {table} FOR EACH ROW");
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{handler}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape} EXECUTE FUNCTION private.{handler}()$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust handoff v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} after update of status on {table} for each row
 when (session_user<>'{login}'::name or current_setting('luminovia.handoff',true) is distinct from 'rust-v1')
 execute function private.{handler}();
comment on trigger {name} on {table} is 'Luminovia Rust handoff v1';"#
        )?;
    }
    Ok(())
}
