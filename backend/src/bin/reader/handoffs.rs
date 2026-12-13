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
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("waiting_","exists(select from private.market_actor) and current_setting('request.path',true)='/rpc/set_job_waitlist'",&[
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("interests","user_id,job_id","private.job_waitlist","user_id=auth.uid()","select,delete"),
 ("notices","user_id,kind,resource_id","public.notifications","user_id=auth.uid() and kind='job_waitlist_available'","select,delete")
 ])
}
