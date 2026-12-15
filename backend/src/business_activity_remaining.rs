// Compiled in both the API and the offline installer. For PG17 UPDATE
// RETURNING exposes the final row, while an ordinary read of the very same
// restricted view in that statement sees its pre-update snapshot. The Rust
// registry fixes the table, key, action, original result projection and the
// columns available for comparing each row. Neither snapshot leaves the DB.
// Mutations needing this comparison run at SERIALIZABLE isolation
// or already hold the reservation allocator’s document lock.
macro_rules! revised {
    ($table:literal,$key:literal,$view:literal,$pk:literal,$write:literal,$result:literal,$filter:literal,$operation:literal) => {
        concat!(
            "with changed as (",$write,"), recorded as (",
            "insert into private.command_business_activity(actor_id,action,resource_id,resource_kind) ",
            "select auth.uid(),'activity.",$table,".'||",$operation,",",$key,",'", $table,"' ",
            "from changed c left join private.",$view," previous using (",$pk,") ",
            "where (to_jsonb(c)-array['updated_at','last_seen_at']) is distinct from ",
            "(to_jsonb(previous)-array['updated_at','last_seen_at']) ",$filter,
            ") select ",$result," from changed"
        )
    };
}

// Keep the original result and count when the operation is an upsert.
// Both the INSERT path and the UPDATE path have the same key.
macro_rules! guarded {
    ($kind:literal,$op:literal,$sql:literal,$key:literal) => {
        command!($kind, $op, $sql, $key)
    };
    ($kind:literal,$op:literal,$sql:literal,$key:literal,$filter:literal,$result:literal) => {
        command!($kind, $op, $sql, $key, $filter, $result)
    };
    ($kind:literal,$op:literal,$sql:literal,$key:literal,$view:literal,$pk:literal,$projection:literal,$filter:literal) => {
        revised!($kind, $key, $view, $pk, $sql, $projection, $filter, $op)
    };
}

include!("participant_activity_sql.rs");

macro_rules! more_commands {
    ($(($schema:literal,$kind:literal,$column:literal,$mode:literal) {
        $($name:ident: $operation:literal, $query:literal, $key:literal $(,$args:literal)*;)+
    })+) => {
        $($(pub(crate) const $name: &str = participant_statement!($name,$kind,$operation,$query,$key $(,$args)*);)+)+
        #[allow(dead_code)]
        pub(crate) const ADDITIONAL: &[Hook] = &[
            $((concat!($schema,".",$kind),$column,$mode,&[$($name),+]),)+
        ];
    };
}

more_commands! {
    ("private", "academy_course_instructors", "course_id", "all") {
        REVIEWED_UPDATED_ACADEMY_STAFF_ALLOCATION: "updated",
            "update private.academy_staff_allocation set released_at=$1::text::timestamptz where released_at is null", "course_id";
    }
    ("private", "academy_customer_settings", "", "all") {
        REVIEWED_UPDATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS: "'updated'",
            "update private.academy_customer_mutate_settings set revision=$1,settings=$2::text::jsonb returning *", "null::uuid", "academy_customer_mutate_settings", "organisation_id", "1", "";
    }
    ("private", "assignment_change_requests", "id", "all") {
        REVIEWED_UPDATED_PROPOSAL_REVIEW: "'updated'",
            "update private.proposal_review set status=$1,manager_approved_by=$2::text::uuid,manager_approved_at=$3::text::timestamptz,applied_at=$3::text::timestamptz,updated_at=$4::text::timestamptz,version=$5 where version=$6 and status='submitted' and id=$7::text::uuid returning *", "c.id", "proposal_review", "id", "1", "";
        REVIEWED_UPDATED_CONSENT_REQUESTS: "'updated'",
            "update private.consent_requests set shared_schedule_group_id=id,shared_schedule_offer_hash=$2 where id=$1::text::uuid and shared_schedule_group_id is null returning *", "c.id", "consent_requests", "id", "1", "";
        REVIEWED_UPDATED_CONSENT_REQUESTS_2: "updated",
            "update private.consent_requests set status=$2,version=$3,updated_at=$4::text::timestamptz,manager_approved_by=$5::text::uuid,
 manager_approved_at=$6::text::timestamptz,lecturer_approved_at=$7::text::timestamptz,applied_at=$8::text::timestamptz where id=$1::text::uuid and version=$9", "id";
        REVIEWED_UPDATED_AMEND_REQUESTS: "updated",
            "update private.amend_requests set reason=$2,proposed=$3::text::jsonb,requires_coordination=$4,version=$5,updated_at=$6::text::timestamptz where id=$1::text::uuid and version=$7", "id";
        REVIEWED_UPDATED_CORRECT_CHANGES: "updated",
            "update private.correct_changes set status='applied',applied_at=$2::text::timestamptz,updated_at=$2::text::timestamptz,version=2 where id=$1::text::uuid and version=1 and status='draft'", "id";
    }
    ("private", "assignment_withdrawals", "id", "all") {
        REVIEWED_UPDATED_RELEASE_WRITE_ITEMS: "updated",
            "update private.release_write_items set status=$2,review_reason=$3,reviewed_by=auth.uid(),resolved_at=$4::text::timestamptz
 where id=$1::text::uuid and status='pending' and lecturer_id<>auth.uid()", "id";
        REVIEWED_UPDATED_RELEASE_WRITE_ITEMS_2: "updated",
            "update private.release_write_items set status='superseded',resolved_at=$1::text::timestamptz where status='pending'", "id";
    }
    ("private", "client_course_requests", "id", "all") {
        REVIEWED_UPDATED_REQUEST_WRITE_REQUESTS: "updated",
            "update private.request_write_requests set status='cancelled' where id=$1::text::uuid and status='submitted' and job_id is null", "id";
        REVIEWED_UPDATED_REQUEST_WRITE_PUBLICATION: "updated",
            "update private.request_write_publication set status='published',job_id=$1::text::uuid,published_platform_percent=$2::text::numeric,publication_options=$3::text::jsonb where id=$4::text::uuid and status='submitted' and job_id is null", "id";
        REVIEWED_UPDATED_ORDER_IMPORT_OFFER: "'updated'",
            "update private.order_import_offer set portable_offer=$1::text::jsonb where id=$2::text::uuid returning *", "c.id", "order_import_offer", "id", "id", "";
        REVIEWED_UPDATED_CREATE_JOB_REQUESTS: "updated",
            "update private.create_job_requests set job_id=$2::text::uuid,status='published',published_platform_percent=$3::text::numeric,publication_options=$4::text::jsonb where id=$1::text::uuid and status='submitted'", "id";
    }
    ("private", "company_dispatch_settings", "organisation_id", "all") {
        REVIEWED_UPDATED_CLASS_WRITE_DEFAULTS: "'updated'",
            "update private.class_write_defaults set contact_id=$1::text::uuid where organisation_id=$2::text::uuid returning *", "c.organisation_id", "class_write_defaults", "organisation_id", "organisation_id", "";
    }
    ("private", "company_lecturers", "organisation_id", "all") {
        REVIEWED_DELETED_ROSTER_REMOVE: "deleted",
            "delete from private.roster_remove where organisation_id=$1::text::uuid and lecturer_id=$2::text::uuid", "organisation_id";
        REVIEWED_CREATED_ROSTER_ADD: "created",
            "insert into private.roster_add(organisation_id,lecturer_id) select $1::text::uuid,$2::text::uuid
            where not exists(select from private.roster_members where organisation_id=$1::text::uuid and lecturer_id=$2::text::uuid)", "$1::text::uuid";
    }
    ("private", "company_participant_memberships", "organisation_id", "all") {
        REVIEWED_UPDATED_GRANT_PLACE_MEMBERSHIP: "'updated'",
            "update private.grant_place_membership set class_id=$1::text::uuid,version=$2 returning *", "c.organisation_id", "grant_place_membership", "organisation_id,user_id", "user_id", "";
        REVIEWED_UPDATED_GRANT_PLACE_MEMBERSHIP_2: "'updated'",
            "update private.grant_place_membership set version=$1,invited_by=auth.uid(),status='pending',invitation_id=null,joined_at=null,removed_at=null,
 class_id=$2::text::uuid,link_request_id=$3::text::uuid returning *", "c.organisation_id", "grant_place_membership", "organisation_id,user_id", "user_id", "";
        REVIEWED_UPDATED_PARTICIPANT_CLASS_MEMBERSHIP: "updated",
            "update private.act_participant_class_membership set version=$1,class_id=$2::text::uuid where version=$3", "organisation_id";
        REVIEWED_UPDATED_PARTICIPANT_INVITE_MEMBERSHIP: "updated",
            "update private.participant_invite_membership set status='pending',invitation_id=null,link_request_id=$1::text::uuid,
                    invited_by=auth.uid(),joined_at=null,removed_at=null,version=$2 where status='removed' and version=$3", "organisation_id";
        REVIEWED_UPDATED_PARTICIPANT_CHANGE_MEMBERSHIP: "updated",
            "update private.participant_change_membership set status='active',joined_at=$3::text::timestamptz,removed_at=null,version=$1 where version=$2", "organisation_id";
        REVIEWED_UPDATED_PARTICIPANT_CHANGE_MEMBERSHIP_2: "updated",
            "update private.participant_change_membership set status='removed',removed_at=$3::text::timestamptz,version=$1 where version=$2", "organisation_id";
        REVIEWED_UPDATED_PARTICIPANT_EDIT_MEMBERSHIP: "updated",
            "update private.participant_edit_membership set company_reference=$1,version=$2,
        company_reference_written_by=$3::text::uuid,company_reference_written_version=$2 where version=$4", "organisation_id";
    }
    ("private", "company_premium_settings", "organisation_id", "all") {
        REVIEWED_UPDATED_CATALOGUE_LMS_ENTITLED: "updated",
            "update private.catalogue_lms_entitled set self_service=$1,version=$2,updated_by=auth.uid(),updated_at=$3::text::timestamptz,webhook_access_epoch=$5 where version=$4", "organisation_id";
        REVIEWED_UPDATED_CATALOGUE_LMS_SETTINGS: "updated",
            "update private.catalogue_lms_settings set activation=$1,version=$2,updated_by=auth.uid(),updated_at=$3::text::timestamptz,webhook_access_epoch=$5 where version=$4", "organisation_id";
        REVIEWED_UPDATED_CATALOGUE_LMS_ENTITLED_2: "updated",
            "update private.catalogue_lms_entitled set enabled=$1,version=$2,updated_by=auth.uid(),updated_at=$3::text::timestamptz,webhook_access_epoch=$5 where version=$4", "organisation_id";
    }
    ("private", "course_class_assignments", "course_id", "all") {
        REVIEWED_UPDATED_PLACEMENT_WRITE_ASSIGNMENT: "'updated'",
            "update private.placement_write_assignment set class_id=$2::text::uuid,version=$3 where course_id=$1::text::uuid and version=$4 returning *", "c.course_id", "placement_write_assignment", "course_id", "version", "";
    }
    ("private", "course_classes", "id", "all") {
        REVIEWED_UPDATED_CLASS_WRITE_CLASSES: "'updated'",
            "update private.class_write_classes set name=$2,meeting_url=$3 where id=$1::text::uuid returning *", "c.id", "class_write_classes", "id", "id", "";
    }
    ("private", "course_exam_settings", "run_id", "all") {
        REVIEWED_UPDATED_EXAM_LOCK_SETTINGS: "'updated'",
            "update private.exam_lock_settings set required=$2,version=$3,updated_by=auth.uid(),updated_at=$4::text::timestamptz where run_id=$1::text::uuid returning *", "c.run_id", "exam_lock_settings", "run_id", "1", "";
        REVIEWED_UPDATED_TIMED_SCHEDULE_SETTINGS: "'updated'",
            "update private.timed_schedule_settings set required=true,version=$1,updated_by=auth.uid(),
 updated_at=$2::text::timestamptz,allow_untimed_papers=false returning *", "c.run_id", "timed_schedule_settings", "run_id", "1", "";
        REVIEWED_UPDATED_TIMED_WITHOUT_SETTINGS: "'updated'",
            "update private.timed_without_settings set without_exam_version=$1,version=$1,updated_by=auth.uid(),updated_at=$2::text::timestamptz returning *", "c.run_id", "timed_without_settings", "run_id", "1", "";
    }
    ("private", "course_meeting_links", "course_run_id", "all") {
        CREATED_START_LINK_CURRENT: "created",
            "insert into private.start_link_current(course_run_id,url,version,company_platform) values($1::text::uuid,$2,$3,$4)", "course_run_id";
        UPDATED_START_LINK_CURRENT: "updated",
            "update private.start_link_current set url=$2,version=$3,company_platform=$4 where course_run_id=$1::text::uuid and version=$5", "course_run_id";
    }
    ("private", "course_submission_settings", "run_id", "all") {
        REVIEWED_UPDATED_CW_SETTINGS_INTAKE: "'updated'",
            "update private.cw_settings_intake set enabled=$1 returning *", "c.run_id", "cw_settings_intake", "run_id", "1", "";
    }
    ("private", "course_submissions", "run_id", "all") {
        REVIEWED_UPDATED_CW_REMOVE_FILE: "'updated'",
            "update private.act_cw_remove_file set withdrawn_at=$1::text::timestamptz where withdrawn_at is null returning *", "c.run_id", "act_cw_remove_file", "version_id", "1", "";
    }
    ("private", "course_timed_exams", "run_id", "all") {
        REVIEWED_UPDATED_TIMED_GRADE_EXAM: "updated",
            "update private.timed_grade_exam set version=$1 where version=$2 and published_at is null", "run_id";
        REVIEWED_UPDATED_TIMED_SCHEDULE_EXAM: "'updated'",
            "update private.timed_schedule_exam set title=$1,visible_from=$2::text::timestamptz,
 starts_at=$3::text::timestamptz,ends_at=$4::text::timestamptz,pass_percent=$5,version=$6 returning *", "c.run_id", "timed_schedule_exam", "run_id", "1", "";
    }
    ("private", "delivery_records", "session_id", "all") {
        REVIEWED_UPDATED_EVIDENCE_WRITE_RECORD: "'updated'",
            "update private.evidence_write_record set draft=$2::text::jsonb,status='draft',version=$3,updated_at=$4::text::timestamptz where session_id=$1::text::uuid returning *", "c.session_id", "evidence_write_record", "session_id", "version", "";
        REVIEWED_UPDATED_EVIDENCE_WRITE_RECORD_2: "'updated'",
            "update private.evidence_write_record set status=$2,latest_submission_id=$3::text::uuid,version=$4,updated_at=$5::text::timestamptz where session_id=$1::text::uuid returning *", "c.session_id", "evidence_write_record", "session_id", "version", "";
    }
    ("private", "global_event_invitations", "event_id", "all") {
        REVIEWED_UPDATED_INVITE_EDIT: "updated",
            "update private.invite_edit set withdrawn=false,response='pending',invited_by=auth.uid(),revision=$4
             where event_id=$1::text::uuid and event_version=$2 and recipient_id=$3::text::uuid and revision=$5", "event_id";
        REVIEWED_UPDATED_INVITE_EDIT_2: "updated",
            "update private.invite_edit set withdrawn=true,revision=$4
             where event_id=$1::text::uuid and event_version=$2 and recipient_id=$3::text::uuid and revision=$5", "event_id";
        REVIEWED_CREATED_INVITE_EDIT: "created",
            "insert into private.invite_edit(event_id,event_version,recipient_id,invited_by)
            values($1::text::uuid,$2,$3::text::uuid,auth.uid())", "event_id";
        REVIEWED_UPDATED_INVITE_REPLY: "updated",
            "update private.invite_reply set response=$3,revision=$4 where event_id=$1::text::uuid and event_version=$2 and revision=$5", "event_id";
    }
    ("private", "job_briefings", "job_id", "all") {
        REVIEWED_UPDATED_DISPATCH_WRITE_BRIEF: "'updated'",
            "update private.dispatch_write_brief set reference_url=$2,reference_label=$3,reference_description=$4,contact_name=$5,contact_email=$6,contact_phone=$7,contact_description=$8,contact_visibility=$9,version=$10,updated_by=auth.uid(),updated_at=$11::text::timestamptz where job_id=$1::text::uuid returning *", "c.job_id", "dispatch_write_brief", "job_id", "1", "";
    }
    ("private", "job_dispatch", "job_id", "all") {
        REVIEWED_UPDATED_DISPATCH_WRITE_DETAILS: "'updated'",
            "update private.dispatch_write_details set organisation_id=$2::text::uuid,class_id=$3::text::uuid,class_name=$4,meeting_url=$5,contact=$6::text::jsonb where job_id=$1::text::uuid returning *", "c.job_id", "dispatch_write_details", "job_id", "1", "";
    }
    ("private", "job_substitutions", "id", "all") {
        REVIEWED_UPDATED_HANDOFF_CLOSE_PENDING: "updated",
            "update private.handoff_close_pending set status='superseded',resolved_at=$1::text::timestamptz where status='pending'", "id";
        REVIEWED_UPDATED_HANDOFF_CLOSE_PENDING_2: "updated",
            "update private.handoff_close_pending set status='superseded',resolved_at=$1::text::timestamptz where status='pending' returning id::text,target_user_id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS: "'updated'",
            "update private.handoff_write_offers set status=$2,resolved_at=$3::text::timestamptz where id=$1::text::uuid and status='pending' returning *", "c.id", "handoff_write_offers", "id", "1", "";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_2: "'updated'",
            "update private.handoff_write_offers set status='expired',resolved_at=$2::text::timestamptz where id=$1::text::uuid returning *", "c.id", "handoff_write_offers", "id", "1", "";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_3: "updated",
            "update private.handoff_write_offers set status='accepting' where id=$1::text::uuid and status='pending' and expires_at>$2::text::timestamptz", "id";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_4: "updated",
            "update private.handoff_write_offers set status='accepted',accepted_claim_id=$2::text::uuid,accept_request_id=$3::text::uuid,resolved_at=$4::text::timestamptz where id=$1::text::uuid and status='accepting'", "id";
        REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_5: "updated",
            "update private.handoff_write_offers set status='expired',resolved_at=$2::text::timestamptz where original_claim_id=$1::text::uuid and status='pending' and expires_at<=$2::text::timestamptz", "id";
    }
    ("private", "learning_programs", "id", "all") {
        REVIEWED_UPDATED_PATH_WRITE_PROGRAM: "updated",
            "update private.path_write_program set title=$1,description=$2,sequential=$3,archived_at=$4::text::timestamptz,version=$5 where id=$6::text::uuid and version=$7", "id";
        REVIEWED_UPDATED_PATH_WRITE_PROGRAM_2: "updated",
            "update private.path_write_program set path_rules=$1::text::jsonb,version=$2 where id=$3::text::uuid and version=$4", "id";
        REVIEWED_UPDATED_PATH_WRITE_PROGRAM_3: "updated",
            "update private.path_write_program set version=$1 where id=$2::text::uuid and version=$3", "id";
    }
    ("private", "portal_announcements", "id", "all") {
        REVIEWED_UPDATED_ASSIST_EDIT_NOTICES: "'updated'",
            "update private.assist_edit_notices set draft_revision_id=$1::text::uuid,version=$2,updated_at=$4::text::timestamptz where id=$3::text::uuid returning *", "c.id", "assist_edit_notices", "id", "1", "";
        REVIEWED_UPDATED_ASSIST_EDIT_NOTICES_2: "'updated'",
            "update private.assist_edit_notices set archived_at=$3::text::timestamptz,updated_at=$3::text::timestamptz,version=$2 where id=$1::text::uuid returning *", "c.id", "assist_edit_notices", "id", "1", "";
        REVIEWED_UPDATED_ASSIST_EDIT_NOTICES_3: "'updated'",
            "update private.assist_edit_notices set archived_at=null,updated_at=$3::text::timestamptz,version=$2 where id=$1::text::uuid returning *", "c.id", "assist_edit_notices", "id", "1", "";
    }
    ("private", "qualification_states", "user_id", "all") {
        REVIEWED_UPDATED_DESELECT_STATE: "'updated'",
            "update private.deselect_state set version=$3,evidence_id=null where user_id=$1::text::uuid and topic_id=$2::text::uuid and version=$4 returning *", "c.user_id", "deselect_state", "user_id,topic_id", "version", "";
        REVIEWED_UPDATED_SKILL_WRITE_STATE: "'updated'",
            "update private.skill_write_state set version=$3,evidence_id=$4::text::uuid where user_id=$1::text::uuid and topic_id=$2::text::uuid returning *", "c.user_id", "skill_write_state", "user_id,topic_id", "version", "";
    }
    ("private", "replacement_offers", "id", "all") {
        REVIEWED_UPDATED_HANDOFF_CLOSE_MARKET: "updated",
            "update private.handoff_close_market set status='cancelled',version=$2
             where id=$1::text::uuid and version=$3 and status='open'", "id";
        REVIEWED_UPDATED_SWAP_WRITE_OFFERS: "updated",
            "update private.swap_write_offers set status='cancelled',version=$2 where id=$1::text::uuid and status='open' and version=$3", "id";
        REVIEWED_UPDATED_SWAP_WRITE_OFFERS_2: "updated",
            "update private.swap_write_offers set status='completed',version=$2,replacement_claim_id=$3::text::uuid,completed_at=$4::text::timestamptz where id=$1::text::uuid and version=$5 and status='open'", "id";
    }
    ("private", "support_tickets", "id", "all") {
        REVIEWED_UPDATED_ASSIST_UPDATE_STATUS: "'updated'",
            "update private.assist_update_status set status=$2,resolved_at=null,closed_at=null where id=$1::text::uuid returning *", "c.id", "assist_update_status", "id", "1", "";
        REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_2: "'updated'",
            "update private.assist_update_status set status=$2 where id=$1::text::uuid returning *", "c.id", "assist_update_status", "id", "1", "";
        REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_3: "'updated'",
            "update private.assist_update_status set status=$2,resolved_at=$3::text::timestamptz where id=$1::text::uuid returning *", "c.id", "assist_update_status", "id", "1", "";
        REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_4: "'updated'",
            "update private.assist_update_status set status=$2,closed_at=$3::text::timestamptz where id=$1::text::uuid returning *", "c.id", "assist_update_status", "id", "1", "";
        REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER: "'updated'",
            "update private.assist_update_manager set assigned_to=$1::text::uuid where id=$2::text::uuid returning *", "c.id", "assist_update_manager", "id", "1", "";
        REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER_2: "'updated'",
            "update private.assist_update_manager set priority=$1 where id=$2::text::uuid returning *", "c.id", "assist_update_manager", "id", "1", "";
        REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER_3: "'updated'",
            "update private.assist_update_manager set course_run_id=$1::text::uuid,claim_id=$2::text::uuid,organisation_id=$3::text::uuid where id=$4::text::uuid returning *", "c.id", "assist_update_manager", "id", "1", "";
    }
    ("private", "website_enquiries", "id", "all") {
        REVIEWED_UPDATED_INTAKE_WRITE_ROWS: "updated",
            "update private.intake_write_rows set status=$1,responsible_id=$2::text::uuid,organisation_id=$3::text::uuid,course_run_id=$4::text::uuid,
 version=$5,updated_at=$6::text::timestamptz where version=$7 returning id", "id::uuid", "", "*";
    }
    ("private", "work_task_templates", "id", "shared_template") {
        REVIEWED_UPDATED_WORKFLOW_TEMPLATE_WRITE_ROW: "'updated'",
            "update private.workflow_template_write_row set title=$1,shared=$2,archived=$3,items=$4::text::jsonb,
            version=$5 returning *", "c.id", "workflow_template_write_row", "id", "id::text,version", "and c.shared";
    }
    ("private", "work_tasks", "id", "operations_task") {
        REVIEWED_UPDATED_WORK_EDIT_TASKS: "'updated'",
            "update private.work_edit_tasks set title=$1,description=$2,state=$3,due_at=$4::text::timestamptz,time_zone=$5,scope=$6,assignee_id=$7::text::uuid,version=$8,updated_at=$9::text::timestamptz where id=$10::text::uuid returning *", "c.id", "work_edit_tasks", "id", "id", "and c.scope='operations'";
    }
    ("public", "client_organisation_memberships", "organisation_id", "all") {
        REVIEWED_UPDATED_ACADEMY_ROLE_CLIENT: "'updated'",
            "update private.academy_role_client set removed_at=null returning *", "c.organisation_id", "academy_role_client", "user_id,organisation_id", "1", "";
        REVIEWED_UPDATED_ACADEMY_ROLE_CLIENT_2: "updated",
            "update private.academy_role_client set removed_at=$1::text::timestamptz where removed_at is null", "organisation_id";
        REVOKE_CLIENT_MEMBERSHIPS: "updated",
            "update private.grant_edit_memberships set removed_at=$1::text::timestamptz where removed_at is null", "organisation_id";
        REVIEWED_UPDATED_GRANT_EDIT_MEMBERSHIPS: "'updated'",
            "update private.grant_edit_memberships set removed_at=null where organisation_id=$1::text::uuid returning *", "c.organisation_id", "grant_edit_memberships", "user_id,organisation_id", "user_id", "";
        REVIEWED_UPDATED_STAFF_ACCOUNTS_MEMBERSHIPS: "'updated'",
            "update private.staff_accounts_memberships set removed_at=$1::text::timestamptz where user_id=$2::text::uuid and organisation_id=$3::text::uuid returning *", "c.organisation_id", "staff_accounts_memberships", "user_id,organisation_id", "1", "";
    }
    ("public", "course_enrolments", "course_run_id", "all") {
        REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS: "updated",
            "update private.academy_role_enrolments set status='removed',updated_at=$1::text::timestamptz where status='enrolled'", "course_run_id";
        REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION: "'updated'",
            "update private.enrol_write_registration set status=$1,course_content_version=$2,updated_at=$3::text::timestamptz returning *", "c.course_run_id", "enrol_write_registration", "course_run_id,user_id", "1", "";
        REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2: "updated",
            "update private.enrol_write_registration set status='removed',updated_at=$1::text::timestamptz where status='enrolled'", "course_run_id";
        REVIEWED_UPDATED_MATERIALS_EDIT_ENROLLED: "'updated'",
            "update private.act_materials_edit_enrolled set course_content_version=$2 where user_id=$1::text::uuid returning *", "c.course_run_id", "act_materials_edit_enrolled", "course_run_id,user_id", "1", "";
        REVIEWED_UPDATED_MATERIALS_EDIT_ENROLLED_2: "'updated'",
            "update private.act_materials_edit_enrolled set course_content_version=$1 where course_content_version is null returning *", "c.course_run_id", "act_materials_edit_enrolled", "course_run_id,user_id", "1", "";
        REVIEWED_UPDATED_PARTICIPANT_CHANGE_ENROLMENTS: "updated",
            "update private.participant_change_enrolments set status='removed',updated_at=$1::text::timestamptz where status='enrolled'", "course_run_id";
        REVIEWED_UPDATED_PROGRESS_SET_PIN: "'updated'",
            "update private.act_progress_set_pin set course_completion_policy_version=$1 returning *", "c.course_run_id", "act_progress_set_pin", "course_run_id,user_id", "1", "";
        REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS: "'updated'",
            "update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,updated_at=$3::text::timestamptz where course_run_id=$1::text::uuid returning *", "c.course_run_id", "participant_assign_enrolments", "course_run_id,user_id", "1", "";
        REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS: "created",
            "insert into private.participant_assign_enrolments(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version)
         values($1::text::uuid,$2::text::uuid,'enrolled',auth.uid(),$3,$4)", "course_run_id";
    }
    ("public", "course_runs", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_PUBLISH_RUN: "'updated'",
            "update private.academy_publish_run set published=true returning *", "c.id", "academy_publish_run", "id", "1", "";
        REVIEWED_UPDATED_ACADEMY_SCHEDULE_RUN: "'updated'",
            "update private.academy_schedule_run set time_zone=$1,delivery_type=$2,venue=$3 returning *", "c.id", "academy_schedule_run", "id", "1", "";
        REVIEWED_UPDATED_CATALOGUE_COURSE_RUNS: "'updated'",
            "update private.catalogue_course_runs set published=$1,archived_at=$2::text::timestamptz where id=$3::text::uuid returning *", "c.id", "catalogue_course_runs", "id", "1", "";
        REVIEWED_CREATED_CALENDAR_NEW_RUN: "created",
            "insert into private.calendar_new_run(template_id,organisation_id,time_zone,delivery_type,published,venue,teaching_language,creation_origin) values($1::text::uuid,$2::text::uuid,$3,$4,false,'',$5,$6) returning id::text", "id::uuid", "", "*";
        REVIEWED_CREATED_CALENDAR_NEW_RUN_2: "created",
            "insert into private.calendar_new_run(template_id,organisation_id,time_zone,delivery_type,venue,published,creation_origin) values($1::text::uuid,$2::text::uuid,$3,$4,$5,false,$6) returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_CATALOGUE_COURSE_MOVE: "'updated'",
            "update private.catalogue_course_move set organisation_id=$2::text::uuid where id=$1::text::uuid returning *", "c.id", "catalogue_course_move", "id", "1", "";
        REVIEWED_UPDATED_CATALOGUE_COURSE_RUNS_2: "'updated'",
            "update private.catalogue_course_runs set venue=$2 where id=$1::text::uuid returning *", "c.id", "catalogue_course_runs", "id", "1", "";
        REVIEWED_UPDATED_REPLAN_RUNS: "'updated'",
            "update private.replan_runs set venue=$1 where id=$2::text::uuid returning *", "c.id", "replan_runs", "id", "1", "";
        REVIEWED_UPDATED_CORRECT_RUNS: "updated",
            "update private.correct_runs set venue=$1 where venue is distinct from $1", "id";
        REVIEWED_CREATED_CREATE_JOB_RUNS: "created",
            "insert into private.create_job_runs(template_id,organisation_id,time_zone,delivery_type,venue,published,own_lecturers_only,creation_origin) values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,$7,$8) returning id::text", "id::uuid", "", "*";
        REVIEWED_CREATED_DUPLICATE_TARGET: "created",
            "insert into private.duplicate_target(template_id,organisation_id,time_zone,delivery_type,venue,published,teaching_language,own_lecturers_only,creation_origin)
 select template_id,organisation_id,time_zone,delivery_type,venue,false,teaching_language,$2,$3 from private.duplicate_source where id=$1::text::uuid returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_LIFECYCLE_RUNS: "'updated'",
            "update private.lifecycle_runs set template_id=coalesce($2::text::uuid,template_id),time_zone=$3,delivery_type=$4 where id=$1::text::uuid returning *", "c.id", "lifecycle_runs", "id", "1", "";
        REVIEWED_UPDATED_LIFECYCLE_RUNS_2: "'updated'",
            "update private.lifecycle_runs set organisation_id=$2::text::uuid where id=$1::text::uuid returning *", "c.id", "lifecycle_runs", "id", "1", "";
        REVIEWED_UPDATED_PLAN_CAT_RUNS: "'updated'",
            "update private.plan_cat_runs set published=true where id=$1::text::uuid returning *", "c.id", "plan_cat_runs", "id", "1", "";
        REVIEWED_CREATED_BLOCK_LOAD_RUNS: "created",
            "insert into private.block_load_runs(template_id,organisation_id,time_zone,creation_origin) values($1::text::uuid,$2::text::uuid,'Europe/Berlin',$3) returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_BLOCK_EDIT_RUNS: "'updated'",
            "update private.block_edit_runs set delivery_type=$1,venue=$2 returning *", "c.id", "block_edit_runs", "id", "1", "";
        REVIEWED_UPDATED_EDIT_RUN: "'updated'",
            "update private.edit_run set template_id=$1::text::uuid,time_zone=$2,delivery_type=$3,venue=$4,
                teaching_language=$5,published=false,archived_at=$6::text::timestamptz where id=$7::text::uuid returning *", "c.id", "edit_run", "id", "1", "";
        REVIEWED_CREATED_EDIT_RUN: "created",
            "insert into private.edit_run(template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,
                published,archived_at,creation_origin) values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,false,$7::text::timestamptz,$8)
                returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_EDIT_RUN_2: "'updated'",
            "update private.edit_run set published=true where id=$1::text::uuid returning *", "c.id", "edit_run", "id", "1", "";
        REVIEWED_CREATED_IMPORT_RUNS: "created",
            "insert into private.import_runs
            (template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,published,creation_origin)
            values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,false,$7) returning id::text", "id::uuid", "", "*";
        REVIEWED_UPDATED_IMPORT_RUNS: "updated",
            "update private.import_runs set published=true where id=$1::text::uuid and not published", "id";
    }
    ("public", "course_sessions", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_SCHEDULE_SLOTS: "'updated'",
            "update private.academy_schedule_slots s set starts_at=c.starts::timestamptz,ends_at=c.ends::timestamptz
        from unnest($1::text[],$2::text[],$3::text[]) c(id,starts,ends) where s.id=c.id::uuid returning s.*", "c.id", "academy_schedule_slots", "id", "1", "";
        REVIEWED_UPDATED_REPLAN_COURSES: "'updated'",
            "update private.replan_courses set starts_at=$1::text::timestamptz,ends_at=$2::text::timestamptz where id=$3::text::uuid returning *", "c.id", "replan_courses", "id", "1", "";
        REVIEWED_CREATED_DUPLICATE_TIMES: "created",
            "insert into private.act_duplicate_times(course_run_id,starts_at,ends_at)
 select $2::text::uuid,starts_at,ends_at from private.duplicate_times where course_run_id=$1::text::uuid", "id";
    }
    ("public", "course_templates", "id", "all") {
        REVIEWED_UPDATED_BLOCK_EDIT_TEMPLATES: "'updated'",
            "update private.block_edit_templates set title=$1,description=$2 returning *", "c.id", "block_edit_templates", "id", "1", "";
        REVIEWED_UPDATED_EDIT_TEMPLATE: "'updated'",
            "update private.edit_template set title=$1,description=$2,syllabus=$3,prerequisites=$4,
            owner_organisation_id=$5::text::uuid,exam_required=$6,archived_at=$7::text::timestamptz where id=$8::text::uuid returning *", "c.id", "edit_template", "id", "id::text", "";
    }
    ("public", "documents", "id", "job_material") {
        REVIEWED_UPDATED_RECEIVABLE_CLASSIFY: "'updated'",
            "update private.act_receivable_classify set kind='invoice' where kind='material' returning *", "c.id", "act_receivable_classify", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_FILING_OWNED: "'updated'",
            "update private.act_filing_owned set deleted_at=$1::text::timestamptz where deleted_at is null returning *", "c.id", "act_filing_owned", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_FILING_OWNED_2: "'updated'",
            "update private.act_filing_owned set original_name=$1 where deleted_at is null returning *", "c.id", "act_filing_owned", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_FILING_ARCHIVE: "'updated'",
            "update private.act_filing_archive set deleted_at=$1::text::timestamptz where deleted_at is null returning *", "c.id", "act_filing_archive", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_MATERIAL_RESTORE_FILE: "'updated'",
            "update private.act_material_restore_file set deleted_at=null where deleted_at is not null returning *", "c.id", "act_material_restore_file", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_PLAN_CAT_UPLOADS: "'updated'",
            "update private.act_plan_cat_uploads set scope=$1,job_id=$2::text::uuid
                        where id=$3::text::uuid and current_version_id=$4::text::uuid and scope='personal' returning *", "c.id", "act_plan_cat_uploads", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_RESERVATION_WRITE_DOCUMENT: "'updated'",
            "update private.reservation_write_document set status='quarantined',original_name=$1,mime_type=$2,size_bytes=$3 returning *", "c.id", "reservation_write_document", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_RESERVATION_WRITE_DOCUMENT_2: "'updated'",
            "update private.reservation_write_document set current_version_id=$1::text::uuid returning *", "c.id", "reservation_write_document", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
        REVIEWED_UPDATED_IMPORT_UPLOADS: "'updated'",
            "update private.act_import_uploads set scope=$1,job_id=$2::text::uuid
                        where id=$3::text::uuid and current_version_id=$4::text::uuid and scope='personal' returning *", "c.id", "act_import_uploads", "id", "1", "and c.kind='material' and c.scope in ('job_before','job_after')";
    }
    ("public", "forum_threads", "id", "all") {
        REVIEWED_UPDATED_FORUM_EDIT_CLEANUP: "'updated'",
            "update private.act_forum_edit_cleanup set
        accepted_post_id=$1::text::uuid,updated_at=$2::text::timestamptz returning *", "c.id", "act_forum_edit_cleanup", "id", "1", "";
        REVIEWED_UPDATED_FORUM_MODERATE_THREAD: "'updated'",
            "update private.act_forum_moderate_thread set
        locked=$1,pinned=$2,archived=$3,updated_at=$4::text::timestamptz returning *", "c.id", "act_forum_moderate_thread", "id", "1", "";
        REVIEWED_UPDATED_FORUM_SELECT_ANSWER: "'updated'",
            "update private.act_forum_select_answer set
        accepted_post_id=$1::text::uuid,updated_at=$2::text::timestamptz returning *", "c.id", "act_forum_select_answer", "id", "1", "";
    }
    ("public", "global_events", "id", "all") {
        REVIEWED_UPDATED_PLANNER_WRITE_GLOBAL: "updated",
            "update private.planner_write_global set title=$1,description=$2,link_url=$3,starts_at=$4::text::timestamptz,
 ends_at=$5::text::timestamptz,time_zone=$6,published=false,version=$7,updated_at=$8::text::timestamptz where id=$9::text::uuid and version=$10", "id";
        REVIEWED_UPDATED_PLANNER_WRITE_GLOBAL_2: "updated",
            "update private.planner_write_global set published=$1,archived_at=$2::text::timestamptz,
 version=$3,updated_at=$4::text::timestamptz where id=$5::text::uuid and version=$6", "id";
    }
    ("public", "invoice_items", "invoice_id", "all") {
        REVIEWED_UPDATED_BILLING_LINES: "'updated'",
            "update private.billing_lines set active=$1 where invoice_id=$2::text::uuid returning *", "c.invoice_id", "billing_lines", "invoice_id,claim_id", "1", "";
    }
    ("public", "invoices", "id", "all") {
        REVIEWED_UPDATED_BILLING_LABELS: "'updated'",
            "update private.billing_labels set labels=$1::text[] where id=$2::text::uuid returning *", "c.id", "billing_labels", "id", "1", "";
        REVIEWED_UPDATED_BILLING_INVOICES: "'updated'",
            "update private.billing_invoices set status=$1,note=$2,reviewed_by=auth.uid(),reviewed_at=$5::text::timestamptz where id=$3::text::uuid and status=$4 returning *", "c.id", "billing_invoices", "id", "1", "";
        REVIEWED_UPDATED_BILLING_INVOICES_2: "'updated'",
            "update private.billing_invoices set status=$1 where id=$2::text::uuid and status=$3 returning *", "c.id", "billing_invoices", "id", "1", "";
    }
    ("public", "job_claims", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_STAFF_CLAIM: "'updated'",
            "update private.academy_staff_claim set status='cancelled' returning *", "c.id", "academy_staff_claim", "id", "1", "";
        REVIEWED_UPDATED_RELEASE_WRITE_CLAIMS: "updated",
            "update private.release_write_claims set status='cancelled' where status='confirmed'", "id";
    }
    ("public", "job_sessions", "id", "all") {
        REVIEWED_CREATED_ACADEMY_ASSIGN_JOB_SESSIONS: "created",
            "insert into private.act_academy_assign_job_sessions(job_id,starts_at,ends_at)
        select $1::text::uuid,starts_at,ends_at from private.academy_staff_slots order by starts_at,id", "id";
        REVIEWED_UPDATED_REPLAN_OFFERS: "'updated'",
            "update private.replan_offers set starts_at=$1::text::timestamptz,ends_at=$2::text::timestamptz where course_session_id=$3::text::uuid returning *", "c.id", "replan_offers", "id", "1", "";
        REVIEWED_CREATED_CREATE_JOB_SESSIONS: "created",
            "insert into private.act_create_job_sessions(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,id,starts_at,ends_at from private.create_job_courses where course_run_id=$2::text::uuid", "id";
        REVIEWED_CREATED_SICK_TIMES: "created",
            "insert into private.act_sick_times(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,t.course_session_id,s.starts_at,s.ends_at from private.sick_slots s left join private.sick_session_source t using(starts_at,ends_at) where s.id=any($2::text[]::uuid[])", "id";
        REVIEWED_CREATED_PLAN_CAT_SLOTS: "created",
            "insert into private.act_plan_cat_slots(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,id,starts_at,ends_at from private.plan_cat_sessions", "id";
        REVIEWED_CREATED_BLOCK_LOAD_SLOTS: "created",
            "insert into private.act_block_load_slots(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,id,starts_at,ends_at from private.block_load_times where course_run_id=$2::text::uuid", "id";
        REVIEWED_CREATED_IMPORT_SLOTS: "created",
            "insert into private.act_import_slots(job_id,course_session_id,starts_at,ends_at)
            select $1::text::uuid,id,starts_at,ends_at from private.import_sessions where course_run_id=$2::text::uuid", "id";
    }
    ("public", "jobs", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_STAFF_POSITION: "'updated'",
            "update private.academy_staff_position set status='archived',capacity=$1 returning *", "c.id", "academy_staff_position", "id", "1", "";
        REVIEWED_UPDATED_ALLOCATE_JOBS: "'updated'",
            "update private.allocate_jobs set status=$1,lifecycle_version=$2,capacity=$5 where id=$3::text::uuid and lifecycle_version=$4 returning *", "c.id", "allocate_jobs", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_REPLAN_JOBS: "'updated'",
            "update private.replan_jobs set lifecycle_version=$2,terms_version=$3,capacity=$4 where id=$1::text::uuid returning *", "c.id", "replan_jobs", "id", "1", "";
        REVIEWED_UPDATED_REPLAN_JOBS_2: "'updated'",
            "update private.replan_jobs set lifecycle_version=$2,terms_version=$3,location=$4,description=$5,terms=$6,capacity=$7 where id=$1::text::uuid returning *", "c.id", "replan_jobs", "id", "1", "";
        REVIEWED_UPDATED_REPLAN_JOBS_3: "'updated'",
            "update private.replan_jobs set lifecycle_version=$2,terms_version=$3,location=$4,description=$5,terms=$6,rate_unit=$7,amount=$8::text::numeric,total_amount=$9::text::numeric,capacity=$10 where id=$1::text::uuid returning *", "c.id", "replan_jobs", "id", "1", "";
        REVIEWED_UPDATED_CORRECT_JOBS: "'updated'",
            "update private.correct_jobs set title=$1,description=$2,location=$3,terms=$4,claim_deadline=$5::text::timestamptz,rate_unit=$6,amount=$7::text::numeric,total_amount=$8::text::numeric,terms_version=$9,lifecycle_version=$10,capacity=$11 returning *", "c.id", "correct_jobs", "id", "1", "";
        REVIEWED_UPDATED_CORRECT_JOBS_2: "'updated'",
            "update private.correct_jobs set amount=$1::text::numeric,total_amount=$2::text::numeric,currency=$3,rate_unit=$4,requires_contract=$5,terms_version=$6,lifecycle_version=$7,capacity=$8 returning *", "c.id", "correct_jobs", "id", "1", "";
        REVIEWED_UPDATED_CREATE_JOB_JOBS: "'updated'",
            "update private.create_job_jobs set status=$1,lifecycle_version=$2,capacity=1 where id=$3::text::uuid and status='draft' returning *", "c.id", "create_job_jobs", "id", "1", "";
        REVIEWED_UPDATED_DISPATCH_WRITE_JOBS: "'updated'",
            "update private.dispatch_write_jobs set lifecycle_version=$2,capacity=$4 where id=$1::text::uuid and lifecycle_version=$3 returning *", "c.id", "dispatch_write_jobs", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_LIFECYCLE_OFFER: "'updated'",
            "update private.lifecycle_offer set title=$2,description=$3,customer_name=$4,delivery_type=$5,location=$6,time_zone=$7,terms=$8,
 claim_deadline=$9::text::timestamptz,terms_version=$10,lifecycle_version=$11,capacity=$12 where id=$1::text::uuid returning *", "c.id", "lifecycle_offer", "id", "1", "";
        REVIEWED_UPDATED_LIFECYCLE_OFFER_2: "'updated'",
            "update private.lifecycle_offer set status=$2,claim_deadline=$3::text::timestamptz,lifecycle_version=$4,capacity=$5 where id=$1::text::uuid returning *", "c.id", "lifecycle_offer", "id", "1", "";
        REVIEWED_UPDATED_LIFECYCLE_OFFER_3: "'updated'",
            "update private.lifecycle_offer set title=$2,description=$3,lifecycle_version=$4,capacity=$5 where id=$1::text::uuid returning *", "c.id", "lifecycle_offer", "id", "1", "";
        REVIEWED_UPDATED_LIFECYCLE_OFFER_4: "'updated'",
            "update private.lifecycle_offer set status=$2,lifecycle_version=$3,capacity=$4 where id=$1::text::uuid returning *", "c.id", "lifecycle_offer", "id", "1", "";
        REVIEWED_UPDATED_MARKET_WRITE_JOBS: "'updated'",
            "update private.market_write_jobs set lifecycle_version=$2,capacity=$4 where id=$1::text::uuid and lifecycle_version=$3 returning *", "c.id", "market_write_jobs", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_MARKET_WRITE_OFFERS: "'updated'",
            "update private.market_write_offers set lifecycle_version=$2,capacity=$4 where id=$1::text::uuid and lifecycle_version=$3 returning *", "c.id", "market_write_offers", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_MARKET_WRITE_OFFERS_2: "updated",
            "update private.market_write_offers set status=$2,lifecycle_version=$3,capacity=$5 where id=$1::text::uuid and status='draft' and lifecycle_version=$4", "id";
        REVIEWED_UPDATED_RELEASE_WRITE_JOBS: "updated",
            "update private.release_write_jobs set status=$1,lifecycle_version=$2,capacity=$4 where lifecycle_version=$3", "id";
        REVIEWED_UPDATED_RELEASE_WRITE_JOBS_2: "updated",
            "update private.release_write_jobs set claim_deadline=null,lifecycle_version=$1,capacity=$3 where lifecycle_version=$2", "id";
        REVIEWED_UPDATED_SICK_SOURCE: "'updated'",
            "update private.sick_source set capacity=$1,status=$2 returning *", "c.id", "sick_source", "id", "id", "";
        REVIEWED_UPDATED_RELEASE_WRITE_JOBS_3: "'updated'",
            "update private.release_write_jobs set status='published',lifecycle_version=$1,capacity=$2 returning *", "c.id", "release_write_jobs", "id", "lifecycle_version", "";
        REVIEWED_UPDATED_BLOCK_EDIT_JOBS: "'updated'",
            "update private.block_edit_jobs set title=$2,description=$3,terms=$4,amount=$5::text::numeric,total_amount=$5::text::numeric,delivery_type=$6,location=coalesce($7,location),terms_version=$8,capacity=$9 where id=$1::text::uuid returning *", "c.id", "block_edit_jobs", "id", "title,description,delivery_type,location", "";
        REVIEWED_UPDATED_IMPORT_JOBS: "updated",
            "update private.import_jobs set status='filled' where id=$1::text::uuid and status='published'", "id";
    }
    ("public", "knowledge_categories", "id", "all") {
        REVIEWED_UPDATED_KNOWLEDGE_WRITE_CATEGORIES: "'updated'",
            "update private.knowledge_write_categories set slug=$1,label_de=$2,label_en=$3,archived=$4 where kind=$5 and id=$6::text::uuid returning *", "c.id", "knowledge_write_categories", "id", "id::text", "";
    }
    ("public", "organisation_contacts", "id", "all") {
        REVIEWED_UPDATED_CATALOGUE_ORG_CONTACTS: "'updated'",
            "update private.catalogue_org_contacts set name=$2,position=$3,email=$4,phone=$5,notes=$6,archived_at=$7::text::timestamptz where id=$1::text::uuid returning *", "c.id", "catalogue_org_contacts", "id", "id::text", "";
    }
    ("public", "organisation_private_details", "organisation_id", "all") {
        REVIEWED_UPDATED_CATALOGUE_ORG_NOTES: "'updated'",
            "update private.catalogue_org_notes set private_notes=$1 returning *", "c.organisation_id", "catalogue_org_notes", "organisation_id", "1", "";
        REVIEWED_UPDATED_ORGANISATION_CREATE_DETAILS: "'updated'",
            "update private.organisation_create_details set private_notes='' returning *", "c.organisation_id", "organisation_create_details", "organisation_id", "1", "";
    }
    ("public", "organisations", "id", "all") {
        REVIEWED_UPDATED_CATALOGUE_ORG_COMPANY: "'updated'",
            "update private.catalogue_org_company set name=$2,country=$3,time_zone=$4,industry=$5,city=$6,tags=$7,archived_at=$8::text::timestamptz where id=$1::text::uuid returning *", "c.id", "catalogue_org_company", "id", "1", "";
    }
    ("public", "profile_details", "user_id", "all") {
        CREATED_PROFILES_WRITE_DETAILS: "created",
            "insert into private.profiles_write_details(user_id,country,languages,teaching_experience,labels)
 values(auth.uid(),$1,$2,$3,$4) on conflict(user_id) do nothing", "user_id";
        UPDATED_PROFILES_WRITE_DETAILS: "'updated'",
            "update private.profiles_write_details set country=$1,languages=$2,teaching_experience=$3,labels=$4,updated_at=$5::text::timestamptz
 where user_id=auth.uid() returning *", "c.user_id", "profiles_write_details", "user_id", "1", "";
    }
    ("public", "profiles", "id", "all") {
        REVIEWED_UPDATED_ACADEMY_ACTIVATION_MEMBER: "'updated'",
            "update private.academy_activation_member set active=$1 returning *", "c.id", "academy_activation_member", "id", "1", "";
        REVIEWED_UPDATED_ACADEMY_PERSONAL_WRITE_ACCOUNT: "'updated'",
            "update private.academy_personal_write_account set display_name=$1 returning *", "c.id", "academy_personal_write_account", "id", "display_name", "";
        REVIEWED_UPDATED_ACADEMY_PERSONAL_WRITE_ACCOUNT_2: "'updated'",
            "update private.academy_personal_write_account set locale=$1 returning *", "c.id", "academy_personal_write_account", "id", "1", "";
        REVIEWED_UPDATED_ACCOUNT_WRITE_NAME: "'updated'",
            "update private.account_write_name set display_name=$1 where id=auth.uid() returning *", "c.id", "account_write_name", "id", "display_name", "";
        REVIEWED_UPDATED_ACTIVATION_PROFILE: "'updated'",
            "update private.activation_profile set active=$1 where id=$2::text::uuid returning *", "c.id", "activation_profile", "id", "id", "";
        REVIEWED_UPDATED_CATALOGUE_EDIT_PROFILES: "'updated'",
            "update private.catalogue_edit_profiles set display_name=$2,locale=$3,time_zone=$4 where id=$1::text::uuid returning *", "c.id", "catalogue_edit_profiles", "id", "1", "";
        REVIEWED_UPDATED_SETTINGS_PROFILE: "'updated'",
            "update private.settings_profile set locale=$1 where id=auth.uid() returning *", "c.id", "settings_profile", "id", "id", "";
        REVIEWED_UPDATED_PARTICIPANT_PROFILE_WRITE: "'updated'",
            "update private.participant_profile_write set display_name=$1,locale=$2,time_zone=$3 returning *", "c.id", "participant_profile_write", "id", "1", "";
        REVIEWED_UPDATED_PROFILES_WRITE_ACCOUNT: "'updated'",
            "update private.profiles_write_account set display_name=$1,bio_de=$2,bio_en=$3,phone=$4,time_zone=$5,locale=$6 where id=auth.uid() returning *", "c.id", "profiles_write_account", "id", "1", "";
    }
    ("public", "topics", "id", "all") {
        REVIEWED_UPDATED_KNOWLEDGE_WRITE_TOPICS: "'updated'",
            "update private.knowledge_write_topics set label_de=$1,label_en=$2,kind=$3,parent_id=$4::text::uuid,aliases=$5,description_de=$6,description_en=$7,version=$8
 where id=$9::text::uuid and version=$10 and archived_at is null returning *", "c.id", "knowledge_write_topics", "id", "id", "";
        REVIEWED_UPDATED_KNOWLEDGE_WRITE_TOPICS_2: "'updated'",
            "update private.knowledge_write_topics set archived_at=$2::text::timestamptz,version=$3 where id=$1::text::uuid returning *", "c.id", "knowledge_write_topics", "id", "id", "";
    }
    ("public", "wiki_pages", "id", "all") {
        REVIEWED_UPDATED_WIKI_AUTHOR_PAGE: "'updated'",
            "update private.wiki_author_page set current_version=$1,published_version=$2,archived=$3,updated_at=$5::text::timestamptz where id=$4::text::uuid returning *", "c.id", "wiki_author_page", "id", "1", "";
    }
    ("public", "wiki_revisions", "id", "all") {
        REVIEWED_CREATED_WIKI_AUTHOR_REVISION: "created",
            "insert into private.act_wiki_author_revision(page_id,version,title,locale,category_id,content,content_text,editor_id,published) values($1::text::uuid,$2,$3,$4,$5::text::uuid,$6::text::jsonb,$7,auth.uid(),$8)", "id";
    }
}
pub(crate) const REVIEWED_REPLACE_ROLES: &str = "with removed as (delete from private.grant_edit_roles where user_id=$1::text::uuid and not(role=any($2::text[])) returning user_id), added as (
 insert into private.grant_edit_roles(user_id,role) select $1::text::uuid,r from unnest($2::text[]) r on conflict do nothing returning user_id), recorded as (
 insert into private.command_business_activity(actor_id,action,resource_id,resource_kind)
 select auth.uid(),'activity.user_roles.deleted',user_id,'user_roles' from removed union all
 select auth.uid(),'activity.user_roles.created',user_id,'user_roles' from added)
 select 1 from added";
pub(crate) const REVIEWED_LINKED_SESSIONS: &str = "with added as (insert into private.lifecycle_course_slots(course_run_id,starts_at,ends_at)
 select $4::text::uuid,a,b from unnest($2::text[]::timestamptz[],$3::text[]::timestamptz[]) as slots(a,b) returning id,starts_at,ends_at), linked as (
 insert into private.lifecycle_slots(job_id,course_session_id,starts_at,ends_at) select $1::text::uuid,id,starts_at,ends_at from added returning id), recorded as (
 insert into private.command_business_activity(actor_id,action,resource_id,resource_kind)
 select auth.uid(),'activity.course_sessions.created',id,'course_sessions' from added union all
 select auth.uid(),'activity.job_sessions.created',id,'job_sessions' from linked)
 select 1 from linked";

#[allow(dead_code)]
pub(crate) const COMPOUND: &[Hook] = &[
    (
        "public.user_roles",
        "user_id",
        "all",
        &[REVIEWED_REPLACE_ROLES],
    ),
    (
        "public.course_sessions",
        "id",
        "all",
        &[REVIEWED_LINKED_SESSIONS],
    ),
    (
        "public.job_sessions",
        "id",
        "all",
        &[REVIEWED_LINKED_SESSIONS],
    ),
];
