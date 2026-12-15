// These statements only journal rows returned by their own INSERT. The
// caller cannot supply created_at. Rust applies the 30-day window on read
// and purge (oversight::audit), including records from older producers.
// Registry of accepted audit writes. The source views retain the route,
// resource, field and actor checks of the corresponding command. Returning
// the generated keys internally preserves the audit ID and creation time.
// Only setup field names may leave details. Other payloads stay private.
// Deletion receipts belong to separate logins and keep their own hook.
// Only the branding command supplies reviewed field names. All other
// writers omit changed_fields, even if their private payload has a fields key.
macro_rules! journal_fields {
    (ACADEMY_BRAND_MUTATE_AUDIT) => {
        "$5::text[]"
    };
    ($other:ident) => {
        "null::text[]"
    };
}

macro_rules! audits {
    ($($view:literal => { $($key:ident => $tail:literal,)+ })+) => {
        $($(
            pub const $key: &str = concat!(
                "with recorded as (insert into private.journal_", $view, $tail,
                " returning id,actor_id,action,resource_id,created_at),
 receipt as (insert into private.journal_event(id,actor_id,action,resource_id,created_at,changed_fields)
 select id,actor_id,action,resource_id,created_at,", journal_fields!($key), "
 from recorded where action in(select action from private.journal_actions)
 on conflict do nothing)
 select 1 from recorded"
            );
        )+)+
        pub const AUDITS: &[(&str, &str)] = &[$($(($view, $key),)+)+];
    };
}

audits! {
    "staff_clock_audit" => {
        STAFF_CLOCK_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)",
    }
    "academy_activation_audit" => {
        ACADEMY_ACTIVATION_AUDIT => "(actor_id,action,resource_id,details) values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    }
    "academy_brand_mutate_audit" => {
        ACADEMY_BRAND_MUTATE_AUDIT => "(actor_id,action,resource_id,details) values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    }
    "academy_chat_open_audit" => {
        ACADEMY_CHAT_OPEN_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.chat.opened',$1::text::uuid,$2::text::jsonb)",
    }
    "academy_course_lock_audit" => {
        ACADEMY_COURSE_LOCK_AUDIT => "(actor_id,action,resource_id,details) values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    }
    "academy_create_audit" => {
        ACADEMY_CREATE_AUDIT => "(actor_id,action,resource_id,details) values($1::text::uuid,'academy.organisation.created',$2::text::uuid,'{}'::jsonb)",
    }
    "academy_customer_mutate_audit" => {
        ACADEMY_CUSTOMER_MUTATE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'academy.white_label.changed',$1::text::uuid,'{}'::jsonb)",
    }
    "academy_manage_audit" => {
        ACADEMY_MANAGE_AUDIT => "(actor_id,action,resource_id,details) values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    }
    "academy_role_audit" => {
        ACADEMY_ROLE_AUDIT => "(actor_id,action,resource_id,details) values($1::text::uuid,'academy.account.role_changed',$2::text::uuid,$3::text::jsonb)",
    }
    "academy_staff_audit" => {
        ACADEMY_STAFF_AUDIT => "(actor_id,action,resource_id,details) select actor_id,$1,claim_id,$2::text::jsonb from private.academy_staff_target",
    }
    "access_file_audit" => {
        ACCESS_FILE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "account_write_audit" => {
        ACCOUNT_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,auth.uid(),$2::text::jsonb)",
    }
    "allocate_audit" => {
        ALLOCATE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'assignment.manually_confirmed',$1::text::uuid,$2::text::jsonb)",
    }
    "appeal_write_audit" => {
        APPEAL_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'assignment.removal_appeal_reviewed',$1::text::uuid,$2::text::jsonb)",
    }
    "archive_write_audit" => {
        ARCHIVE_WRITE_AUDIT => "(actor_id,action,resource_id,details) select auth.uid(),'course.visibility.changed',v.key::uuid,v.details::jsonb from unnest($1::text[],$2::text[]) v(key,details)",
    }
    "archives_write_audit" => {
        ARCHIVES_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,'{}'::jsonb)",
    }
    "assess_lock_audit" => {
        ASSESS_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
        ASSESS_LOCK_AUDIT_COURSE_QUESTION_BANK_SAVE => "(actor_id,action,resource_id,details) select auth.uid(),'course.question_bank.save',q.id,$2::text::jsonb from unnest($1::text[]::uuid[]) as q(id)",
    }
    "assist_lock_audit" => {
        ASSIST_LOCK_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)",
    }
    "att_lock_events" => {
        ATT_LOCK_EVENTS_COURSE_PREPARATION_SESSIONS_CONFIRMED => "(actor_id,action,resource_id) values(auth.uid(),'course.preparation.sessions_confirmed',$1::text::uuid)",
        ATT_LOCK_EVENTS => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "billing_audit" => {
        BILLING_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "billing_label_audit" => {
        BILLING_LABEL_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),'invoice.labels_changed',$1::text::uuid)",
    }
    "block_log_events" => {
        BLOCK_LOG_EVENTS => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "branding_edit_audit" => {
        BRANDING_EDIT_AUDIT => "(actor_id,action,details) values(auth.uid(),$1,$2::text::jsonb)",
    }
    "calendar_log" => {
        CALENDAR_LOG => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "case_audit" => {
        CASE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "catalogue_lock_audit" => {
        CATALOGUE_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "comment_add_audit" => {
        COMMENT_ADD_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),'comment.created',$1::text::uuid)",
    }
    "comment_edit_audit" => {
        COMMENT_EDIT_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),'comment.edited',$1::text::uuid)",
    }
    "comment_moderate_audit" => {
        COMMENT_MODERATE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "commercial_activity" => {
        COMMERCIAL_ACTIVITY => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "commission_audit" => {
        COMMISSION_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'job.commission_configured',$1::text::uuid,'{}'::jsonb)",
    }
    "consent_audit" => {
        CONSENT_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)",
    }
    "contract_audit" => {
        CONTRACT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'contract.executed_version_registered',$1::text::uuid,$2::text::jsonb)",
    }
    "correct_audit" => {
        CORRECT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "create_job_audit" => {
        CREATE_JOB_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "creator_copy_audit" => {
        CREATOR_COPY_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.template.duplicated',$1::text::uuid,$2::text::jsonb)",
    }
    "cw_lock_audit" => {
        CW_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
        CW_LOCK_AUDIT_BRIEF => "(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)",
    }
    "decision_write_audit" => {
        DECISION_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "discussion_audit" => {
        DISCUSSION_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "dispatch_write_audit" => {
        DISPATCH_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "duplicate_events" => {
        DUPLICATE_EVENTS => "(actor_id,action,resource_id,details) values(auth.uid(),'course.run.duplicated',$1::text::uuid,$2::text::jsonb)",
    }
    "edit_audit" => {
        EDIT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "enrol_write_audit" => {
        ENROL_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.enrolment.changed',$1::text::uuid,$2::text::jsonb)",
    }
    "evaluation_audit" => {
        EVALUATION_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "evidence_write_audit" => {
        EVIDENCE_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "exam_lock_audit" => {
        EXAM_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.exam_requirement_changed',$1::text::uuid,$2::text::jsonb)",
    }
    "expense_write_audit" => {
        EXPENSE_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "filing_audit" => {
        FILING_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "forum_log_events" => {
        FORUM_LOG_EVENTS_FORUM_REPORT_REVIEWED => "(actor_id,action,resource_id) values(auth.uid(),'forum.report_reviewed',$1::text::uuid)",
        FORUM_LOG_EVENTS => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "framework_audit" => {
        FRAMEWORK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'organisation.contract_reviewed',$1::text::uuid,$2::text::jsonb)",
    }
    "grading_write_audit" => {
        GRADING_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "handoff_close_events" => {
        HANDOFF_CLOSE_EVENTS => "(actor_id,action,resource_id,details) values(auth.uid(),'replacement.superseded_by_directed_handover',$1::text::uuid,$2::text::jsonb)",
    }
    "handoff_write_audit" => {
        HANDOFF_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "history_write_audit" => {
        HISTORY_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,'{}'::jsonb)",
    }
    "import_audit" => {
        IMPORT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "intake_write_audit" => {
        INTAKE_WRITE_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)",
    }
    "integration_lock_audit" => {
        INTEGRATION_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "invite_audit" => {
        INVITE_AUDIT_COMPANY_PARTICIPANT_INVITATION_RESERVED => "(actor_id,action,resource_id,details) values(auth.uid(),'company.participant_invitation_reserved',$1::text::uuid,$2::text::jsonb)",
        INVITE_AUDIT_INVITATION_RESERVED => "(actor_id,action,resource_id,details) values(auth.uid(),'invitation.reserved',$1::text::uuid,$2::text::jsonb)",
    }
    "lifecycle_events" => {
        LIFECYCLE_EVENTS => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "mail_retry_audit" => {
        MAIL_RETRY_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),'mail.course_delivery_requeued',$1::text::uuid)",
    }
    "market_write_audit" => {
        MARKET_WRITE_AUDIT_JOB_MATCHING_REQUIREMENTS_CHANGED => "(actor_id,action,resource_id,details) values(auth.uid(),'job.matching_requirements_changed',$1::text::uuid,$2::text::jsonb)",
        MARKET_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "material_edit_audit" => {
        MATERIAL_EDIT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "material_inspect_audit" => {
        MATERIAL_INSPECT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "material_publish_audit" => {
        MATERIAL_PUBLISH_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "material_restore_audit" => {
        MATERIAL_RESTORE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "materials_lock_audit" => {
        MATERIALS_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "messaging_write_retention_log" => {
        MESSAGING_WRITE_RETENTION_LOG => "(actor_id,action,resource_id,details) values(auth.uid(),'chat.retention.updated',$1::text::uuid,$2::text::jsonb)",
    }
    "messaging_write_settings_log" => {
        MESSAGING_WRITE_SETTINGS_LOG => "(actor_id,action,resource_id,details) values(auth.uid(),'chat.settings_updated',$1::text::uuid,$2::text::jsonb)",
    }
    "order_import_audit" => {
        ORDER_IMPORT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.json.company_imported',$1::text::uuid,$2::text::jsonb)",
    }
    "organisation_create_audit" => {
        ORGANISATION_CREATE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'organisation.saved',$1::text::uuid,'{\"created\":true}'::jsonb)",
    }
    "organisation_platform_write_audit" => {
        ORGANISATION_PLATFORM_WRITE_AUDIT => "(actor_id,action,resource_id,details) select id,'platform.lms_changed',installation_id,$1::text::jsonb from private.organisation_action_actor",
    }
    "organisation_retained_audit" => {
        ORGANISATION_RETAINED_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'company.premium_retained_data_viewed',$1::text::uuid,$2::text::jsonb)",
    }
    "participant_assign_audit" => {
        PARTICIPANT_ASSIGN_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.enrolment.changed',$1::text::uuid,$2::text::jsonb)",
    }
    "participant_change_audit" => {
        PARTICIPANT_CHANGE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "participant_class_audit" => {
        PARTICIPANT_CLASS_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'company.participant_class_changed',$1::text::uuid,$2::text::jsonb)",
    }
    "participant_edit_audit" => {
        PARTICIPANT_EDIT_AUDIT => "(actor_id,action,resource_id,details) values ($1::text::uuid,'company.participant_reference_changed',$2::text::uuid,$3::text::jsonb)",
    }
    "participant_profile_audit" => {
        PARTICIPANT_PROFILE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'account.profile_updated',$1::text::uuid,$2::text::jsonb)",
    }
    "path_enrol_audit" => {
        PATH_ENROL_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "path_skill_audit" => {
        PATH_SKILL_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'competency.framework_archive_changed',$1::text::uuid,$2::text::jsonb)",
    }
    "path_write_audit" => {
        PATH_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "personal_write_events" => {
        PERSONAL_WRITE_EVENTS => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "placement_audit" => {
        PLACEMENT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "placement_write_audit" => {
        PLACEMENT_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.class.changed',$1::text::uuid,$2::text::jsonb)",
    }
    "plan_cat_audit" => {
        PLAN_CAT_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.json.imported',$1::text::uuid,$2::text::jsonb)",
    }
    "plan_cat_files_audit" => {
        PLAN_CAT_FILES_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.resource_share',$1::text::uuid,$2::text::jsonb)",
    }
    "plan_cat_record_audit" => {
        PLAN_CAT_RECORD_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'course.json.staffing_recorded',$1::text::uuid,$2::text::jsonb)",
    }
    "planner_write_audit" => {
        PLANNER_WRITE_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)",
    }
    "price_audit" => {
        PRICE_AUDIT_COMPENSATION_POLICY_CHANGED => "(actor_id,action,details) values(auth.uid(),'compensation.policy_changed',$1::text::jsonb)",
        PRICE_AUDIT_FINANCE_INTERNAL_COURSE_PRICE_SAVED => "(actor_id,action,resource_id,details) select auth.uid(),'finance.internal_course_price_saved',id::uuid,'{}'::jsonb from unnest($1::text[]) as t(id)",
        PRICE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "profiles_write_audit" => {
        PROFILES_WRITE_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),'profile.details.saved',auth.uid())",
    }
    "progress_set_audit" => {
        PROGRESS_SET_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "proposal_audit" => {
        PROPOSAL_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "pwa_publish_audit" => {
        PWA_PUBLISH_AUDIT => "(actor_id,action,details) values($1::text::uuid,$2,$3::text::jsonb)",
    }
    "receivable_audit" => {
        RECEIVABLE_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)",
    }
    "register_write_audit" => {
        REGISTER_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'accounting.export_created',$1::text::uuid,$2::text::jsonb)",
    }
    "release_write_audit" => {
        RELEASE_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "request_write_audit" => {
        REQUEST_WRITE_AUDIT_CLIENT_REQUEST_SUBMITTED => "(actor_id,action,resource_id) values(auth.uid(),'client.request_submitted',$1::text::uuid)",
        REQUEST_WRITE_AUDIT_CLIENT_REQUEST_CANCELLED => "(actor_id,action,resource_id) values(auth.uid(),'client.request_cancelled',$1::text::uuid)",
        REQUEST_WRITE_AUDIT_CLIENT_REQUEST_PUBLISHED => "(actor_id,action,resource_id) values(auth.uid(),'client.request_published',$1::text::uuid)",
    }
    "reservation_contract_delegate_audit" => {
        RESERVATION_CONTRACT_DELEGATE_AUDIT => "(actor_id,action,resource_id,details) select auth.uid(),'document.contract_uploaded_on_behalf',document_id,$1::text::jsonb from private.reservation_scope where new_version is not null",
    }
    "reservation_write_audit" => {
        RESERVATION_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'document.quarantined',$1::text::uuid,$2::text::jsonb)",
    }
    "roster_audit" => {
        ROSTER_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "series_write_audit" => {
        SERIES_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "skill_write_audit" => {
        SKILL_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'qualification.attested',$1::text::uuid,$2::text::jsonb)",
    }
    "staff_accounts_audit" => {
        STAFF_ACCOUNTS_AUDIT => "(actor_id,resource_id,action,details) values(auth.uid(),$1::text::uuid,$2,$3::text::jsonb)",
    }
    "start_lock_audit" => {
        START_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "submission_write_audit" => {
        SUBMISSION_WRITE_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'invoice.submitted',$1::text::uuid,$2::text::jsonb)",
    }
    "swap_write_events" => {
        SWAP_WRITE_EVENTS => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "timed_lock_audit" => {
        TIMED_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
        TIMED_LOCK_AUDIT_BRIEF => "(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)",
    }
    "topics_write_log" => {
        TOPICS_WRITE_LOG => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
    "upload_review_audit" => {
        UPLOAD_REVIEW_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),'course_submissions.review_accessed',$1::text::uuid)",
    }
    "wiki_author_audit" => {
        WIKI_AUTHOR_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),'wiki.revision_saved',$1::text::uuid,$2::text::jsonb)",
    }
    "workflow_comment_audit" => {
        WORKFLOW_COMMENT_AUDIT => "(actor_id,action,resource_id) values(auth.uid(),'comment.withdrawn',$1::text::uuid)",
    }
    "ws_lock_audit" => {
        WS_LOCK_AUDIT => "(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    }
}
