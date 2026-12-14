// Keep the existing business journal and command result. A second event
// represents the actual change of status, independent of content pin changes.
macro_rules! enrolment_event {
    ($query:literal,$returning:literal,$event:literal,$prior:literal,$changed:literal,$transition:literal) => {
        concat!(
            "with changed as (",$query,$returning,"), recorded as (",
            "insert into private.command_business_activity(actor_id,action,resource_id,resource_kind) ",
            "select auth.uid(),'activity.course_enrolments.",$event,"',c.course_run_id,'course_enrolments' ",
            "from changed c ",$prior," where ",$changed,
            "), participant_event as (insert into private.command_participant_events(organisation_id,kind,occurred_at) ",
            "select a.organisation_id,'course_enrolment_changed',clock_timestamp() from changed c ",
            "join private.command_participant_courses a using(course_run_id,user_id) ",$prior,
            " where ",$transition,") select 1 from changed"
        )
    };
    ($query:literal,$event:literal) => {
        enrolment_event!($query," returning course_run_id,user_id",$event,"","true","true")
    };
    ($query:literal,previous=$prior:literal) => {
        enrolment_event!($query,"","updated",$prior,
          "(to_jsonb(c)-array['updated_at','last_seen_at']) is distinct from (to_jsonb(previous)-array['updated_at','last_seen_at'])",
          "c.status is distinct from previous.status")
    };
}

macro_rules! removal_event {
    ($query:literal,$view:literal) => {
        concat!(
            "with changed as (",$query," returning organisation_id,user_id,status,removed_at), participant_event as (",
            "insert into private.command_participant_events(organisation_id,kind,occurred_at) ",
            "select c.organisation_id,'association_removed',c.removed_at from changed c ",
            "join private.",$view," previous using(organisation_id,user_id) ",
            "where previous.status='active' and c.status='removed' and exists(select from private.command_participant_internal)) ",
            event!("company_participant_memberships","updated","organisation_id","")
        )
    };
}

macro_rules! participant_statement {
    (CREATED_ENROL_WRITE_REGISTRATION,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"created") };
    (CREATED_PATH_ENROL_COURSES,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"created") };
    (REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"created") };
    (REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"updated") };
    (REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"updated") };
    (REVIEWED_UPDATED_PARTICIPANT_CHANGE_ENROLMENTS,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"updated") };
    (REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS,$kind:literal,$op:literal,$query:literal,$($arg:literal),+) => {
        enrolment_event!($query,previous="left join private.participant_assign_enrolments previous using(course_run_id,user_id)")
    };
    (REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,$kind:literal,$op:literal,$query:literal,$($arg:literal),+) => {
        enrolment_event!($query,previous="left join private.enrol_write_registration previous using(course_run_id,user_id)")
    };
    (REVIEWED_UPDATED_PARTICIPANT_CHANGE_MEMBERSHIP_2,$kind:literal,$op:literal,$query:literal,$key:literal) => {
        removal_event!($query,"participant_change_membership")
    };
    (UPDATED_ACADEMY_ROLE_PARTICIPANT_2,$kind:literal,$op:literal,$query:literal,$key:literal) => {
        removal_event!($query,"academy_role_participant")
    };
    ($name:ident,$($other:literal),+) => { guarded!($($other),+) };
}
