use super::business_activity::sql as claims;
use crate::participant_hooks::{Trigger, fingerprint, rolling_fingerprint};
use std::io::{self, Write};
// SHA-256 of the previous writer commands, retained only for rolling upgrades.
const PRIOR_CHECK: &str = "0709473a81e06c0a10e582c5285ebdb32616826219366e1c1eb54c81335b7b47";
const PRIOR_SAVE: &str = "972173688ea4a0d2e889d9c4f38cc850a024a09d49bed9eefcfc4b75fb093cb6";
const PRIOR_COPY: &str = "bd2754e1adbacafeea1abf4d99eec88ee36d7af8d68fa358d53d7ee49c9b4b85";

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let commands = fingerprint(&[
        claims::CREATED_ALLOCATE_CLAIMS,
        luminovia_backend::invoice_repository::JobCommand::Claim.signature(),
        claims::CREATED_PLAN_CAT_CLAIMS,
        luminovia_backend::invoice_repository::RecordedWrite::Claim.signature(),
        claims::CREATED_IMPORT_CLAIMS,
        luminovia_backend::invoice_repository::IntakeWrite::Claim.signature(),
        luminovia_backend::invoice_repository::AcademyWrite::Claim.signature(),
        claims::CREATED_ACADEMY_STAFF_CLAIM,
    ]);
    let [typed_read, typed_save, typed_copy] =
        luminovia_backend::invoice_repository::assignment_snapshot_signatures();
    let read = rolling_fingerprint(&[typed_read], &[PRIOR_CHECK]);
    let copy = rolling_fingerprint(&[typed_copy], &[PRIOR_COPY]);
    let save = rolling_fingerprint(&[typed_save, typed_copy], &[PRIOR_SAVE, PRIOR_COPY]);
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
drop view if exists private.assignment_session_checks, private.assignment_snapshot_payload;
drop view if exists private.assignment_snapshot_config;
-- Internal source only. A left join preserves unassigned sessions for
-- validation and preserves distinct job positions at the same course slot.
create or replace view private.assignment_snapshot_source with(security_barrier=true) as
 select c.claim_id,p.id position_id,s.id session_id,s.starts_at,s.ends_at,
 d.defaults base,o.config delta,m.company_platform
 from private.assignment_snapshot_claim c
 join public.course_sessions s on s.course_run_id=c.course_run_id
 join private.training_course_delivery d on d.course_run_id=s.course_run_id
 left join private.training_session_delivery o on d.overrides_enabled and o.course_session_id=s.id
 left join private.course_meeting_links m on m.course_run_id=s.course_run_id
 left join public.job_sessions p on p.job_id=c.job_id and p.course_session_id=s.id;
create or replace view private.assignment_snapshot_facts with(security_barrier=true) as
 select position_id,case when position_id is not null then session_id end session_id,
 case when position_id is not null then starts_at end starts_at,
 case when position_id is not null then ends_at end ends_at,
 base->'mode' base_mode,delta->'mode' slot_mode,
 case when company_platform is not true then base->'meeting_platform' end base_platform,
 case when company_platform is not true then delta->'meeting_platform' end slot_platform,
 case when company_platform is not true then coalesce(delta->'meeting_url',base->'meeting_url') end meeting_url,
 jsonb_typeof(base->'venue') base_venue,jsonb_typeof(delta->'venue') slot_venue,company_platform,
 case when position_id is not null then array(select jsonb_object_keys(base)) end base_keys,
 case when position_id is not null then array(select jsonb_object_keys(delta)) end slot_keys
 from private.assignment_snapshot_source where {read};
create or replace view private.assignment_snapshot_sealed with(security_barrier=true) as
 select claim_id,position_id,session_id,base,delta from private.assignment_snapshot_source
 where {copy} and position_id is not null;
create or replace view private.assignment_snapshot_write with(security_barrier=true) as
 select claim_id,sessions from private.training_assignment_delivery
 where {save} and claim_id in(select claim_id from private.assignment_snapshot_claim) with local check option;
revoke all on private.assignment_snapshot_claim,private.assignment_snapshot_source,private.assignment_snapshot_facts,
 private.assignment_snapshot_sealed,private.assignment_snapshot_write from public,anon,authenticated,service_role;
grant select on private.assignment_snapshot_claim,private.assignment_snapshot_facts,private.assignment_snapshot_sealed to authenticated;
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

#[test]
fn sealed_projection_remains_exclusive_to_the_two_copy_writers() {
    let mut buffer = Vec::new();
    install(&mut buffer, "fixture_login").unwrap();
    let ddl = String::from_utf8(buffer).unwrap();
    let sealed = ddl
        .split_once("create or replace view private.assignment_snapshot_sealed")
        .unwrap()
        .1
        .split_once("create or replace view private.assignment_snapshot_write")
        .unwrap()
        .0;
    let [read, save, copy] =
        luminovia_backend::invoice_repository::assignment_snapshot_signatures();
    assert!(sealed.contains(&rolling_fingerprint(&[copy], &[PRIOR_COPY])));
    assert!(!sealed.contains(PRIOR_SAVE));
    assert!(!sealed.contains(PRIOR_CHECK));
    assert!(ddl.contains(&rolling_fingerprint(&[read], &[PRIOR_CHECK])));
    assert!(ddl.contains(&rolling_fingerprint(
        &[save, copy],
        &[PRIOR_SAVE, PRIOR_COPY]
    )));
}
