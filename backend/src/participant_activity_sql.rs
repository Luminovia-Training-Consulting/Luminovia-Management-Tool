// Keep the existing business journal and command result. A second event
// represents the actual change of status, independent of content pin changes.
macro_rules! enrolment_event {
    ($query:literal,$returning:literal,$event:literal,$prior:literal,$changed:literal,$transition:literal,$at:literal) => {
        concat!(
            "with changed as (",$query,$returning,"), recorded as (",
            "insert into private.command_business_activity(actor_id,action,resource_id,resource_kind) ",
            "select auth.uid(),'activity.course_enrolments.",$event,"',c.course_run_id,'course_enrolments' ",
            "from changed c ",$prior," where ",$changed,
            "), participant_event as (insert into private.command_participant_events(organisation_id,kind,occurred_at) ",
            "select a.organisation_id,'course_enrolment_changed',",$at,"::text::timestamptz from changed c ",
            "join private.command_participant_courses a using(course_run_id,user_id) ",$prior,
            " where ",$transition,") select 1 from changed"
        )
    };
    ($query:literal,$event:literal,$at:literal) => {
        enrolment_event!($query," returning course_run_id,user_id",$event,"","true","true",$at)
    };
    ($query:literal,previous=$prior:literal) => {
        enrolment_event!($query,"","updated",$prior,
          "(to_jsonb(c)-array['updated_at','last_seen_at']) is distinct from (to_jsonb(previous)-array['updated_at','last_seen_at'])",
          "c.status is distinct from previous.status","$3")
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

include!("activity_tail/commands.rs");

macro_rules! participant_statement {
    (CREATED_ACADEMY_STAFF_CLAIM,$kind:literal,$op:literal,$query:literal,$key:literal) => { transition_create!($kind,$query,$key,"claim.confirmed") };
    (CREATED_CLASS_WRITE_DEFAULTS,$kind:literal,$op:literal,$query:literal,$key:literal) => { transition_create!($kind,$query,$key,"company.dispatch_contact_changed") };
    (CREATED_OPERATIONAL_WORKSPACE,$kind:literal,$op:literal,$query:literal,$key:literal) => { transition_create!($kind,$query,$key,"course.contact_changed") };
    (CREATED_CALENDAR_WORKSPACE,$kind:literal,$op:literal,$query:literal,$key:literal) => { transition_create!($kind,$query,$key,"course.contact_changed") };
    (CREATED_WS_EDIT_SETTINGS,$kind:literal,$op:literal,$query:literal,$key:literal) => { transition_create!($kind,$query,$key,"course.contact_changed") };
    (CREATED_ALLOCATE_CLAIMS,$kind:literal,$op:literal,$query:literal,$($arg:literal),+) => { confirmed!($query) };
    (CREATED_PLAN_CAT_CLAIMS,$kind:literal,$op:literal,$query:literal,$($arg:literal),+) => { confirmed!($query) };
    (CREATED_IMPORT_CLAIMS,$kind:literal,$op:literal,$query:literal,$($arg:literal),+) => { confirmed!($query) };
    (UPDATED_WS_EDIT_SETTINGS,$kind:literal,$op:literal,$query:literal,$($arg:literal),+) => {
        contact_change!($kind,$query,"ws_edit_settings","run_id","course.contact_changed","version","")
    };
    (REVIEWED_UPDATED_CLASS_WRITE_DEFAULTS,$kind:literal,$op:literal,$query:literal,$($arg:literal),+) => {
        contact_change!($kind,$query,"class_write_defaults","organisation_id","company.dispatch_contact_changed","organisation_id","where organisation_id in(select organisation_id from difference)")
    };
    (CREATED_ENROL_WRITE_REGISTRATION,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"created","$6") };
    (CREATED_PATH_ENROL_COURSES,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"created","$5") };
    (REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"created","$5") };
    (REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"updated","$1") };
    (REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"updated","$1") };
    (REVIEWED_UPDATED_PARTICIPANT_CHANGE_ENROLMENTS,$kind:literal,$op:literal,$query:literal,$key:literal) => { enrolment_event!($query,"updated","$1") };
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
