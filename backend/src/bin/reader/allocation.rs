//! One job and one lecturer per transaction. Only the authenticated command
//! login can insert these rows, and self-service cannot create an override.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "allocation_scope",
        r#"select a.id as actor,a.manager,
 nullif(current_setting('luminovia.offer_id',true),'')::uuid as offer,
 nullif(current_setting('luminovia.teacher_id',true),'')::uuid as teacher
 from private.market_actor a where
 (current_setting('request.path',true)='/rpc/claim_job' and (a.teacher or (a.manager and exists(select from private.reader_roles where role='admin')))
 and a.id=nullif(current_setting('luminovia.teacher_id',true),'')::uuid)
 or (current_setting('request.path',true) in ('/rpc/claim_replacement','/rpc/respond_job_substitution') and a.teacher
 and a.id=nullif(current_setting('luminovia.teacher_id',true),'')::uuid
 and exists(select from private.release_target where job_id=nullif(current_setting('luminovia.offer_id',true),'')::uuid))
 or (a.manager and current_setting('request.path',true) in ('/rpc/manual_assign_job','/rpc/manual_assign_job_with_exception','/rpc/replace_job_lecturer'))"#,
    ),
    Projection::new(
        "allocation_person",
        r#"select p.id,p.active,exists(select from public.user_roles where user_id=p.id and role='senior_lecturer') as senior,
 exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer')) as teacher,
 exists(select from public.user_roles where user_id=p.id and role='admin') as admin,
 c.mode,c.percent,c.daily_rate,c.currency,c.version as compensation_version,
 exists(select from private.lecturer_takeover_exemptions x where x.lecturer_id=p.id) as exempt,
 exists(select from public.documents d join public.document_versions v on v.document_id=d.id and v.id=d.current_version_id
 where d.owner_id=p.id and d.kind='cv' and d.scope='personal' and d.deleted_at is null and d.status='clean' and v.status='clean') as cv
 from public.profiles p join private.allocation_scope a on a.teacher=p.id
 left join private.lecturer_compensation c on c.user_id=p.id"#,
    ),
    Projection::new(
        "allocation_contracts",
        r#"select c.id,c.parent_contract_id,c.version,c.effective_from,c.expires_at,c.status,c.revoked_at
 from public.contracts c join private.allocation_scope a on a.teacher=c.user_id"#,
    ),
    Projection::new(
        "allocation_slots",
        r#"select s.id,s.starts_at,s.ends_at,d.defaults->>'mode' as mode,d.overrides_enabled,o.config->>'mode' as override_mode
 from public.job_sessions s join private.allocation_scope a on a.offer=s.job_id join public.jobs j on j.id=s.job_id
 left join public.course_sessions c on c.id=s.course_session_id and c.course_run_id=j.course_run_id
 left join private.training_course_delivery d on d.course_run_id=c.course_run_id
 left join private.training_session_delivery o on o.course_session_id=c.id"#,
    ),
    Projection::new(
        "allocation_busy",
        r#"select starts_at,ends_at from public.assignment_sessions where released_at is null and lecturer_id=(select teacher from private.allocation_scope)
 union all select starts_at,ends_at from public.personal_events where user_id=(select teacher from private.allocation_scope)
 union all select starts_at,ends_at from public.lecturer_availability where kind='unavailable' and user_id=(select teacher from private.allocation_scope)"#,
    ),
    Projection::new(
        "allocation_terms",
        r#"select j.id,j.course_run_id,j.claim_deadline,j.lifecycle_version,j.company_internal,
 j.capacity,j.time_zone,j.rate_unit,j.delivery_type,j.amount,j.total_amount,j.currency,j.terms,j.terms_version,j.status,
 r.archived_at,r.own_lecturers_only,o.organisation_id as customer,o.currency as gross_currency,
 o.pricing_mode,o.gross_amount,o.gross_total_amount,o.regular_percent,o.senior_percent,o.platform_percent_override,
 o.platform_share_fixed_total,o.platform_share_per_teaching_day,o.training_components,o.training_creation_preset,
 p.state as audience_state,p.audience,p.selection_ends_at,
 exists(select from private.job_publication_invitees i where i.job_id=j.id and i.lecturer_id=a.teacher and i.cancelled_at is null) as invited,
 exists(select from private.company_lecturers l where l.lecturer_id=a.teacher and l.organisation_id=r.organisation_id) as member,
 exists(select from private.emergency_assignment_days e join public.job_claims c on c.id=e.source_claim_id where e.job_id=j.id and c.lecturer_id=a.teacher) as source,
 exists(select from private.company_lecturer_decisions d join public.job_claims c on c.id=d.claim_id
 where c.job_id=j.id and c.lecturer_id=a.teacher and d.decision='rejected' and d.rejection_released_at is null) as rejected
 from private.allocation_scope a join public.jobs j on j.id=a.offer
 left join public.course_runs r on r.id=j.course_run_id
 left join private.job_commission_offers o on o.job_id=j.id
 left join private.job_publication_plans p on p.job_id=j.id"#,
    ),
    Projection::new(
        "allocation_restrictions",
        r#"with recursive ancestry(id) as (
 select offer from private.allocation_scope
 union select c.job_id from ancestry x join private.emergency_assignment_days e on x.id=e.job_id
 join public.job_claims c on c.id=e.source_claim_id)
 select b.organisation_id from private.company_lecturer_blocks b join private.allocation_scope a on a.teacher=b.lecturer_id
 where b.blocked and (exists(select from private.reader_job_links j where j.job_id=a.offer and j.organisation_id=b.organisation_id)
 or exists(select from private.client_course_requests r join ancestry x on x.id=r.job_id where r.organisation_id=b.organisation_id))"#,
    ),
    Projection::new(
        "allocation_position",
        r#"select c.lecturer_id=a.teacher as own from public.job_claims c join private.allocation_scope a on a.offer=c.job_id where c.status='confirmed'"#,
    ),
    Projection::new(
        "allocation_history",
        r#"select c.id,c.job_id,c.idempotency_key,c.status,exists(select from private.staff_assignment_requirement_overrides e where e.claim_id=c.id) as overridden
 from public.job_claims c join private.allocation_scope a on c.lecturer_id=a.teacher"#,
    ),
];
const SCOPE: &str = "exists(select from private.allocation_scope)";
pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install("allocate_",SCOPE,&[
 ("profile","id","public.profiles","id=(select teacher from private.allocation_scope) and active","select,update(id)"),
 ("jobs","id,status,lifecycle_version","public.jobs","id=(select offer from private.allocation_scope)","select,update(status,lifecycle_version)"),
 ("claims","id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id","public.job_claims","job_id=(select offer from private.allocation_scope) and lecturer_id=(select teacher from private.allocation_scope)","select,insert(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id)"),
 ("slots","claim_id,lecturer_id,starts_at,ends_at","public.assignment_sessions","lecturer_id=(select teacher from private.allocation_scope) and claim_id in (select id from private.allocate_claims)","insert"),
 ("overrides","claim_id","private.staff_assignment_requirement_overrides","current_setting('request.path',true)='/rpc/manual_assign_job_with_exception' and claim_id in (select id from private.allocate_claims)","insert"),
 ("ledger","claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,training_snapshot","private.claim_revenue_ledger","claim_id in (select id from private.allocate_claims) and job_id=(select offer from private.allocation_scope) and lecturer_id=(select teacher from private.allocation_scope)","insert"),
 ("events","claim_id,actor_id,event_type","public.claim_events","actor_id=auth.uid() and event_type='confirmed' and claim_id in (select id from private.allocate_claims)","insert"),
 ("notices","user_id,kind,resource_id","public.notifications","user_id=(select teacher from private.allocation_scope) and kind='claim_confirmed' and resource_id in (select id from private.allocate_claims)","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='assignment.manually_confirmed' and resource_id in (select id from private.allocate_claims)","insert"),
 ("runs","id","public.course_runs","id=(select course_run_id from private.allocation_terms) and archived_at is null","select,update(id)"),
 ("rooms","id,job_id,course_run_id,kind,owner_id","public.chat_rooms","job_id=(select offer from private.allocation_scope) or (course_run_id=(select course_run_id from private.allocation_terms) and kind='participant_course')","select,insert(job_id),update(owner_id)"),
 ("members","room_id,user_id,removed_at,joined_at","public.chat_members","room_id in (select id from private.allocate_rooms) and user_id=(select teacher from private.allocation_scope)","select,insert(room_id,user_id),update(removed_at,joined_at)"),
 ("origins","room_id,user_id,assignment,manual,unknown","private.participant_chat_origins","room_id in (select id from private.allocate_rooms where kind='participant_course') and user_id=(select teacher from private.allocation_scope)","select,insert(room_id,user_id,assignment,unknown),update(assignment,manual,unknown)")
 ])
}

/// Only this command login may bypass legacy price triggers and only while
/// inserting from a resolved Rust quote. Imports keep their existing behavior.
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (name, event) in [
        ("apply_role_claim_rate", "BEFORE"),
        ("capture_claim_revenue", "AFTER"),
    ] {
        let shape =
            format!("CREATE TRIGGER {name} {event} INSERT ON public.job_claims FOR EACH ROW");
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.job_claims'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{name}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape} EXECUTE FUNCTION private.{name}()$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust allocation v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} insert on public.job_claims for each row
 when (session_user<>'{login}'::name or current_setting('luminovia.claim_ledger',true) is distinct from 'rust-v1')
 execute function private.{name}();
comment on trigger {name} on public.job_claims is 'Luminovia Rust allocation v1';"#
        )?;
    }
    Ok(())
}
