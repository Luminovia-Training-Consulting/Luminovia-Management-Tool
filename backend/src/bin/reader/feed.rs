//! A bearer capability must never be able to assume an authenticated user role.
//! The login sees only its current token's permitted calendar rows.
use std::io::{self, Write};

pub(super) fn emit(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"begin;
set local lock_timeout='5s';
set local search_path=pg_catalog;
select (case when exists(select from pg_roles r where r.rolname='{login}'
 and r.rolcanlogin and not (r.rolsuper or r.rolinherit or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid))
 then '{login}' else '' end)::regrole;
grant usage on schema private to "{login}";
create or replace view private.feed_authorization with (security_barrier=true) as
 select s.user_id,s.label,s.include_private from private.calendar_subscriptions s
 join public.profiles p on p.id=s.user_id and p.active
 where session_user='{login}' and s.token_hash=current_setting('luminovia.calendar_hash',true)
 and s.revoked_at is null and s.expires_at>statement_timestamp();
create or replace view private.feed_label with (security_barrier=true) as
 select label from private.feed_authorization;
create or replace view private.feed_personal with (security_barrier=true) as
 select e.id,e.title,e.starts_at,e.ends_at,e.time_zone from private.feed_authorization s
 join public.personal_events e on e.user_id=s.user_id and s.include_private;
create or replace view private.feed_teaching with (security_barrier=true) as
 with recursive restrictions as (
 select b.organisation_id from private.company_lecturer_blocks b
 join private.feed_authorization s on b.lecturer_id=s.user_id where b.blocked
 ), excluded(id) as (
 select r.job_id from private.client_course_requests r join restrictions using(organisation_id)
 where r.job_id is not null
 union
 select e.job_id from excluded x join public.job_claims c on c.job_id=x.id
 join private.emergency_assignment_days e on e.source_claim_id=c.id
 )
 select a.id,j.title,a.starts_at,a.ends_at,j.time_zone
 from private.feed_authorization s
 join public.job_claims c on c.lecturer_id=s.user_id and c.status='confirmed'
 join public.assignment_sessions a on a.claim_id=c.id and a.lecturer_id=s.user_id and a.released_at is null
 join public.jobs j on j.id=c.job_id
 where exists(select from public.user_roles u where u.user_id=s.user_id and u.role in ('lecturer','senior_lecturer'))
 and not exists(select from excluded x where x.id=j.id)
 and not exists(select from public.course_runs r join restrictions using(organisation_id) where r.id=j.course_run_id)
 and not exists(select from private.job_commission_offers o join restrictions using(organisation_id) where o.job_id=j.id);
revoke all on private.feed_authorization,private.feed_label,private.feed_personal,private.feed_teaching from public,anon,authenticated,service_role,"{login}";
grant select on private.feed_label,private.feed_personal,private.feed_teaching to "{login}";
commit;"#
    )
}
