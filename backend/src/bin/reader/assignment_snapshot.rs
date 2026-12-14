use super::business_activity::sql as claims;
use crate::participant_hooks::{Trigger, fingerprint};
use std::io::{self, Write};
#[path = "../../assignment_snapshot_sql.rs"]
mod sql;

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let commands = fingerprint(&[
        claims::CREATED_ALLOCATE_CLAIMS,
        claims::CREATED_PLAN_CAT_CLAIMS,
        claims::CREATED_IMPORT_CLAIMS,
        claims::CREATED_ACADEMY_STAFF_CLAIM,
    ]);
    let read = fingerprint(&[sql::CHECK]);
    let save = fingerprint(&[sql::SAVE]);
    // The authoring installer verifies the common delivery helpers. Scope
    // the projection to our freshly inserted claim, including savepoints.
    writeln!(
        out,
        r#"create or replace view private.assignment_snapshot_claim with(security_barrier=true) as
 select c.id claim_id,c.job_id,j.course_run_id from public.job_claims c join public.jobs j on j.id=c.job_id
 where session_user='{login}'::name and current_user='authenticated'::name
 and c.id=nullif(current_setting('luminovia.delivery_claim',true),'')::uuid and c.status='confirmed'
 and c.xmin in(select transactionid from pg_locks where pid=pg_backend_pid() and locktype='transactionid'
 and mode='ExclusiveLock' and granted)
 and (c.id in(select id from private.allocate_claims)
 or c.id in(select id from private.import_claims)
 or c.id in(select id from private.plan_cat_claims)
 or c.id in(select id from private.academy_staff_claim));
create or replace view private.assignment_snapshot_config with(security_barrier=true) as
 select c.claim_id,c.job_id,s.id session_id,s.starts_at,s.ends_at,
 case when m.company_platform then
 (cfg.config-array['meeting_url','meeting_id','meeting_access']) || '{{"meeting_platform":"company"}}'::jsonb
 else cfg.config end config
 from private.assignment_snapshot_claim c
 join public.course_sessions s on s.course_run_id=c.course_run_id
 join private.training_course_delivery d on d.course_run_id=s.course_run_id
 left join private.training_session_delivery o on d.overrides_enabled and o.course_session_id=s.id
 left join private.course_meeting_links m on m.course_run_id=s.course_run_id
 cross join lateral (select d.defaults||coalesce(o.config,'{{}}'::jsonb) config) cfg;
create or replace view private.assignment_session_checks with(security_barrier=true) as
 select config->>'mode' mode,jsonb_typeof(config->'venue') venue_type,config->>'meeting_platform' platform,
 config->>'meeting_url' meeting_url,config->>'meeting_platform'='company' company_platform
 from private.assignment_snapshot_config where {read};
create or replace view private.assignment_snapshot_payload with(security_barrier=true) as
 select s.claim_id,jsonb_agg(jsonb_build_object('id',s.session_id,'starts_at',s.starts_at,
 'ends_at',s.ends_at,'config',s.config) order by s.starts_at,s.session_id) sessions
 from private.assignment_snapshot_config s join public.job_sessions p
 on p.job_id=s.job_id and p.course_session_id=s.session_id where {save} group by s.claim_id;
create or replace view private.assignment_snapshot_write with(security_barrier=true) as
 select claim_id,sessions from private.training_assignment_delivery
 where {save} and claim_id in(select claim_id from private.assignment_snapshot_claim) with local check option;
revoke all on private.assignment_snapshot_claim,private.assignment_snapshot_config,private.assignment_session_checks,
 private.assignment_snapshot_payload,private.assignment_snapshot_write from public,anon,authenticated,service_role;
grant select on private.assignment_snapshot_claim,private.assignment_session_checks,private.assignment_snapshot_payload to authenticated;
grant insert(claim_id,sessions) on private.assignment_snapshot_write to authenticated;"#
    )?;
    Trigger {
        table: "public.job_claims",
        event: "AFTER INSERT",
        name: "training_assignment_delivery",
        function: "capture_training_assignment_delivery",
        args: "",
        digest: "a70f0245dde8f790b1f28efccc30b570d7076b1e895b28fb85e8b098f38b9d88",
        original: "",
    }
    .install(
        out,
        login,
        &format!("current_user='authenticated'::name and new.status='confirmed' and {commands}"),
    )
}
