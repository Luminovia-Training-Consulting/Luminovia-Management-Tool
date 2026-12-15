//! Integration-worker statement shared with the offline trigger installer.
pub(crate) const INTEGRATION_ENROL: &str =
    "with changed as (insert into private.ciw_enrol(course_run_id,user_id,status,enrolled_by)
        values($1::text::uuid,$2::text::uuid,'enrolled',$3::text::uuid) returning course_run_id,user_id),
 recorded as (insert into private.ciw_participant_events(organisation_id,kind,occurred_at)
 select a.organisation_id,'course_enrolment_changed',$4::text::timestamptz from changed c
 join private.ciw_participant_courses a using(course_run_id,user_id))
 select 1 from changed";
