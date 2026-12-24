//! Pinned historical v1 activity wire SQL constants.
//! Historical probes reproduce exact trigger definitions, including whitespace;
//! these constants are byte-pinned for SHA-256 and `current_query()` matching.

macro_rules! journal {
    ($source:literal, $key:literal, $action:literal, columns = $fields:literal) => {
        concat!("with changed as (", $source, " returning ", $key, " as target,", $fields,
            "), recorded as (insert into private.state_activity_event(actor_id,action,resource_id) ",
            "select auth.uid(),'", $action, "',target from changed) select * from changed")
    };
    ($source:literal, $key:literal, $action:literal) => {
        concat!("with changed as (", $source, " returning ", $key, " as target) ",
            "insert into private.state_activity_event(actor_id,action,resource_id) ",
            "select auth.uid(),'", $action, "',target from changed")
    };
    ($source:literal, $key:literal, $action:literal, $receipt:literal) => {
        concat!("with changed as (", $source, " returning ", $key, " as target,", $receipt,
            " as receipt), recorded as (insert into private.state_activity_event(actor_id,action,resource_id) ",
            "select auth.uid(),'", $action, "',target from changed) select receipt from changed")
    };
}

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const CREATE_ACCOUNT: &str = journal!(
    "insert into private.invite_creation(actor_id,request_id,email,display_name,requested_role,organisation_id,participant_organisation_id,participant_class_id) values(auth.uid(),$1::text::uuid,$2,$3,$4,$5::text::uuid,$6::text::uuid,$7::text::uuid)",
    "id",
    "account.creation.reserved",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const INVITE: &str = journal!(
    "insert into private.invite_academy_requests(installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id,retry_of) select installation_id,id,$1::text::uuid,$2,$3,$4,$5::text::uuid,'invite',false,$6,$7::text::uuid,$8::text::uuid from private.invite_academy where true on conflict do nothing",
    "id",
    "account.invitation.reserved",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const DISPATCH: &str = journal!(
    "insert into private.invite_dispatch(actor_id,request_id,email,display_name,organisation_id,invitation_id,status,class_id,delivery_class_bound) values(auth.uid(),$1::text::uuid,$2,$3,$4::text::uuid,$5::text::uuid,'pending',$6::text::uuid,$7)",
    "id",
    "account.invitation.reserved",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const DUPLICATE: &str = journal!(
    "insert into private.invite_dispatch(actor_id,request_id,email,display_name,organisation_id,invitation_id,status,class_id,delivery_class_bound) values(auth.uid(),$1::text::uuid,$2,$3,$4::text::uuid,$5::text::uuid,'duplicate',$6::text::uuid,$7)",
    "id",
    "account.invitation.duplicate",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const SMTP: &str = journal!(
    "insert into private.staff_mail_log(actor_id,settings_version,action,details) values(auth.uid(),$1,'smtp_tested',$2::text::jsonb)",
    "null::uuid",
    "mail.smtp_tested"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const IMAP: &str = journal!(
    "insert into private.staff_mail_log(actor_id,settings_version,action,details) values(auth.uid(),$1,'imap_tested',$2::text::jsonb)",
    "null::uuid",
    "mail.imap_tested"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const SAVE_MAIL: &str = journal!(
    "insert into private.mail_save_audit(actor_id,settings_version,action,details) values(auth.uid(),$1,'saved',$2::text::jsonb)",
    "null::uuid",
    "mail.saved"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const IMPORT: &str = journal!(
    "insert into private.table_input_receipts(actor_id,row_key,fingerprint) values(auth.uid(),$1::text::uuid,$2)",
    "row_key",
    "import.row_applied"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const WORKSPACE_ATTENDANCE: &str = journal!(
    "insert into private.ws_edit_history(session_id,user_id,actor_id,old_state,new_state,reason) values($1::text::uuid,$2::text::uuid,auth.uid(),$3::text::jsonb,$4::text::jsonb,$5)",
    "$1::text::uuid",
    "course.attendance_recorded"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const MARK: &str = journal!(
    "insert into private.att_write_audit(session_id,user_id,actor_id,old_state,new_state,reason) values($1::text::uuid,$2::text::uuid,auth.uid(),$3::text::jsonb,$4::text::jsonb,$5)",
    "$1::text::uuid",
    "course.attendance_recorded"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const REVIEW: &str = journal!(
    "insert into private.progress_make_review(course_run_id,reviewed_by,review_token,exceptions,followups) values($1::text::uuid,auth.uid(),$2,$3::text::jsonb,$4::text::jsonb)",
    "$1::text::uuid",
    "course.closeout_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const START_POLICY: &str = journal!(
    "insert into private.start_assign_policy(course_run_id,responsible_user_id,backup_user_id,version) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4) on conflict(course_run_id) do update set responsible_user_id=excluded.responsible_user_id,backup_user_id=excluded.backup_user_id,version=excluded.version,checked_at=null",
    "course_run_id",
    "course.start_policy_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const CONFIRM_INSERT: &str = journal!(
    "insert into private.att_ready_settings(course_run_id) values($1::text::uuid) on conflict do nothing",
    "course_run_id",
    "course.readiness_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const CONFIRM_UPDATE: &str = journal!(
    "update private.att_ready_settings set version=$1,confirmed_schedule=$2,confirmed_staffing=$3, confirmed_by=auth.uid(),confirmed_at=$5::text::timestamptz,updated_at=$5::text::timestamptz where version=$4",
    "course_run_id",
    "course.readiness_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const SETTINGS_INSERT: &str = journal!(
    "insert into private.start_settings_row(course_run_id) values($1::text::uuid) on conflict do nothing",
    "course_run_id",
    "course.readiness_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const SETTINGS_UPDATE: &str = journal!(
    "update private.start_settings_row as s set version=$11,materials_required=$2,customer_required=$3,contact_required=$4,agreement_required=$5,instructions_required=$6,instruction_version=$7,instructions=$8,meeting_url=$9,preparation_deadline=$10::text::timestamptz,updated_at=$13::text::timestamptz where course_run_id=$1::text::uuid and version=$12",
    "course_run_id",
    "course.readiness_changed",
    columns = "course_run_id::text,version,materials_required,customer_required,contact_required,agreement_required,instructions_required,instructions,instruction_version,meeting_url,preparation_deadline::text,confirmed_schedule,confirmed_staffing,confirmed_by::text,confirmed_at::text,updated_at::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const CORRECT_INSERT: &str = journal!(
    "insert into private.correct_readiness(course_run_id,meeting_url,version) values($1::text::uuid,$2,1)",
    "course_run_id",
    "course.readiness_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const CORRECT_UPDATE: &str = journal!(
    "update private.correct_readiness set meeting_url=$1,version=$2,updated_at=$3::text::timestamptz where version=$4",
    "course_run_id",
    "course.readiness_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const REPLAN_INSERT: &str = journal!(
    "insert into private.replan_readiness(course_run_id,meeting_url,version) values($1::text::uuid,$2,1)",
    "course_run_id",
    "course.readiness_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const REPLAN_UPDATE: &str = journal!(
    "update private.replan_readiness set meeting_url=$1,version=$2,updated_at=$3::text::timestamptz",
    "course_run_id",
    "course.readiness_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const COPY_TASK: &str = journal!(
    "insert into private.copy_write_tasks(run_id,label,client_visible,updated_by) values($1::text::uuid,$2,$3,auth.uid())",
    "$1::text::uuid",
    "course.preparation_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const ADD_TASK: &str = journal!(
    "insert into private.ws_edit_preparation(run_id,label,client_visible,updated_by) values($1::text::uuid,$2,$3,auth.uid())",
    "run_id",
    "course.preparation_changed",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const CHANGE_TASK: &str = journal!(
    "update private.ws_edit_preparation set done=$1,version=$4,updated_by=auth.uid(),updated_at=$5::text::timestamptz where id=$2::text::uuid and version=$3",
    "run_id",
    "course.preparation_changed",
    "id"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const FILE: &str = journal!(
    "insert into private.filing_resources(run_id,version_id,audience,category,created_by) values($1::text::uuid,$2::text::uuid,'client','report',auth.uid())",
    "run_id",
    "course.resources_changed",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const PLAN: &str = journal!(
    "insert into private.plan_cat_resources(run_id,version_id,audience,category,created_by,ownership_kind) values($1::text::uuid,$2::text::uuid,$3,$4,auth.uid(),'staff')",
    "run_id",
    "course.resources_changed",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const IMPORT_FILE: &str = journal!(
    "insert into private.import_resources(run_id,version_id,audience,category,created_by,ownership_kind) values($1::text::uuid,$2::text::uuid,$3,$4,auth.uid(),'staff')",
    "run_id",
    "course.resources_changed",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const PUBLISH: &str = journal!(
    "insert into private.material_publish_shares(run_id,version_id,audience,category,created_by,ownership_kind) values($1::text::uuid,$2::text::uuid,$3,$4,auth.uid(),$5)",
    "run_id",
    "course.resources_changed",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const SHARE: &str = journal!(
    "insert into private.ws_lock_resource(run_id,version_id,audience,category,created_by,ownership_kind) values($1::text::uuid,$2::text::uuid,$3,$4,auth.uid(),$5)",
    "run_id",
    "course.resources_changed",
    "id::text"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const WITHDRAW: &str = journal!(
    "update private.material_publish_withdraw set removed_at=$1::text::timestamptz where removed_at is null",
    "run_id",
    "course.resources_changed"
);

// Pinned v1 wire text matched byte-for-byte against `current_query()`.
pub(crate) const REMOVE: &str = journal!(
    "update private.ws_lock_resource set removed_at=$2::text::timestamptz where id=$1::text::uuid and removed_at is null",
    "run_id",
    "course.resources_changed",
    "id"
);
