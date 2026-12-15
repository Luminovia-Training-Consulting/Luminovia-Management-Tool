//! One statement owns the mutation and its activity rows. The command view
//! still checks authorization. RETURNING emits one event per affected row,
//! including repeated parent keys and excluding conflicts that inserted
//! nothing. Only updates guaranteed to change a business field belong here.
//! The offline installer fingerprints these same static statements.
macro_rules! event {
    ($table:literal, $operation:literal, $key:literal, $filter:literal) => {
        concat!("insert into private.command_business_activity(actor_id,action,resource_id,resource_kind) ",
            "select auth.uid(),'activity.",$table,".",$operation,"',",$key,",'", $table,"' from changed ",$filter)
    };
}

macro_rules! command {
    // Preserve affected-row counts without materializing a response. Use
    // a bound key only when the INSERT view assigns exactly that parameter.
    ($kind:literal,$op:literal,$sql:literal,$key:literal) => {
        concat!(
            "with changed as (",
            $sql,
            " returning ",
            $key,
            " as activity_key) ",
            event!($kind, $op, "activity_key", "")
        )
    };
    // Preserve existing RETURNING columns and apply any activity filter
    // to the event stream alone, never to the command result.
    ($kind:literal,$op:literal,$sql:literal,$key:literal,$filter:literal,$result:literal) => {
        concat!(
            "with changed as (",
            $sql,
            "), recorded as (",
            event!($kind, $op, $key, $filter),
            ") select ",
            $result,
            " from changed"
        )
    };
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

macro_rules! commands {
    ($(($schema:literal,$kind:literal,$column:literal,$mode:literal) {
        $($name:ident: $operation:literal, $query:literal, $key:literal $(,$filter:literal,$result:literal)?;)+
    })+) => {
        $($(pub(crate) const $name: &str = participant_statement!($name,$kind,$operation,$query,$key $(,$filter,$result)?);)+)+
        // This index is consumed only in the reader installer binary.
        #[allow(dead_code)]
        pub(crate) const HOOKS: &[Hook] = &[
            $((concat!($schema,".",$kind),$column,$mode,&[$($name),+]),)+
        ];
    };
}

include!("business_activity_remaining.rs");

commands! {
    ("private", "teaching_timesheets", "id", "all") {
        UPDATED_TEACHING_TIME: "updated",
            "update private.staff_clock_rows set starts_at=$1::text::timestamptz,ends_at=$2::text::timestamptz,
            break_minutes=$3,note=$4,state='draft',version=$5,updated_at=$6::text::timestamptz,reviewed_by=null,reviewed_at=null,review_note=''
            where id=$7::text::uuid and version=$8", "id";
        CREATED_TEACHING_TIME: "created",
            "insert into private.staff_clock_rows(id,session_id,lecturer_id,starts_at,ends_at,break_minutes,note)
            values($1::text::uuid,$2::text::uuid,auth.uid(),$3::text::timestamptz,$4::text::timestamptz,$5,$6)", "id";
        REVIEWED_TEACHING_TIME: "updated",
            "update private.staff_clock_rows set state=$1,version=$2,reviewed_by=$3::text::uuid,
        reviewed_at=$4::text::timestamptz,review_note=$5,updated_at=$6::text::timestamptz where id=$7::text::uuid and version=$8", "id";
    }
    ("private", "academy_course_instructors", "course_id", "all") {
        CREATED_ACADEMY_STAFF_ALLOCATION: "created",
            "insert into private.academy_staff_allocation(course_id,instructor_id,claim_id,assigned_by,request_id)
        select id,instructor_id,claim_id,actor_id,request_id from private.academy_staff_target", "course_id";
    }
    ("private", "academy_customer_settings", "", "all") {
        CREATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS: "created",
            "insert into private.academy_customer_mutate_settings(organisation_id,revision,settings)
            values($1::text::uuid,$2,$3::text::jsonb)", "null::uuid";
    }
    ("private", "academy_management_delegations", "user_id", "all") {
        UPDATED_ACADEMY_ROLE_DELEGATION: "updated",
            "update private.academy_role_delegation
                    set enabled=true,version=$2,updated_by=$1::text::uuid,updated_at=$4::text::timestamptz where version=$3", "user_id";
        CREATED_ACADEMY_ROLE_DELEGATION: "created",
            "insert into private.academy_role_delegation(user_id,enabled,version,updated_by)
                        select id,true,1,$1::text::uuid from private.academy_role_target", "user_id";
        UPDATED_ACADEMY_ROLE_DELEGATION_2: "updated",
            "update private.academy_role_delegation set enabled=false,version=$2,
                updated_by=$1::text::uuid,updated_at=$4::text::timestamptz where enabled and version=$3", "user_id";
        CREATED_ACADEMY_MANAGE_DELEGATION: "created",
            "insert into private.academy_manage_delegation(user_id,enabled,version,updated_by)
             values($1::text::uuid,$2,$3,$4::text::uuid)", "user_id";
    }
    ("private", "announcement_publications", "revision_id", "all") {
        CREATED_ASSIST_EDIT_PUBLICATIONS: "created",
            "insert into private.assist_edit_publications(revision_id,published_by) values($1::text::uuid,auth.uid())", "$1::text::uuid";
    }
    ("private", "announcement_revisions", "id", "all") {
        CREATED_ASSIST_EDIT_REVISIONS: "created",
            "insert into private.assist_edit_revisions(announcement_id,revision,title_de,title_en,body_de,body_en,important,audience_roles,starts_at,ends_at,time_zone,created_by)
 values($1::text::uuid,$2,$3,$4,$5,$6,$7,$8,$9::text::timestamptz,$10::text::timestamptz,$11,auth.uid()) returning id::text", "id::uuid", "", "*";
    }
    ("private", "assignment_amendments", "id", "all") {
        CREATED_REPLAN_AMENDMENTS: "created",
            "insert into private.replan_amendments(claim_id,change_id,version,original,accepted,manager_id,lecturer_id,approval_mode)
 values($1::text::uuid,$2::text::uuid,$3,$4::text::jsonb,$5::text::jsonb,$6::text::uuid,$7::text::uuid,$8) returning id::text", "id::uuid", "", "*";
        CREATED_CORRECT_AMENDMENTS: "created",
            "insert into private.correct_amendments(claim_id,change_id,version,original,accepted,manager_id,lecturer_id,approval_mode)
 values($1::text::uuid,$2::text::uuid,$3,$4::text::jsonb,$5::text::jsonb,auth.uid(),$6::text::uuid,'staff_correction') returning id::text", "id::uuid", "", "*";
    }
    ("private", "assignment_change_requests", "id", "all") {
        CREATED_PROPOSAL_SUBMITTED: "created",
            "insert into private.proposal_submitted(claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,requested_by_customer,company_review_patch,company_review_organisation_id,company_review_price)
 values($1::text::uuid,auth.uid(),$2::text::uuid,$3,'submitted',$4::text::jsonb,$5::text::jsonb,$6,true,$7::text::jsonb,$8::text::uuid,$9::text::jsonb) returning id::text", "id::uuid", "", "*";
        CREATED_REPLAN_SIBLINGS: "created",
            "insert into private.replan_siblings(claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,shared_schedule_group_id)
 values($1::text::uuid,auth.uid(),$2::text::uuid,$3,'submitted',$4::text::jsonb,$5::text::jsonb,$6,$7::text::uuid) returning id::text", "id::uuid", "", "*";
        CREATED_AMEND_REQUESTS: "created",
            "insert into private.amend_requests(claim_id,requester_id,lecturer_id,reason,original,proposed,source_hash,requested_by_customer,requires_coordination)
 values($1::text::uuid,auth.uid(),$2::text::uuid,$3,$4::text::jsonb,$5::text::jsonb,$6,$7,$8) returning id::text", "id::uuid", "", "*";
        CREATED_CORRECT_CHANGES: "created",
            "insert into private.correct_changes(claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,manager_approved_by,manager_approved_at,staff_direct)
 values($1::text::uuid,auth.uid(),$2::text::uuid,$3,'draft',$4::text::jsonb,$5::text::jsonb,$6,auth.uid(),$7::text::timestamptz,true) returning id::text", "id::uuid", "", "*";
    }
    ("private", "assignment_withdrawals", "id", "all") {
        CREATED_RELEASE_WRITE_ITEMS: "created",
            "insert into private.release_write_items(claim_id,lecturer_id,status,reason,resolved_at)
 values($1::text::uuid,auth.uid(),$2,$3,$4::text::timestamptz) returning id::text", "id::uuid", "", "*";
    }
    ("private", "client_course_requests", "id", "all") {
        CREATED_REQUEST_WRITE_SUBMISSIONS: "created",
            "insert into private.request_write_submissions(organisation_id,requested_by,client_id,payload) values($1::text::uuid,auth.uid(),$2::text::uuid,$3::text::jsonb) returning id::text", "id::uuid", "", "*";
        CREATED_CREATE_JOB_REQUESTS: "created",
            "insert into private.create_job_requests(requested_by,client_id,organisation_id,payload,creation_options)
 values(auth.uid(),$1::text::uuid,$2::text::uuid,$3::text::jsonb,$4::text::jsonb) returning id::text", "id::uuid", "", "*";
    }
    ("private", "company_dispatch_settings", "organisation_id", "all") {
        CREATED_CLASS_WRITE_DEFAULTS: "created",
            "insert into private.class_write_defaults(organisation_id,contact_id) values($1::text::uuid,$2::text::uuid)", "organisation_id";
    }
    ("private", "company_participant_memberships", "organisation_id", "all") {
        UPDATED_ACADEMY_ROLE_PARTICIPANT: "updated",
            "update private.academy_role_participant set status='active',invitation_id=null,
           link_request_id=$1::text::uuid,invited_by=$2::text::uuid,joined_at=$5::text::timestamptz,removed_at=null,version=$3 where version=$4", "organisation_id";
        CREATED_ACADEMY_ROLE_PARTICIPANT: "created",
            "insert into private.academy_role_participant(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
            select organisation_id,id,'active',$1::text::uuid,$2::text::uuid,$3::text::timestamptz from private.academy_role_target", "organisation_id";
        UPDATED_ACADEMY_ROLE_PARTICIPANT_2: "updated",
            "update private.academy_role_participant set status='removed',removed_at=$3::text::timestamptz,version=$1
                where status='active' and version=$2", "organisation_id";
        CREATED_GRANT_PLACE_MEMBERSHIP: "created",
            "insert into private.grant_place_membership(organisation_id,user_id,status,link_request_id,invited_by,class_id)
 values($1::text::uuid,$2::text::uuid,'pending',$3::text::uuid,auth.uid(),$4::text::uuid)", "organisation_id";
        CREATED_PARTICIPANT_INVITE_MEMBERSHIP: "created",
            "insert into private.participant_invite_membership(organisation_id,user_id,status,link_request_id,invited_by,version)
                values($1::text::uuid,$2::text::uuid,'pending',$3::text::uuid,auth.uid(),1)", "organisation_id";
    }
    ("private", "company_premium_settings", "organisation_id", "all") {
        CREATED_CATALOGUE_LMS_SETTINGS: "created",
            "insert into private.catalogue_lms_settings(organisation_id) values($1::text::uuid)", "organisation_id";
    }
    ("private", "course_class_assignments", "course_id", "all") {
        CREATED_PLACEMENT_WRITE_ASSIGNMENT: "created",
            "insert into private.placement_write_assignment(course_id,organisation_id,class_id,version) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4)", "course_id";
        CREATED_CALENDAR_ASSIGNMENT: "created",
            "insert into private.calendar_assignment(course_id,organisation_id,class_id,version) values($1::text::uuid,$2::text::uuid,$3::text::uuid,1)", "$1::text::uuid";
    }
    ("private", "course_classes", "id", "all") {
        CREATED_CLASS_WRITE_CLASSES: "created",
            "insert into private.class_write_classes(organisation_id,name,meeting_url) values($1::text::uuid,$2,$3)", "id";
        CREATED_PLACEMENT_WRITE_CLASSES: "created",
            "insert into private.placement_write_classes(organisation_id,name) values($1::text::uuid,$2) returning id::text", "id::uuid", "", "*";
    }
    ("private", "course_completion_records", "run_id", "all") {
        UPDATED_WS_EDIT_CERT: "updated",
            "update private.ws_edit_cert set revoked_at=$3::text::timestamptz,revoked_by=auth.uid(),revocation_reason=$1 where id=$2::text::uuid and revoked_at is null returning id,run_id", "run_id", "", "id";
        CREATED_WS_EDIT_CERT: "created",
            "insert into private.ws_edit_cert(run_id,user_id,snapshot,academy_pdf_brand) values($1::text::uuid,auth.uid(),$2::text::jsonb,$3::text::jsonb) returning id::text,run_id", "run_id", "", "id";
    }
    ("private", "course_exam_settings", "run_id", "all") {
        CREATED_EXAM_LOCK_SETTINGS: "created",
            "insert into private.exam_lock_settings(run_id,required,version,updated_by,updated_at) values($1::text::uuid,$2,$3,auth.uid(),$4::text::timestamptz)", "run_id";
        CREATED_CALENDAR_EXAM: "created",
            "insert into private.calendar_exam(run_id,required,updated_by) values($1::text::uuid,true,auth.uid())", "$1::text::uuid";
        CREATED_TIMED_SCHEDULE_SETTINGS: "created",
            "insert into private.timed_schedule_settings(run_id,required,version,updated_by)
 values($1::text::uuid,true,1,auth.uid())", "run_id";
        CREATED_TIMED_WITHOUT_SETTINGS: "created",
            "insert into private.timed_without_settings(run_id) values($1::text::uuid) on conflict do nothing", "run_id";
        CREATED_EDIT_EXAM: "created",
            "insert into private.edit_exam(run_id,required,updated_by) values($1::text::uuid,true,auth.uid())", "$1::text::uuid";
        CREATED_IMPORT_EXAMS: "created",
            "insert into private.import_exams(run_id,required,updated_by) values($1::text::uuid,true,auth.uid())", "$1::text::uuid";
    }
    ("private", "course_readiness_tasks", "id", "all") {
        UPDATED_START_EDIT_TASKS: "updated",
            "update private.start_edit_tasks set title=$1,responsible_user_id=$2::text::uuid,required=$3,due_at=$4::text::timestamptz,completed_at=$5::text::timestamptz,completed_by=$6::text::uuid,archived_at=$7::text::timestamptz,version=$9 where id=$8::text::uuid and version=$10", "id";
        CREATED_START_EDIT_TASKS: "created",
            "insert into private.start_edit_tasks(course_run_id,title,responsible_user_id,required,due_at) values($1::text::uuid,$2,$3::text::uuid,$4,$5::text::timestamptz) returning id::text", "id::uuid", "", "*";
        UPDATED_START_DONE_TASKS: "updated",
            "update private.start_done_tasks set completed_at=$4::text::timestamptz,completed_by=auth.uid(),version=$2 where id=$1::text::uuid and version=$3", "id";
        UPDATED_START_DONE_TASKS_2: "updated",
            "update private.start_done_tasks set completed_at=null,completed_by=null,version=$2 where id=$1::text::uuid and version=$3", "id";
    }
    ("private", "course_submission_settings", "run_id", "all") {
        CREATED_CW_SETTINGS_INTAKE: "created",
            "insert into private.cw_settings_intake(run_id,enabled) values($1::text::uuid,$2)", "run_id";
    }
    ("private", "course_submissions", "run_id", "all") {
        CREATED_UPLOAD_NEW_SUBMISSION: "created",
            "insert into private.upload_new_submission(version_id,run_id,expected_sha256,is_exam,assignment_id,assignment_version) values($1::text::uuid,$2::text::uuid,$3,$4,$5::text::uuid,$6)", "$2::text::uuid";
    }
    ("private", "course_timed_exams", "run_id", "all") {
        UPDATED_TIMED_GRADE_EXAM: "updated",
            "update private.timed_grade_exam set version=$1,published_at=$3::text::timestamptz where version=$2 and published_at is null", "run_id";
        CREATED_TIMED_SCHEDULE_EXAM: "created",
            "insert into private.timed_schedule_exam(run_id,title,visible_from,starts_at,ends_at,pass_percent)
 values($1::text::uuid,$2,$3::text::timestamptz,$4::text::timestamptz,$5::text::timestamptz,$6)", "run_id";
    }
    ("private", "course_workspace_settings", "run_id", "all") {
        CREATED_OPERATIONAL_WORKSPACE: "created",
            "insert into private.operational_workspace(run_id,contact_id,version) values($1::text::uuid,$2::text::uuid,1)", "$1::text::uuid";
        CREATED_CALENDAR_WORKSPACE: "created",
            "insert into private.calendar_workspace(run_id,contact_id,version) values($1::text::uuid,$2::text::uuid,1)", "$1::text::uuid";
        CREATED_WS_EDIT_SETTINGS: "created",
            "insert into private.ws_edit_settings(run_id) select $1::text::uuid where not exists(select from private.ws_edit_settings)", "run_id";
        UPDATED_WS_EDIT_SETTINGS: "updated",
            "update private.ws_edit_settings set contact_id=$1::text::uuid,version=$3 where version=$2 returning version,run_id,contact_id", "run_id", "", "version";
    }
    ("private", "delivery_submissions", "id", "all") {
        CREATED_EVIDENCE_WRITE_SUB: "created",
            "insert into private.evidence_write_sub(session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end)
 values($1::text::uuid,$2,auth.uid(),$3,$4::text::timestamptz,$5::text::timestamptz,$6,$7,$8,$9::text::timestamptz,$10::text::timestamptz) returning id::text", "id::uuid", "", "*";
    }
    ("private", "job_briefings", "job_id", "all") {
        CREATED_DISPATCH_WRITE_BRIEF: "created",
            "insert into private.dispatch_write_brief(job_id,reference_url,reference_label,reference_description,contact_name,contact_email,contact_phone,contact_description,contact_visibility,version,updated_by) values ($1::text::uuid,$2,$3,$4,$5,$6,$7,$8,$9,$10,auth.uid())", "job_id";
    }
    ("private", "job_dispatch", "job_id", "all") {
        CREATED_DISPATCH_WRITE_DETAILS: "created",
            "insert into private.dispatch_write_details(job_id,organisation_id,class_id,class_name,meeting_url,contact) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5,$6::text::jsonb)", "job_id";
    }
    ("private", "job_substitutions", "id", "all") {
        CREATED_HANDOFF_WRITE_NEW: "created",
            "insert into private.handoff_write_new(original_claim_id,job_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,pricing_context,expires_at)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,auth.uid(),$4::text::uuid,$5,$6::text::jsonb,$7,$8::text::jsonb,$9::text::timestamptz) returning id::text", "id::uuid", "", "*";
    }
    ("private", "learning_program_courses", "program_id", "all") {
        DELETED_PATH_WRITE_STEPS: "deleted",
            "delete from private.path_write_steps where program_id=$1::text::uuid", "program_id";
        CREATED_PATH_WRITE_STEPS: "created",
            "insert into private.path_write_steps(program_id,position,course_id,title,curriculum_course_id) select $1::text::uuid,x.pos::int,x.run::uuid,x.title,x.original::uuid from unnest($2::text[],$3::text[],$4::text[]) with ordinality as x(run,title,original,pos)", "program_id";
    }
    ("private", "learning_program_members", "program_id", "all") {
        CREATED_PATH_ENROL_MEMBERS: "created",
            "insert into private.path_enrol_members(program_id,user_id) values($1::text::uuid,$2::text::uuid)", "$1::text::uuid";
    }
    ("private", "learning_programs", "id", "all") {
        CREATED_PATH_WRITE_PROGRAM: "created",
            "insert into private.path_write_program(id,organisation_id,title,description,sequential,archived_at) values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6::text::timestamptz)", "id";
    }
    ("private", "portal_announcements", "id", "all") {
        UPDATED_ASSIST_EDIT_NOTICES: "updated",
            "update private.assist_edit_notices set published_revision_id=$1::text::uuid,version=$3,updated_at=$5::text::timestamptz where id=$2::text::uuid and version=$4", "id";
        CREATED_ASSIST_EDIT_NOTICES: "created",
            "insert into private.assist_edit_notices(created_by) values(auth.uid()) returning id::text", "id::uuid", "", "*";
    }
    ("private", "qualification_states", "user_id", "all") {
        CREATED_SKILL_WRITE_STATE: "created",
            "insert into private.skill_write_state(user_id,topic_id) values($1::text::uuid,$2::text::uuid) on conflict do nothing", "user_id";
    }
    ("private", "replacement_offers", "id", "all") {
        CREATED_SWAP_WRITE_NEW: "created",
            "insert into private.swap_write_new(original_claim_id,requested_by,reason,mode,invited_user_ids,emergency,job_version) values($1::text::uuid,auth.uid(),$2,$3,$4::text[]::uuid[],$5,$6) returning id::text", "id::uuid", "", "*";
    }
    ("private", "support_messages", "ticket_id", "all") {
        CREATED_ASSIST_UPDATE_MESSAGES: "created",
            "insert into private.assist_update_messages(ticket_id,author_id,body,internal) values($1::text::uuid,auth.uid(),$2,$3)", "$1::text::uuid";
    }
    ("private", "support_tickets", "id", "all") {
        CREATED_ASSIST_WRITE_TICKETS: "created",
            "insert into private.assist_write_tickets(requester_id,title,description,category,course_run_id,claim_id,organisation_id)
 values(auth.uid(),$1,$2,$3,$4::text::uuid,$5::text::uuid,$6::text::uuid) returning id::text", "id::uuid", "", "*";
        UPDATED_ASSIST_UPDATE_TICKET: "updated",
            "update private.assist_update_ticket set version=$2,updated_at=$4::text::timestamptz where id=$1::text::uuid and version=$3", "id";
    }
    ("private", "work_task_templates", "id", "shared_template") {
        UPDATED_PLAN_OPS_WORKFLOW: "updated",
            "update private.plan_ops_workflow set title=$1,shared=$2,archived=$3,items=$4::text::jsonb,version=$7 where id=$5::text::uuid and version=$6 returning id::text,shared", "id::uuid", "where shared", "id";
        CREATED_PLAN_OPS_WORKFLOW: "created",
            "insert into private.plan_ops_workflow(creator_id,title,shared,archived,items) values(auth.uid(),$1,$2,$3,$4::text::jsonb) returning id::text,shared", "id::uuid", "where shared", "id";
        CREATED_WORKFLOW_TEMPLATE_WRITE_ROW: "created",
            "insert into private.workflow_template_write_row(id,creator_id,title,shared,archived,items)
            values($1::text::uuid,auth.uid(),$2,$3,$4,$5::text::jsonb) returning id::text,version,shared", "id::uuid", "where shared", "id,version";
    }
    ("private", "work_tasks", "id", "operations_task") {
        CREATED_PROGRESS_MAKE_TASK: "created",
            "insert into private.progress_make_task(creator_id,assignee_id,scope,title,description,state,due_at,time_zone,source_message_id,client_id,request_payload)
 values(auth.uid(),$1::text::uuid,'operations',$2,$3,'open',$4::text::timestamptz,$5,null,$7::text::uuid,$6::text::jsonb)
 returning id::text", "id::uuid", "", "*";
        CREATED_WORK_EDIT_TASKS: "created",
            "insert into private.work_edit_tasks(creator_id,assignee_id,scope,title,description,state,due_at,time_zone,source_message_id,client_id,request_payload) values(auth.uid(),$1::text::uuid,$2,$3,$4,$5,$6::text::timestamptz,$7,$8::text::uuid,$9::text::uuid,$10::text::jsonb) returning id::text,scope", "id::uuid", "where scope='operations'", "id";
    }
    ("public", "client_organisation_memberships", "organisation_id", "all") {
        CREATED_ACADEMY_ROLE_CLIENT: "created",
            "insert into private.academy_role_client(user_id,organisation_id)
                    select id,organisation_id from private.academy_role_target", "organisation_id";
        CREATED_GRANT_EDIT_MEMBERSHIPS: "created",
            "insert into private.grant_edit_memberships(user_id,organisation_id) values($1::text::uuid,$2::text::uuid)", "organisation_id";
        CREATED_STAFF_ACCOUNTS_MEMBERSHIPS: "created",
            "insert into private.staff_accounts_memberships(user_id,organisation_id,removed_at) values($1::text::uuid,$2::text::uuid,$3::text::timestamptz)", "organisation_id";
    }
    ("public", "course_enrolments", "course_run_id", "all") {
        CREATED_ENROL_WRITE_REGISTRATION: "created",
            "insert into private.enrol_write_registration(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version)
         values($1::text::uuid,$2::text::uuid,$3,auth.uid(),$4,$5)", "course_run_id";
        CREATED_PATH_ENROL_COURSES: "created",
            "insert into private.path_enrol_courses(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version)
     values($1::text::uuid,$2::text::uuid,'enrolled',auth.uid(),$3,$4)", "course_run_id";
    }
    ("public", "course_sessions", "id", "all") {
        DELETED_ACADEMY_SCHEDULE_SLOTS: "deleted",
            "delete from private.academy_schedule_slots where not (id=any($1::text[]::uuid[]))", "id";
        CREATED_ACADEMY_SCHEDULE_SLOTS: "created",
            "insert into private.academy_schedule_slots(course_run_id,starts_at,ends_at)
        select $1::text::uuid,c.starts::timestamptz,c.ends::timestamptz
        from unnest($2::text[],$3::text[]) c(starts,ends)", "id";
        DELETED_CALENDAR_SLOTS: "deleted",
            "delete from private.calendar_slots where id=any($1::text[]::uuid[])", "id";
        CREATED_CALENDAR_SLOTS: "created",
            "insert into private.calendar_slots(course_run_id,starts_at,ends_at)
        select $1::text::uuid,c.starts::timestamptz,c.ends::timestamptz
        from unnest($2::text[],$3::text[]) c(starts,ends) returning id::text,starts_at::text", "id::uuid", "", "*";
        DELETED_REPLAN_COURSES: "deleted",
            "delete from private.replan_courses where id=any($1::text[]::uuid[])", "id";
        CREATED_REPLAN_COURSES: "created",
            "insert into private.replan_courses(course_run_id,starts_at,ends_at) values($1::text::uuid,$2::text::timestamptz,$3::text::timestamptz) returning id::text", "id::uuid", "", "*";
        DELETED_CORRECT_COURSES: "deleted",
            "delete from private.correct_courses where id=$1::text::uuid", "id";
        CREATED_CORRECT_COURSES: "created",
            "insert into private.correct_courses(course_run_id,starts_at,ends_at) values($1::text::uuid,$2::text::timestamptz,$3::text::timestamptz) returning id::text", "id::uuid", "", "*";
        CREATED_CREATE_JOB_COURSES: "created",
            "insert into private.create_job_courses(course_run_id,starts_at,ends_at) select $1::text::uuid,a,b from unnest($2::text[]::timestamptz[],$3::text[]::timestamptz[]) as slots(a,b)", "id";
        DELETED_LIFECYCLE_COURSE_SLOTS: "deleted",
            "delete from private.lifecycle_course_slots where course_run_id=$1::text::uuid and id=any($2::text[]::uuid[])", "id";
        CREATED_BLOCK_LOAD_TIMES: "created",
            "insert into private.block_load_times(course_run_id,starts_at,ends_at) select $1::text::uuid,x.a::timestamptz,x.b::timestamptz from unnest($2::text[],$3::text[]) x(a,b)", "id";
        DELETED_EDIT_SLOT: "deleted",
            "delete from private.edit_slot where course_run_id=$1::text::uuid and id=any($2::text[]::uuid[])", "id";
        CREATED_EDIT_SLOT: "created",
            "insert into private.edit_slot(course_run_id,starts_at,ends_at)
            select $1::text::uuid,a::timestamptz,b::timestamptz from unnest($2::text[],$3::text[]) as x(a,b)", "id";
        CREATED_IMPORT_SESSIONS: "created",
            "insert into private.import_sessions(course_run_id,starts_at,ends_at)
            select $1::text::uuid,a::timestamptz,b::timestamptz from unnest($2::text[],$3::text[]) as t(a,b)", "id";
    }
    ("public", "course_templates", "id", "all") {
        CREATED_CREATOR_COPY_TEMPLATES: "created",
            "insert into private.creator_copy_templates(id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required)
 select $3::text::uuid,$2,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required from private.creator_copy_templates where id=$1::text::uuid returning id::text", "id::uuid", "", "*";
        CREATED_COPY_WRITE_TEMPLATES: "created",
            "insert into private.copy_write_templates(title,owner_organisation_id) values($1,$2::text::uuid) returning id::text", "id::uuid", "", "*";
        CREATED_COPY_WRITE_TEMPLATES_2: "created",
            "insert into private.copy_write_templates(title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required)
 select $2,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required from private.copy_write_templates where id=$1::text::uuid returning id::text", "id::uuid", "", "*";
        CREATED_CREATE_JOB_TEMPLATES: "created",
            "insert into private.create_job_templates(title,description,owner_organisation_id) values($1,$2,$3::text::uuid) returning id::text", "id::uuid", "", "*";
        CREATED_BLOCK_LOAD_TEMPLATES: "created",
            "insert into private.block_load_templates(title,owner_organisation_id) values($1,$2::text::uuid) returning id::text", "id::uuid", "", "*";
        CREATED_EDIT_TEMPLATE: "created",
            "insert into private.edit_template(title,description,syllabus,prerequisites,owner_organisation_id,exam_required,archived_at)
            values($1,$2,$3,$4,$5::text::uuid,$6,$7::text::timestamptz) returning id::text", "id::uuid", "", "*";
        CREATED_IMPORT_TEMPLATES: "created",
            "insert into private.import_templates
            (title,description,syllabus,prerequisites,owner_organisation_id,exam_required)
            values($1,$2,$3,$4,$5::text::uuid,$6) returning id::text", "id::uuid", "", "*";
    }
    ("public", "documents", "id", "job_material") {
        CREATED_RESERVATION_WRITE_DOCUMENT: "created",
            "insert into private.reservation_write_document(id,owner_id,uploaded_by,scope,kind,room_id,job_id,
          original_name,mime_type,size_bytes,client_id,message_only)
          values($1::text::uuid,$2::text::uuid,auth.uid(),$3,$4,$5::text::uuid,$6::text::uuid,$7,$8,$9,$10::text::uuid,$11) returning id,kind,scope", "id::uuid", "where kind='material' and scope in ('job_before','job_after')", "id";
    }
    ("public", "forum_posts", "id", "all") {
        CREATED_FORUM_NEW_POST: "created",
            "insert into private.forum_new_post
        (thread_id,author_id,client_id,content,content_text,request_hash)
        values($1::text::uuid,auth.uid(),$2::text::uuid,
        $3::text::jsonb,$4,$5) returning id::text", "id::uuid", "", "*";
        UPDATED_FORUM_EDIT_POST: "updated",
            "update private.forum_edit_post set
        content=$1::text::jsonb,content_text=$2,version=$3,edited_at=$5::text::timestamptz
        where version=$4 and $3<>$4", "(select post_key from private.forum_actor)";
        UPDATED_FORUM_EDIT_TOMBSTONE: "updated",
            "update private.forum_edit_tombstone set
        content=$1::text::jsonb,content_text='',version=$2,deleted_at=$4::text::timestamptz
        where version=$3 and $2<>$3", "(select post_key from private.forum_actor)";
    }
    ("public", "forum_threads", "id", "all") {
        CREATED_FORUM_NEW_THREAD: "created",
            "insert into private.forum_new_thread(category_id,title,owner_id)
        values($1::text::uuid,$2,auth.uid()) returning id::text", "id::uuid", "", "*";
        UPDATED_FORUM_EDIT_METADATA: "updated",
            "update private.forum_edit_metadata set
        title=$1,category_id=$2::text::uuid,metadata_version=$3,updated_at=$5::text::timestamptz
        where metadata_version=$4 and $3<>$4 returning metadata_version", "(select thread_key from private.forum_actor)", "", "*";
    }
    ("public", "global_events", "id", "all") {
        CREATED_PLANNER_WRITE_GLOBAL: "created",
            "insert into private.planner_write_global(title,description,link_url,starts_at,ends_at,time_zone)
 values($1,$2,$3,$4::text::timestamptz,$5::text::timestamptz,$6) returning id::text", "id::uuid", "", "*";
    }
    ("public", "invoice_items", "invoice_id", "all") {
        CREATED_SUBMISSION_WRITE_ITEMS: "created",
            "insert into private.submission_write_items(invoice_id,claim_id,amendment_id,interim)
 select $1::text::uuid,x.claim::uuid,x.amendment::uuid,x.interim from unnest($2::text[],$3::text[],$4::boolean[]) as x(claim,amendment,interim)", "$1::text::uuid";
    }
    ("public", "invoices", "id", "all") {
        CREATED_SUBMISSION_WRITE_INVOICE: "created",
            "insert into private.submission_write_invoice(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,exception_approval_id,series_approval_id)
 values(auth.uid(),$1,$2::text::date,$3::text::date,$4,$5::text::numeric,$6::text::uuid,$7::text::uuid,$8::text::uuid,$9::text::uuid)
 returning id::text", "id::uuid", "", "*";
    }
    ("public", "job_claims", "id", "all") {
        CREATED_ACADEMY_STAFF_CLAIM: "created",
            "insert into private.academy_staff_claim(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,
        rate_unit,terms,terms_version)
        select $1::text::uuid,position_id,instructor_id,request_id,0,0,'EUR','fixed_total','Academy course allocation',1
        from private.academy_staff_target", "id";
        CREATED_ALLOCATE_CLAIMS: "created",
            "insert into private.allocate_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4::text::numeric,$5::text::numeric,$6,$7,$8,$9,$10::text::uuid) returning id::text", "id::uuid", "", "*";
        CREATED_PLAN_CAT_CLAIMS: "created",
            "insert into private.plan_cat_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
        values($1::text::uuid,$2::text::uuid,$3::text::uuid,0,0,'EUR','fixed_total',$4,$5) returning id::text", "id::uuid", "", "*";
        CREATED_IMPORT_CLAIMS: "created",
            "insert into private.import_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,
            rate_unit,terms,terms_version,contract_id)
            select id,$1::text::uuid,$2::text::uuid,0,0,'EUR','fixed_total',terms,terms_version,$3::text::uuid
            from private.import_jobs where id=$4::text::uuid returning id::text", "id::uuid", "", "*";
    }
    ("public", "job_sessions", "id", "all") {
        DELETED_REPLAN_OFFERS: "deleted",
            "delete from private.replan_offers where job_id=$1::text::uuid", "id";
        CREATED_REPLAN_OFFERS: "created",
            "insert into private.replan_offers(job_id,starts_at,ends_at)
             select $1::text::uuid,s.start_at::text::timestamptz,s.end_at::text::timestamptz
             from unnest($2::text[],$3::text[]) as s(start_at,end_at)", "id";
        DELETED_REPLAN_OFFERS_2: "deleted",
            "delete from private.replan_offers where course_session_id=any($1::text[]::uuid[])", "id";
        CREATED_REPLAN_OFFERS_2: "created",
            "insert into private.replan_offers(job_id,course_session_id,starts_at,ends_at) select id,$1::text::uuid,$2::text::timestamptz,$3::text::timestamptz from private.replan_jobs", "id";
        DELETED_LIFECYCLE_SLOTS: "deleted",
            "delete from private.lifecycle_slots where job_id=$1::text::uuid and id=$2::text::uuid", "id";
        CREATED_LIFECYCLE_SLOTS: "created",
            "insert into private.lifecycle_slots(job_id,course_session_id,starts_at,ends_at) values($1::text::uuid,$2::text::uuid,$3::text::timestamptz,$4::text::timestamptz)", "id";
        CREATED_LIFECYCLE_SLOTS_2: "created",
            "insert into private.lifecycle_slots(job_id,course_session_id,starts_at,ends_at)
 select $2::text::uuid,s.id,t.starts_at,t.ends_at from private.lifecycle_slots t join private.lifecycle_course_slots s on s.course_run_id=$3::text::uuid and s.starts_at=t.starts_at and s.ends_at=t.ends_at
 where t.job_id=$1::text::uuid", "id";
        DELETED_LIFECYCLE_SLOTS_2: "deleted",
            "delete from private.lifecycle_slots where job_id=$1::text::uuid and id=any($2::text[]::uuid[])", "id";
        CREATED_LIFECYCLE_SLOTS_3: "created",
            "insert into private.lifecycle_slots(job_id,starts_at,ends_at) select $1::text::uuid,a,b from unnest($2::text[]::timestamptz[],$3::text[]::timestamptz[]) as slots(a,b)", "id";
    }
    ("public", "jobs", "id", "all") {
        CREATED_ACADEMY_STAFF_POSITION: "created",
            "insert into private.academy_staff_position(id,course_run_id,title,customer_name,delivery_type,
        location,time_zone,status,capacity,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by)
        select $1::text::uuid,id,title,company_name,delivery_type,venue,time_zone,
            'filled',1,0,'EUR','fixed_total',0,'Academy course allocation',false,actor_id
        from private.academy_staff_target", "id";
        CREATED_CREATE_JOB_JOBS: "created",
            "insert into private.create_job_jobs(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,claim_deadline,created_by,capacity,capacity_basis,company_internal)
 values($1::text::uuid,$2,$3,$4,$5,$6,$7,'draft',$8::text::numeric,$9,$10,$11::text::numeric,$12,$13,$14::text::timestamptz,auth.uid(),1,$15,$16) returning id::text", "id::uuid", "", "*";
        CREATED_LIFECYCLE_NEW_OFFER: "created",
            "insert into private.lifecycle_new_offer(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,capacity,capacity_basis,company_internal)
 select $2::text::uuid,$3,description,customer_name,delivery_type,location,time_zone,'draft',amount,currency,rate_unit,total_amount,terms,requires_contract,auth.uid(),1,capacity_basis,company_internal from private.lifecycle_offer where id=$1::text::uuid returning id::text", "id::uuid", "", "*";
        CREATED_SICK_NEW: "created",
            "insert into private.sick_new(id,course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,capacity,capacity_basis,amount,total_amount,currency,rate_unit,terms,requires_contract,created_by,urgent_reopened_at,company_internal)
 select $1::text::uuid,j.course_run_id,j.title,j.description,j.customer_name,j.delivery_type,j.location,j.time_zone,'published',1,'single_position',$2::text::numeric,$3::text::numeric,c.currency,c.rate_unit,c.terms,j.requires_contract,null,$4::text::timestamptz,j.company_internal from private.sick_source j cross join private.sick_claim c", "$1::text::uuid";
        CREATED_PLAN_CAT_RECORDS: "created",
            "insert into private.plan_cat_records(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,company_internal)
        values($1::text::uuid,$2,$3,$4,$5,$6,$7,'filled',0,'EUR','fixed_total',0,$8,false,auth.uid(),true) returning id::text,terms_version", "id::uuid", "", "*";
        CREATED_BLOCK_LOAD_JOBS: "created",
            "insert into private.block_load_jobs(course_run_id,title,description,customer_name,delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,terms,requires_contract,created_by) values($1::text::uuid,$2,'','Luminovia Management','online','Europe/Berlin','draft',0,0,'EUR','fixed_total','',true,auth.uid()) returning id::text", "id::uuid", "", "*";
        CREATED_IMPORT_JOBS: "created",
            "insert into private.import_jobs(course_run_id,title,description,customer_name,
            delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,company_internal,claim_deadline)
            values($1::text::uuid,$2,$3,$4,$5,$6,$7,'filled',0,'EUR','fixed_total',0,$8,false,auth.uid(),true,$9::text::timestamptz) returning id::text", "id::uuid", "", "*";
    }
    ("public", "knowledge_categories", "id", "all") {
        CREATED_KNOWLEDGE_WRITE_CATEGORIES: "created",
            "insert into private.knowledge_write_categories(slug,label_de,label_en,archived,kind) values($1,$2,$3,$4,$5) returning id::text", "id::uuid", "", "*";
    }
    ("public", "organisation_contacts", "id", "all") {
        CREATED_CLASS_WRITE_CONTACTS: "created",
            "insert into private.class_write_contacts(organisation_id,name,email,phone) values($1::text::uuid,$2,$3,$4) returning id::text", "id::uuid", "", "*";
        CREATED_CATALOGUE_ORG_CONTACTS: "created",
            "insert into private.catalogue_org_contacts(organisation_id,name,position,email,phone,notes,archived_at) values($1::text::uuid,$2,$3,$4,$5,$6,$7::text::timestamptz) returning id::text", "id::uuid", "", "*";
    }
    ("public", "organisation_private_details", "organisation_id", "all") {
        CREATED_CATALOGUE_ORG_NOTES: "created",
            "insert into private.catalogue_org_notes(organisation_id,private_notes) values($1::text::uuid,$2)", "organisation_id";
        CREATED_ORGANISATION_CREATE_DETAILS: "created",
            "insert into private.organisation_create_details(organisation_id,private_notes) values($1::text::uuid,'')", "organisation_id";
    }
    ("public", "organisations", "id", "all") {
        CREATED_ACADEMY_CREATE_ORGANISATION: "created",
            "insert into private.academy_create_organisation(name,time_zone) values($1,$2)
         returning id::text,name,time_zone", "id::uuid", "", "*";
        CREATED_CATALOGUE_ORG_COMPANY: "created",
            "insert into private.catalogue_org_company(id,name,country,time_zone,industry,city,tags,archived_at) values($1::text::uuid,$2,$3,$4,$5,$6,$7,$8::text::timestamptz)", "id";
        CREATED_CREATE_JOB_COMPANIES: "created",
            "insert into private.create_job_companies(name,time_zone) values($1,$2) returning id::text", "id::uuid", "", "*";
        CREATED_ORGANISATION_CREATE_ORG: "created",
            "insert into private.organisation_create_org(id,name,country,time_zone,industry,city,tags,archived_at)
        values($1::text::uuid,$2,null,'Europe/Berlin','','','{}'::text[],null)", "$1::text::uuid";
    }
    ("public", "topics", "id", "all") {
        CREATED_KNOWLEDGE_WRITE_TOPICS: "created",
            "insert into private.knowledge_write_topics(id,label_de,label_en,kind,parent_id,aliases,description_de,description_en)
 values($8::text::uuid,$1,$2,$3,$4::text::uuid,$5,$6,$7) returning id::text", "id::uuid", "", "*";
    }
    ("public", "user_roles", "user_id", "all") {
        CREATED_ACADEMY_MANAGE_MANAGEMENT_ROLE: "created",
            "insert into private.academy_manage_management_role(user_id,role) values($1::text::uuid,'management')", "user_id";
        DELETED_ACADEMY_MANAGE_MANAGEMENT_ROLE: "deleted",
            "delete from private.academy_manage_management_role where user_id=$1::text::uuid", "user_id";
        CREATED_ACADEMY_ROLE_ASSIGNMENT: "created",
            "insert into private.academy_role_assignment(user_id,role)
        select id,role from private.academy_role_target on conflict do nothing", "user_id";
        DELETED_ACADEMY_ROLE_ASSIGNMENT: "deleted",
            "delete from private.academy_role_assignment", "user_id";
    }
    ("public", "wiki_pages", "id", "all") {
        CREATED_WIKI_AUTHOR_CREATE: "created",
            "insert into private.wiki_author_create(id,owner_id,current_version) values($1::text::uuid,auth.uid(),1)", "$1::text::uuid";
    }
}
