//! Authorization for the direct API's fixed operation set. The account and
//! install facts come from the same transaction as the subsequent command.
use super::{ReadError, period::stamp};
use sqlx::{PgConnection, Row};

mod dao;
pub(super) use dao::sign_in;

pub(super) async fn authorize(
    db: &mut PgConnection,
    id: &str,
    path: &str,
    all: bool,
) -> Result<(), ReadError> {
    let denied = ReadError::Denied;
    if (super::branding::public_read(path) || super::pwa::public_read(path)) && !all {
        super::portal::authorize(db, id, path, all).await?;
        return Ok(());
    }
    if super::portal::bootstrap(path) {
        return super::portal::authorize(db, id, path, all)
            .await?
            .then_some(())
            .ok_or(denied);
    }
    if !all && path == "/rpc/academy_support_access" {
        if dao::support(db, id).await? {
            return Ok(());
        }
        super::portal::authorize(db, id, path, all).await?;
        return Err(denied);
    }
    // A row already proves password and authenticator clearance. Only a
    // missing identity needs a second read to expose the precise challenge.
    let Some(r) = dao::identity(db, id).await? else {
        super::portal::authorize(db, id, path, all).await?;
        return Err(denied);
    };
    let academy_delivery = matches!(
        path,
        "/rpc/delivery_preferences" | "/rpc/save_delivery_preferences"
    ) && r.try_get::<&str, _>("edition")? != "internal";
    let own_name = matches!(
        path,
        "/rpc/session_directory"
            | "/rpc/save_profile_display_name"
            | "/rpc/ui_preferences"
            | "/rpc/save_ui_preferences"
    ) && !all
        && (r.try_get::<bool, _>("guest")? || r.try_get::<bool, _>("participant")?);
    let learner = (academy_delivery
        || matches!(
            path,
            "/rpc/learning_portfolio_evidence_upload_status"
                | "/rpc/reserve_course_assignment_submission"
                | "/rpc/reserve_course_exam_submission"
                | "/rpc/reserve_course_submission"
                | "/rpc/course_submission_status"
                | "/rpc/course_submission_access"
                | "/rpc/reserve_academy_course_chat_file"
                | "/rpc/course_chat_upload_status"
                | "/rpc/reserve_course_chat_document"
                | "/rpc/reserve_learning_portfolio_evidence"
                | "/rpc/prepare_lti_launch"
                | "/rpc/prepare_lti_placement"
                | "/rpc/consume_lti_launch"
                | "/rpc/course_document_access"
                | "/rpc/course_chat_attachment_access"
                | "/rpc/learning_portfolio_evidence_access"
                | "/rpc/export_chat_history"
                | "/rpc/export_chat_archive"
                | "/rpc/import_chat_archive"
                | "/rpc/delete_chat_archive"
                | "/rpc/list_chat_archives"
                | "/rpc/read_chat_archive"
                | "/rpc/course_chat_rooms"
                | "/rpc/course_chat_messages"
                | "/rpc/send_course_chat_attachment"
                | "/rpc/send_course_chat_message"
                | "/rpc/unified_search"
                | "/rpc/course_h5p_download"
                | "/rpc/course_scorm_download"
                | "/rpc/course_peer_feedback_attachment"
                | "/rpc/academy_learning_action"
                | "/rpc/person_rating"
                | "/rpc/save_person_rating"
                | "/rpc/my_course_workspaces"
                | "/rpc/course_workspace"
                | "/rpc/course_workspace_action"
                | "/rpc/course_workspace_navigation"
                | "/rpc/academy_personal_settings"
                | "/rpc/academy_save_display_name"
                | "/rpc/academy_save_appearance"
                | "/rpc/course_lti_tools"
                | "/rpc/course_text_exam"
                | "/rpc/course_text_exam_action"
                | "/rpc/save_course_quiz_draft"
                | "/rpc/start_course_quiz_pool"
                | "/rpc/submit_course_exam"
                | "/rpc/course_questions"
                | "/rpc/course_withdrawal_window"
                | "/rpc/cancel_own_course_enrolment"
                | "/rpc/course_operation_destinations"
                | "/rpc/course_welcome_content"
                | "/rpc/course_exam_state"
                | "/rpc/published_course_exam_results"
                | "/rpc/course_assignments"
                | "/rpc/course_assignment_action"
                | "/rpc/course_submissions"
                | "/rpc/withdraw_course_submission"
                | "/rpc/course_peer_feedback"
                | "/rpc/course_peer_feedback_action"
                | "/rpc/course_gradebook"
                | "/rpc/course_gradebook_history"
                | "/rpc/course_gradebook_export"
                | "/rpc/course_weighted_gradebook"
                | "/rpc/course_completion_status"
                | "/rpc/course_content_studio"
                | "/rpc/course_curriculum_catalogue"
                | "/rpc/course_h5p_packages"
                | "/rpc/course_h5p_action"
                | "/rpc/course_scorm_packages"
                | "/rpc/course_scorm_action"
                | "/rpc/read_course_scorm_runtime"
                | "/rpc/save_course_scorm_runtime"
                | "/rpc/learning_portfolio"
                | "/rpc/course_competencies"
                | "/rpc/start_learning_program_course"
                | "/rpc/learning_portfolio_command"
                | "/rpc/search_course_materials"
                | "/rpc/academy_timetable"
                | "/rpc/academy_course_draft_options"
                | "/rpc/academy_administration"
                | "/rpc/academy_lecturer_block_organisations"
                | "/rpc/accept_company_participant_invitation"
                | "/rpc/learning_programs"
                | "/rpc/learning_program_grade_report"
                | "/rpc/my_company_participant_invitations"
                | "/rpc/calendar_course_runs"
                | "/rpc/notification_inbox"
                | "/rpc/mark_notifications"
                | "/rpc/training_delivery_view"
                | "/rpc/course_class_options"
                | "/rpc/reviewable_courses"
                | "/rpc/submit_course_review"
                | "/rpc/delete_course_review"
                | "/rpc/course_evaluations"
                | "/rpc/course_evaluation_comments"
                | "/rpc/save_course_evaluation"
        ))
        && !all
        && r.try_get::<bool, _>("participant")?;
    let guest_profile = !all
        && matches!(path, "/rpc/account_me" | "/rpc/save_account_profile")
        && r.try_get::<bool, _>("guest")?;
    if !(guest_profile || own_name || learner || r.try_get::<bool, _>("operational")?)
        || (all && !r.try_get::<bool, _>("finance")?)
    {
        return Err(denied);
    }
    let at = jiff::Timestamp::now();
    check_edition(&r, path, at)?;
    if !r.try_get::<bool, _>("jobs")?
        && r.try_get::<bool, _>("teacher")?
        && matches!(
            path,
            "/rpc/my_favourites"
                | "/rpc/set_favourite"
                | "/rpc/job_lifecycle"
                | "/rpc/course_attendance_summary"
                | "/rpc/chat_directory_filters"
                | "/rpc/course_readiness"
                | "/rpc/course_start_planning"
                | "/rpc/teaching_day"
                | "/rpc/set_course_meeting_link"
                | "/rpc/set_course_company_platform"
                | "/rpc/search_course_materials"
                | "/rpc/my_course_workspaces"
                | "/rpc/course_workspace"
                | "/rpc/course_workspace_navigation"
                | "/rpc/course_workspace_action"
                | "/rpc/unified_search"
                | "/rpc/job_briefing"
                | "/rpc/job_detail"
                | "/rpc/job_substitutions"
                | "/rpc/job_offers"
                | "/rpc/recommended_jobs"
                | "/rpc/course_library"
                | "/rpc/organisation_directory"
                | "/rpc/assignment_case_rows"
                | "/rpc/assignment_confirmation"
                | "/rpc/job_dashboard"
                | "/rpc/job_discovery"
                | "/rpc/assignment_calendar_metadata"
                | "/rpc/personal_calendar_window"
                | "/rpc/calendar_course_runs"
                | "/rpc/finance_earnings_snapshot"
                | "/rpc/finance_statement"
                | "/rpc/accounting_invoices"
                | "/rpc/accounting_invoice_search"
                | "/rpc/create_accounting_export"
                | "/rpc/accounting_export"
                | "/rpc/finance_earnings_export"
                | "/rpc/learning_analytics_report"
                | "/rpc/learning_analytics_access"
                | "/rpc/training_delivery_view"
                | "/rpc/course_class_options"
                | "/rpc/course_card_readiness"
                | "/rpc/course_evaluations"
                | "/rpc/course_evaluation_comments"
                | "/rpc/save_course_evaluation"
                | "/rpc/course_readiness_overview"
                | "/rpc/dashboard_next_course_preparation"
                | "/rpc/training_control_center"
        )
    {
        disclose(db, at).await?;
    }
    Ok(())
}
fn check_edition(
    r: &sqlx::postgres::PgRow,
    path: &str,
    at: jiff::Timestamp,
) -> Result<(), ReadError> {
    let denied = ReadError::Denied;
    if r.try_get::<&str, _>("edition")? == "internal" {
        return if super::capabilities::requires_lms(path)
            && r.try_get::<Option<bool>, _>("enabled")? != Some(true)
        {
            Err(denied)
        } else {
            Ok(())
        };
    }
    // Academy editions have a narrow allowlist. Grace permits reporting
    // reads only, never venue or delivery access on these POST routes.
    if super::capabilities::requires_full_licence(path) {
        let modules = r
            .try_get::<Option<&str>, _>("modules")?
            .map(serde_json::from_str::<serde_json::Value>)
            .transpose()
            .map_err(|_| ReadError::Denied)?;
        if !modules
            .as_ref()
            .is_some_and(super::capabilities::full_licence)
        {
            return Err(denied);
        }
    }
    let grace_allowed = match path {
        "/rpc/course_library"
        | "/rpc/organisation_directory"
        | "/rpc/session_directory"
        | "/rpc/document_index"
        | "/rpc/file_delivery_metadata"
        | "/rpc/course_submission_access"
        | "/rpc/course_document_access"
        | "/rpc/course_chat_attachment_access"
        | "/rpc/learning_portfolio_evidence_access"
        | "/rpc/course_chat_rooms"
        | "/rpc/course_chat_messages"
        | "/rpc/course_chat_protection"
        | "/rpc/course_h5p_download"
        | "/rpc/course_scorm_download"
        | "/rpc/course_peer_feedback_attachment"
        | "/rpc/course_series_for_run"
        | "/rpc/admin_audit_events"
        | "/rpc/export_admin_audit_events"
        | "/rpc/get_mail_configuration"
        | "/rpc/mail_delivery_failures"
        | "/rpc/course_instructor_rating_overview"
        | "/rpc/my_course_workspaces"
        | "/rpc/course_workspace"
        | "/rpc/course_workspace_entitlement"
        | "/rpc/academy_personal_settings"
        | "/rpc/course_lti_tools"
        | "/rpc/course_lti_ags_grades"
        | "/rpc/course_xapi_statements"
        | "/rpc/course_xapi_delivery_monitor"
        | "/rpc/course_question_bank"
        | "/rpc/course_text_exam"
        | "/rpc/course_enrolments"
        | "/rpc/course_welcome_content"
        | "/rpc/course_withdrawal_window"
        | "/rpc/course_timeline"
        | "/rpc/course_exam_state"
        | "/rpc/published_course_exam_results"
        | "/rpc/course_assignments"
        | "/rpc/course_submissions"
        | "/rpc/course_peer_feedback"
        | "/rpc/course_gradebook"
        | "/rpc/course_gradebook_history"
        | "/rpc/course_gradebook_export"
        | "/rpc/course_weighted_gradebook"
        | "/rpc/course_text_exam_grade_export"
        | "/rpc/academy_licence_receipt"
        | "/rpc/course_completion_policy"
        | "/rpc/course_completion_status"
        | "/rpc/course_content_studio"
        | "/rpc/course_curriculum_catalogue"
        | "/rpc/course_h5p_packages"
        | "/rpc/course_scorm_packages"
        | "/rpc/read_course_scorm_runtime"
        | "/rpc/academy_course_participation_report"
        | "/rpc/learning_portfolio"
        | "/rpc/course_competencies"
        | "/rpc/search_course_materials"
        | "/rpc/course_material_metadata_history"
        | "/rpc/course_material_usage"
        | "/rpc/course_material_reuse_targets"
        | "/rpc/course_session_register"
        | "/rpc/course_attendance_summary"
        | "/rpc/academy_administration"
        | "/rpc/academy_member_roles"
        | "/rpc/academy_course_archive_runs"
        | "/rpc/academy_course_publication"
        | "/rpc/academy_lecturer_block_organisations"
        | "/rpc/academy_timetable"
        | "/rpc/learning_programs"
        | "/rpc/learning_program_class_progress"
        | "/rpc/learning_program_grade_report"
        | "/rpc/learning_program_cohort_grades"
        | "/rpc/delivery_preferences"
        | "/rpc/notification_inbox"
        | "/rpc/learning_analytics_report"
        | "/rpc/learning_analytics_access"
        | "/rpc/company_lecturer_blocks"
        | "/rpc/course_evaluations"
        | "/rpc/course_class_options"
        | "/rpc/course_evaluation_comments"
        | "/rpc/authenticator_settings_available" => true,
        "/rpc/learning_portfolio_evidence_upload_status"
        | "/rpc/retry_course_mail_delivery"
        | "/rpc/reserve_course_assignment_submission"
        | "/rpc/reserve_course_exam_submission"
        | "/rpc/reserve_course_submission"
        | "/rpc/course_submission_status"
        | "/rpc/reserve_course_h5p_package"
        | "/rpc/reserve_course_scorm_package"
        | "/rpc/course_h5p_upload_status"
        | "/rpc/course_scorm_upload_status"
        | "/rpc/reserve_academy_course_material"
        | "/rpc/reserve_academy_student_exam_pdf"
        | "/rpc/reserve_academy_answer_key_pdf"
        | "/rpc/reserve_academy_attendance_pdf"
        | "/rpc/reserve_academy_course_chat_file"
        | "/rpc/academy_course_material_status"
        | "/rpc/academy_attendance_upload_status"
        | "/rpc/course_chat_upload_status"
        | "/rpc/check_academy_logo_write"
        | "/rpc/check_academy_pwa_icon_write"
        | "/rpc/reserve_learning_portfolio_evidence"
        | "/rpc/reserve_academy_account"
        | "/rpc/academy_reserve_invitation_delivery_retry"
        | "/rpc/prepare_lti_launch"
        | "/rpc/prepare_lti_placement"
        | "/rpc/consume_lti_launch"
        | "/rpc/lti_begin_dynamic_registration"
        | "/rpc/queue_mail_connection_test"
        | "/rpc/save_academy_public_brand_links"
        | "/rpc/save_academy_public_branding"
        | "/rpc/set_course_chat_protection"
        | "/rpc/send_course_chat_attachment"
        | "/rpc/send_course_chat_message"
        | "/rpc/course_h5p_question_import"
        | "/rpc/course_h5p_collection_import"
        | "/rpc/report_course_xapi_delivery"
        | "/rpc/academy_create_course_draft"
        | "/rpc/academy_learning_action"
        | "/rpc/plan_course_series"
        | "/rpc/revise_course_series"
        | "/rpc/clear_administration_activity"
        | "/rpc/attach_course_session_evidence"
        | "/rpc/academy_save_display_name"
        | "/rpc/academy_save_appearance"
        | "/rpc/clear_academy_public_logo"
        | "/rpc/clear_academy_pwa_icon"
        | "/rpc/save_academy_white_label"
        | "/rpc/academy_student_exam_pdf_options"
        | "/rpc/save_course_lti_tool"
        | "/rpc/configure_course_lti_advantage"
        | "/rpc/configure_course_lti_ags"
        | "/rpc/configure_course_lti_deep_link"
        | "/rpc/lti_deep_link_review"
        | "/rpc/company_integration_keys"
        | "/rpc/issue_company_integration_key"
        | "/rpc/issue_scoped_company_integration_key"
        | "/rpc/revoke_company_integration_key"
        | "/rpc/company_course_webhook_list"
        | "/rpc/academy_subscribe_course_webhook"
        | "/rpc/academy_revoke_course_webhook"
        | "/rpc/course_question_bank_action"
        | "/rpc/course_text_exam_action"
        | "/rpc/save_course_quiz_draft"
        | "/rpc/start_course_quiz_pool"
        | "/rpc/submit_course_exam"
        | "/rpc/course_enrolment_candidates"
        | "/rpc/manage_course_enrolment"
        | "/rpc/import_table_row"
        | "/rpc/cancel_own_course_enrolment"
        | "/rpc/publish_course_welcome_content"
        | "/rpc/set_course_exam_extra_time"
        | "/rpc/save_course_exam_schedule"
        | "/rpc/save_course_exam_grades"
        | "/rpc/import_course_exam_grades"
        | "/rpc/remove_course_exam_pdf"
        | "/rpc/share_course_exam_pdf"
        | "/rpc/course_assignment_action"
        | "/rpc/course_peer_feedback_action"
        | "/rpc/set_course_submissions"
        | "/rpc/withdraw_course_submission"
        | "/rpc/academy_set_member_role"
        | "/rpc/course_weighted_gradebook_command"
        | "/rpc/academy_set_member_active"
        | "/rpc/academy_ensure_course_chat"
        | "/rpc/course_completion_policy_action"
        | "/rpc/course_content_action"
        | "/rpc/course_h5p_action"
        | "/rpc/course_scorm_action"
        | "/rpc/save_course_scorm_runtime"
        | "/rpc/academy_publish_course"
        | "/rpc/academy_set_course_capacity"
        | "/rpc/academy_save_draft_schedule"
        | "/rpc/academy_assign_course_instructor"
        | "/rpc/academy_release_course_instructor"
        | "/rpc/enrol_learning_program"
        | "/rpc/start_learning_program_course"
        | "/rpc/learning_portfolio_command"
        | "/rpc/course_competency_action"
        | "/rpc/set_course_meeting_link"
        | "/rpc/set_course_material_metadata"
        | "/rpc/reuse_course_material"
        | "/rpc/academy_course_material_action"
        | "/rpc/save_course_session_attendance"
        | "/rpc/import_course_session_attendance"
        | "/rpc/academy_set_management"
        | "/rpc/academy_create_organisation"
        | "/rpc/academy_course_draft_options"
        | "/rpc/academy_draft_schedule"
        | "/rpc/academy_course_instructor_candidates"
        | "/rpc/set_company_participant_class"
        | "/rpc/save_learning_program"
        | "/rpc/configure_learning_program_curriculum"
        | "/rpc/set_learning_program_prerequisite"
        | "/rpc/set_learning_program_path_exception"
        | "/rpc/save_delivery_preferences"
        | "/rpc/course_series_classes"
        | "/rpc/set_course_class"
        | "/rpc/course_creator_drafts"
        | "/rpc/course_creator_draft_action"
        | "/rpc/archive_course_runs"
        | "/rpc/mark_notifications"
        | "/rpc/training_delivery_view"
        | "/rpc/training_venue_directory"
        | "/rpc/save_training_delivery"
        | "/rpc/set_course_exam_required"
        | "/rpc/save_training_venue"
        | "/rpc/set_company_lecturer_block"
        | "/rpc/save_course_evaluation" => false,
        _ => return Err(denied),
    };
    let release = r.try_get::<Option<&str>, _>("licensed_release")?;
    if release.is_none() || release != r.try_get::<Option<&str>, _>("installed_release")? {
        return Err(denied);
    }
    let bound = |key: &str| {
        stamp(
            r.try_get::<Option<&str>, _>(key)?
                .ok_or(ReadError::Denied)?,
        )
    };
    if at < bound("starts_at")?
        || (at >= bound("expires_at")? && (!grace_allowed || at >= bound("grace_until")?))
    {
        return Err(denied);
    }
    Ok(())
}

// Only confirmed, unblocked claims of this actor reach the repository. Scope
// delayed disclosures to this transaction, never to the physical connection.
async fn disclose(db: &mut PgConnection, observed: jiff::Timestamp) -> Result<(), ReadError> {
    let now = observed.as_microsecond();
    let mut ids = Vec::<String>::new();
    let mut scheduled = Vec::<(String, i32)>::new();
    dao::visit_release_inputs(db, |row| {
        let mode = row
            .try_get::<Option<&str>, _>(3)?
            .filter(|m| *m != "inherit");
        let effective = match mode {
            Some(m) => m,
            None => row.try_get::<&str, _>(1)?,
        };
        match effective {
            "on_confirmation" => ids.push(row.try_get::<String, _>(0)?),
            "scheduled" => {
                let hours = mode
                    .and(row.try_get::<Option<i32>, _>(4)?)
                    .or(row.try_get::<Option<i32>, _>(2)?);
                if let Some(hours) = hours {
                    scheduled.push((row.try_get::<String, _>(0)?, hours));
                }
            }
            _ => {}
        }
        Ok(())
    })
    .await?;
    if !scheduled.is_empty() {
        let scheduled_refs: Vec<&str> = scheduled.iter().map(|(id, _)| id.as_str()).collect();
        let starts =
            super::period::earliest(db, super::amendments::REVEAL_STARTS, scheduled_refs).await?;
        ids.reserve(scheduled.len());
        for (id, hours) in scheduled {
            if let Some(&start) = starts.get(id.as_str())
                && reveal_at(start, hours)?.as_microsecond() <= now
            {
                ids.push(id);
            }
        }
    }
    if !ids.is_empty() {
        let encoded = format_claim_array(&ids);
        local_context!(db, "released_claims" => encoded).await?;
    }
    Ok(())
}

fn format_claim_array(ids: &[String]) -> String {
    let mut out = String::with_capacity(2 + ids.len() * 37);
    out.push('{');
    for (idx, id) in ids.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(id);
    }
    out.push('}');
    out
}

enum Disclosure {
    Immediate,
    Scheduled(i32),
    Hidden,
}

fn disclosure(row: &sqlx::postgres::PgRow) -> Result<Disclosure, ReadError> {
    let mode = row
        .try_get::<Option<&str>, _>("mode")?
        .filter(|m| *m != "inherit");
    Ok(match mode.unwrap_or(row.try_get("default_mode")?) {
        "on_confirmation" => Disclosure::Immediate,
        "scheduled" => mode
            .and(row.try_get::<Option<i32>, _>("lead_hours")?)
            .or(row.try_get::<Option<i32>, _>("default_hours")?)
            .map_or(Disclosure::Hidden, Disclosure::Scheduled),
        _ => Disclosure::Hidden,
    })
}
fn reveal_at(start: jiff::Timestamp, hours: i32) -> Result<jiff::Timestamp, ReadError> {
    start
        .checked_sub(jiff::SignedDuration::from_hours(i64::from(hours)))
        .map_err(|_| ReadError::Invalid)
}
pub(super) async fn release_time(
    db: &mut PgConnection,
    row: &sqlx::postgres::PgRow,
) -> Result<Option<jiff::Timestamp>, ReadError> {
    match disclosure(row)? {
        Disclosure::Immediate => Ok(Some(jiff::Timestamp::MIN)),
        Disclosure::Hidden => Ok(None),
        Disclosure::Scheduled(hours) => {
            let id: &str = row.try_get("id")?;
            super::period::earliest(db, super::amendments::REVEAL_STARTS, vec![id])
                .await?
                .remove(id)
                .map(|start| reveal_at(start, hours))
                .transpose()
        }
    }
}

#[cfg(test)]
#[test]
fn format_claim_array_encodes_pg_uuid_array_literal() {
    assert_eq!(format_claim_array(&[]), "{}");
    assert_eq!(format_claim_array(&["a".to_owned()]), "{a}");
    assert_eq!(
        format_claim_array(&["a".to_owned(), "b".to_owned(), "c".to_owned()]),
        "{a,b,c}"
    );
}
