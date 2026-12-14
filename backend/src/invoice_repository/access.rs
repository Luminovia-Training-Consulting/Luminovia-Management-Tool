//! Authorization for the direct API's fixed operation set. The account and
//! install facts come from the same transaction as the subsequent command.
use super::{ReadError, period::stamp};
use sqlx::{PgConnection, Row};

const ACCESS:&str="select a.operational,a.participant,a.guest,i.edition,i.enabled,i.starts_at::text,i.expires_at::text,
    i.grace_until::text,i.licensed_release,i.installed_release,statement_timestamp()::text as observed,
    exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) as teacher,
    exists(select from private.reader_grants where permission='jobs.manage') as jobs,
    exists(select from private.reader_grants where permission='finance.manage') as finance
    from private.reader_identity a cross join private.reader_installation i
    where current_user='authenticated' and a.id=$1::text::uuid and a.id=auth.uid()
    and row_security_active('public.invoices'::regclass)
    and row_security_active('public.payment_records'::regclass)";

pub(super) async fn authorize(
    db: &mut PgConnection,
    id: &str,
    path: &str,
    all: bool,
) -> Result<(), ReadError> {
    let denied = ReadError::Denied;
    let r = sqlx::query(ACCESS)
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ReadError::Denied)?;
    let academy_delivery = matches!(
        path,
        "/rpc/delivery_preferences" | "/rpc/save_delivery_preferences"
    ) && r.try_get::<&str, _>("edition")? != "internal";
    let own_name = matches!(
        path,
        "/rpc/save_profile_display_name" | "/rpc/ui_preferences" | "/rpc/save_ui_preferences"
    ) && !all
        && (r.try_get::<bool, _>("guest")? || r.try_get::<bool, _>("participant")?);
    let learner = (academy_delivery
        || matches!(
            path,
            "/rpc/chat_personal_archives"
                | "/rpc/chat_pinned_rooms"
                | "/rpc/chat_group_settings"
                | "/rpc/chat_room_members"
                | "/rpc/chat_mention_candidates"
                | "/rpc/set_chat_pin"
                | "/rpc/move_chat_pin"
                | "/rpc/set_chat_personal_archive"
                | "/rpc/mark_chat_unread"
                | "/rpc/clear_chat_manual_unread"
                | "/rpc/mark_chat_read"
                | "/rpc/chat_contacts"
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
    if !(own_name || learner || r.try_get::<bool, _>("operational")?)
        || (all && !r.try_get::<bool, _>("finance")?)
    {
        return Err(denied);
    }
    check_edition(&r, path)?;
    if !r.try_get::<bool, _>("jobs")?
        && r.try_get::<bool, _>("teacher")?
        && matches!(
            path,
            "/rpc/job_lifecycle"
                | "/rpc/job_briefing"
                | "/rpc/job_detail"
                | "/rpc/job_substitutions"
                | "/rpc/job_offers"
                | "/rpc/recommended_jobs"
                | "/rpc/assignment_confirmation"
                | "/rpc/job_dashboard"
                | "/rpc/job_discovery"
                | "/rpc/assignment_calendar_metadata"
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
        disclose(db, r.try_get("observed")?).await?;
    }
    Ok(())
}
fn check_edition(r: &sqlx::postgres::PgRow, path: &str) -> Result<(), ReadError> {
    let denied = ReadError::Denied;
    if r.try_get::<&str, _>("edition")? == "internal" {
        return if matches!(
            path,
            "/rpc/course_closeout_followup" | "/rpc/learning_analytics_report"
        ) && r.try_get::<Option<bool>, _>("enabled")? != Some(true)
        {
            Err(denied)
        } else {
            Ok(())
        };
    }
    // Academy editions have a narrow allowlist. Grace permits reporting
    // reads only, never venue or delivery access on these POST routes.
    let grace_allowed = match path {
        "/rpc/my_company_participant_invitations"
        | "/rpc/company_participants"
        | "/rpc/company_participant_access"
        | "/rpc/company_employee_accounts"
        | "/rpc/delivery_preferences"
        | "/rpc/ui_preferences"
        | "/rpc/dashboard_preferences"
        | "/rpc/contact_visibility_preferences"
        | "/rpc/calendar_course_runs"
        | "/rpc/assignment_calendar_metadata"
        | "/rpc/notification_inbox"
        | "/rpc/learning_analytics_report"
        | "/rpc/learning_analytics_access"
        | "/rpc/company_lecturer_blocks"
        | "/rpc/course_evaluations"
        | "/rpc/course_class_options"
        | "/rpc/course_evaluation_comments" => true,
        "/rpc/save_delivery_preferences"
        | "/rpc/course_series_classes"
        | "/rpc/set_course_class"
        | "/rpc/course_creator_drafts"
        | "/rpc/course_creator_draft_action"
        | "/rpc/course_template_planning_budget"
        | "/rpc/duplicate_course_template"
        | "/rpc/archive_course_runs"
        | "/rpc/set_course_visibility"
        | "/rpc/save_ui_preferences"
        | "/rpc/save_dashboard_preferences"
        | "/rpc/save_contact_visibility_preferences"
        | "/rpc/save_profile_display_name"
        | "/rpc/profile_avatar"
        | "/rpc/set_profile_avatar"
        | "/rpc/profile_topic_preferences"
        | "/rpc/save_profile_topic_preferences"
        | "/rpc/authenticator_settings_available"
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
    let at = bound("observed")?;
    if at < bound("starts_at")?
        || (at >= bound("expires_at")? && (!grace_allowed || at >= bound("grace_until")?))
    {
        return Err(denied);
    }
    Ok(())
}

// Only confirmed, unblocked claims of this actor reach the repository. Scope
// delayed disclosures to this transaction, never to the physical connection.
async fn disclose(db: &mut PgConnection, observed: &str) -> Result<(), ReadError> {
    let now = stamp(observed)?.as_microsecond();
    let rows=super::period::bounded(sqlx::query("select id::text,starts_at::text,default_mode,default_hours,mode,lead_hours from private.reader_release_inputs limit $1")
        .bind(super::MAX_PAYMENTS as i64+1).fetch_all(&mut *db).await?)?;
    let mut ids = Vec::new();
    for row in &rows {
        let allowed = release_time(row)?.is_some_and(|at| at.as_microsecond() <= now);
        if allowed {
            ids.push(row.try_get::<&str, _>("id")?);
        }
    }
    sqlx::query("select set_config('luminovia.released_claims',$1,true)")
        .bind(format!("{{{}}}", ids.join(",")))
        .execute(db)
        .await?;
    Ok(())
}

pub(super) fn release_time(
    row: &sqlx::postgres::PgRow,
) -> Result<Option<jiff::Timestamp>, ReadError> {
    let mode = row
        .try_get::<Option<&str>, _>("mode")?
        .filter(|m| *m != "inherit");
    match mode.unwrap_or(row.try_get("default_mode")?) {
        "on_confirmation" => Ok(Some(jiff::Timestamp::MIN)),
        "scheduled" => {
            let hours = mode
                .and(row.try_get::<Option<i32>, _>("lead_hours")?)
                .or(row.try_get::<Option<i32>, _>("default_hours")?);
            row.try_get::<Option<&str>, _>("starts_at")?
                .zip(hours)
                .map(|(time, h)| {
                    stamp(time)?
                        .checked_sub(jiff::SignedDuration::from_hours(i64::from(h)))
                        .map_err(|_| ReadError::Invalid)
                })
                .transpose()
        }
        _ => Ok(None),
    }
}
