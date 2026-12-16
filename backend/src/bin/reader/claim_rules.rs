//! Writer-only facts on the specific authorized job, lecturer and request.
//! All admission decisions are in the claim command. No names or prices.
use crate::revision_compat::query_predicate;
use std::io::{self, Write};
#[path = "claim_rules/hooks.rs"]
mod hooks;

// Keep the previous reader statements in the exact allowlists while rolling
// out the matching backend. The surrounding role, route and actor checks
// still apply to every statement.
const LEGACY_WINDOWS_HASH: &str =
    "6d97f942477a8bde15f18f63a87f1eef0cfd1c554d7aeb56fe23a15e96660648";
const LEGACY_JOB_LOCK_HASH: &str =
    "7745c7dff4479db7aefd2765e3a067e413c194d0a610490bd7dc4cbc9b5d30a8";

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    use luminovia_backend::invoice_repository::{job_lock_statement, windows_statement};
    let windows = query_predicate(
        "claim_rule_windows",
        &[&windows_statement()],
        &[LEGACY_WINDOWS_HASH],
    )?;
    let job_lock = query_predicate(
        "claim_rule_locked_job",
        &[&job_lock_statement()],
        &[LEGACY_JOB_LOCK_HASH],
    )?;
    writeln!(
        out,
        r#"create or replace view private.claim_rule_context with (security_barrier=true) as
 with recursive input as (
  select nullif(current_setting('luminovia.claim_job',true),'')::uuid job,
         nullif(current_setting('luminovia.claim_person',true),'')::uuid person,
         nullif(current_setting('luminovia.claim_request',true),'')::uuid request_id,
         current_setting('request.path',true) route
  where session_user='{login}'::name and exists(select from private.market_actor)
 ), a as (
  select i.* from input i where i.request_id is not null and (
    exists(select from private.allocation_scope s where s.offer=i.job and s.teacher=i.person)
    or (i.route in ('/rpc/import_course_json','/rpc/import_course_json_batch_item')
        and exists(select from private.import_jobs j where j.id=i.job)
        and exists(select from private.exchange_teachers p where p.id=i.person))
    or (i.route='/rpc/platform_json_plan'
        and exists(select from private.plan_cat_actor x where x.management and x.jobs and x.courses and x.job=i.job)
        and exists(select from private.plan_cat_records j where j.id=i.job)
        and exists(select from private.plan_cat_quote p where p.id=i.person)))
 ), ancestry(job) as (
   select job from a union select c.job_id from ancestry x
   join private.emergency_assignment_days e on x.job=e.job_id
   join public.job_claims c on c.id=e.source_claim_id
 )
 select
 exists(select from public.job_claims c join private.company_lecturer_decisions d on d.claim_id=c.id
   where c.job_id=a.job and c.lecturer_id=a.person and d.decision='rejected' and d.rejection_released_at is null) rejected,
 exists(select from private.company_lecturer_blocks b where b.lecturer_id=a.person and b.blocked and
   (b.organisation_id=r.organisation_id
    or exists(select from private.job_commission_offers o where o.job_id=a.job and o.organisation_id=b.organisation_id)
    or exists(select from private.client_course_requests q join ancestry x on x.job=q.job_id where q.organisation_id=b.organisation_id))) blocked,
 exists(select from public.job_claims c where c.job_id=a.job and c.lecturer_id=a.person and c.status='confirmed') accepted,
 r.id is not null and j.company_internal internal_course,r.own_lecturers_only,
 exists(select from private.course_json_staffing_context c where c.transaction_id=pg_current_xact_id_if_assigned()
   and c.course_run_id=r.id and c.lecturer_id=a.person) direct_staffing,
 exists(select from private.company_lecturers l join public.profiles p on p.id=l.lecturer_id and p.active
   join public.user_roles u on u.user_id=p.id and u.role in ('lecturer','senior_lecturer')
   where l.organisation_id=r.organisation_id and l.lecturer_id=a.person) roster,
 j.status::text status,pub.state::text state,pub.audience::text audience,pub.selection_ends_at,
 exists(select from private.job_publication_invitees v where v.job_id=a.job and v.lecturer_id=a.person and v.cancelled_at is null) invited,
 b.job_id is not null training,b.authorized_publication,b.provisional,j.claim_deadline,
 q.state::text qualification,
 actor.id=a.person and actor.teacher self_teacher,
 actor.manager and exists(select from private.reader_grants where permission='courses.manage') manager,
 exists(select from private.training_block_assignment_approvals h where h.job_id=a.job and h.lecturer_id=a.person
   and h.approved_by=actor.id and h.request_id=a.request_id) approved,
 a.job,a.person,b.organisation_id,b.module_key,
 exists(select from private.job_commission_offers o where o.job_id=a.job) commissioned,
 exists(select from public.job_claims c where c.job_id=a.job and c.status='confirmed') occupied
 from a join public.jobs j on j.id=a.job
 left join public.course_runs r on r.id=j.course_run_id
 left join private.job_publication_plans pub on pub.job_id=a.job
 left join private.training_block_imports b on b.job_id=a.job
 left join private.training_module_qualifications q on q.organisation_id=b.organisation_id and q.module_key=b.module_key and q.lecturer_id=a.person
 cross join private.market_actor actor;
 revoke all on private.claim_rule_context from public,anon,service_role,authenticated;
 create or replace view private.claim_rule_windows with(security_barrier=true) as
 with facts as materialized (select * from private.claim_rule_context
 where {windows})
 select f.rejected,f.blocked,f.accepted,f.internal_course,f.own_lecturers_only,f.direct_staffing,f.roster,
 f.status,f.state,f.audience,f.selection_ends_at,f.invited,f.training,f.authorized_publication,f.provisional,
 f.claim_deadline,f.qualification,f.self_teacher,f.manager,f.approved,f.commissioned,f.occupied,
 bounds.starts_at,bounds.prior_end
 from facts f left join lateral (
   select s.starts_at,null::timestamptz prior_end from public.job_sessions s where f.training and s.job_id=f.job
   union all
   select null::timestamptz,s.ends_at from private.training_block_imports prev
   join public.job_claims c on c.job_id=prev.job_id join public.assignment_sessions s on s.claim_id=c.id
   where f.training and prev.organisation_id=f.organisation_id and prev.module_key=f.module_key and prev.job_id<>f.job
   and c.lecturer_id=f.person and c.status='confirmed' and s.released_at is null
 ) bounds on true;
 revoke all on private.claim_rule_windows from public,anon,service_role,authenticated;
 grant select on private.claim_rule_windows to authenticated;
 create or replace view private.claim_rule_locked_job with(security_barrier=true) as
 select id from public.jobs where id=nullif(current_setting('luminovia.claim_job',true),'')::uuid
 and {job_lock}
 and exists(select from private.claim_rule_context)
 with local check option;
 revoke all on private.claim_rule_locked_job from public,anon,service_role,authenticated;
 grant select,update(id) on private.claim_rule_locked_job to authenticated;"#
    )?;
    hooks::install(out, login)
}

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    hooks::trigger_pins()
}

#[test]
fn installer_gates_the_backend_and_previous_claim_statements() {
    let mut output = Vec::new();
    install(&mut output, "claim_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let windows = luminovia_backend::invoice_repository::windows_statement();
    let job_lock = luminovia_backend::invoice_repository::job_lock_statement();
    assert!(windows.ends_with(r#"FROM "private"."claim_rule_windows""#));
    assert!(job_lock.ends_with(r#"FROM "private"."claim_rule_locked_job" FOR UPDATE"#));
    for (current, hash) in [
        (&windows, LEGACY_WINDOWS_HASH),
        (&job_lock, LEGACY_JOB_LOCK_HASH),
    ] {
        assert!(output.contains(&format!(
            r#"current_query() collate "C" in ($revision${current}$revision$)"#
        )));
        assert!(output.contains(&format!(
            r#"encode(sha256(convert_to(current_query(),'UTF8')),'hex') collate "C" in ('{hash}')"#
        )));
    }
}
