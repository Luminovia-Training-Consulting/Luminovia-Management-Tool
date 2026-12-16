//! Fixed writes to scoped private views. Preserve optimistic checks in the
//! mutation itself. Callers own the transaction and inspect affected rows.
use super::builder::{statement, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{
    Error, PgConnection,
    postgres::{PgQueryResult, PgRow},
};

macro_rules! changes {
    ($($name:ident($($param:ident:$ty:ty),*) -> $ret:ty, $fetch:ident, $q:expr;)+) => {
        $(pub(super) async fn $name(db:&mut PgConnection,$($param:$ty),*)->Result<$ret,Error>{
            let (sql,args)=statement($q);
            sqlx::query_with(sql,args).$fetch(db).await
        })+
    }
}

changes! {
    update_lifecycle_notices(user_id: &str, resource_id: &str, created_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "lifecycle_notices"))
            .value("read_at", Expr::Constant(Option::<String>::None.into()))
            .value("created_at", Expr::val(created_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("user_id").eq(uuid(user_id)))
            .and_where(Expr::col("kind").eq(Expr::Constant("job_reopened".into())))
            .and_where(Expr::col("resource_id").eq(uuid(resource_id)));

    update_handover_write_blocks(job_id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "handover_write_blocks"))
            .value("authorized_publication", Expr::Constant(true.into()))
            .and_where(Expr::col("job_id").eq(uuid(job_id)))
            .and_where(Expr::col("authorized_publication").not());

    update_learning_worker_document(status: &str, expected_status: String) -> PgQueryResult, execute,
        Query::update().table(("private", "learning_worker_document"))
            .value("status", Expr::val(status.to_owned()))
            .and_where(Expr::col("status").eq(Expr::val(expected_status)));

    update_pwa_publish_logo(version: i32, png: &[u8], scanner: String, expected_version: i32) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "pwa_publish_logo"))
            .value("version", Expr::val(version))
            .value("png", Expr::val(png.to_vec()))
            .value("scanner", Expr::val(scanner))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)))
            .returning_col("version");

    update_pwa_publish_icons(version: i32, icon_192: Vec<u8>, icon_512: Vec<u8>, maskable_512: Vec<u8>, scanners: Vec<String>, expected_version: i32) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "pwa_publish_icons"))
            .value("version", Expr::val(version))
            .value("icon_192", Expr::val(icon_192))
            .value("icon_512", Expr::val(icon_512))
            .value("maskable_512", Expr::val(maskable_512))
            .value("scanners", Expr::val(scanners))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)))
            .returning_col("version");

    update_decision_write_items(decision: &str, decided_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "decision_write_items"))
            .value("decision", Expr::val(decision.to_owned()))
            .value("decided_by", Expr::from(Func::cust("auth.uid")))
            .value("decided_at", Expr::val(decided_at).cast_as("text").cast_as("timestamptz"));

    update_decision_write_rejections(rejection_released_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "decision_write_rejections"))
            .value("rejection_released_at", Expr::val(rejection_released_at).cast_as("text").cast_as("timestamptz"))
            .value("rejection_released_by", Expr::from(Func::cust("auth.uid")))
            .and_where(Expr::col("rejection_released_at").is_null());

    update_chat_write_edit_row(body: String, edited_at: String, content_version: i32, expected_content_version: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "chat_write_edit_row"))
            .value("body", Expr::val(body))
            .value("edited_at", Expr::val(edited_at).cast_as("text").cast_as("timestamptz"))
            .value("content_version", Expr::val(content_version))
            .and_where(Expr::col("content_version").eq(Expr::val(expected_content_version)));

    update_chat_write_deleted_reactions(removed_at: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "chat_write_deleted_reactions"))
            .value("removed_at", Expr::val(removed_at.to_owned()).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("removed_at").is_null());

    update_profiles_write_welcome(step: String, status: String, version: i32, expected_version: i32, updated_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "profiles_write_welcome"))
            .value("step", Expr::val(step))
            .value("status", Expr::val(status))
            .value("version", Expr::val(version))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("user_id").eq(Expr::from(Func::cust("auth.uid"))))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)));

    update_deselect_proof(id: &str, withdrawn_at: &str) -> PgRow, fetch_one,
        Query::update().table(("private", "deselect_proof"))
            .value("withdrawn_at", Expr::val(withdrawn_at.to_owned()).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("withdrawn_at").is_null())
            .returning_col("id");

    update_account_write_topics(topics_visible: bool, topics_version: i32, expected_topics_version: i32, updated_at: &str) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "account_write_topics"))
            .value("topics_visible", Expr::val(topics_visible))
            .value("topics_version", Expr::val(topics_version))
            .value("updated_at", Expr::val(updated_at.to_owned()).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("user_id").eq(Expr::from(Func::cust("auth.uid"))))
            .and_where(Expr::col("topics_version").eq(Expr::val(expected_topics_version)))
            .returning_col("topics_version");

    update_account_write_avatar(document_version_id: &str, updated_at: &str) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "account_write_avatar"))
            .value("document_version_id", uuid(document_version_id))
            .value("updated_at", Expr::val(updated_at.to_owned()).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("user_id").eq(Expr::from(Func::cust("auth.uid"))))
            .returning_col("user_id");

    update_settings_ui(theme: &str, sidebar_collapsed: bool, version: i32, updated_at: String) -> PgRow, fetch_one,
        Query::update().table(("private", "settings_ui"))
            .value("theme", Expr::val(theme.to_owned()))
            .value("sidebar_collapsed", Expr::val(sidebar_collapsed))
            .value("version", Expr::val(version))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("user_id").eq(Expr::from(Func::cust("auth.uid"))))
            .returning_col("version");

    update_settings_widgets(widget_order: &[&str], hidden_widgets: &[&str], version: i32, updated_at: String, expected_version: i32) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "settings_widgets"))
            .value("widget_order", Expr::val(widget_order.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>()))
            .value("hidden_widgets", Expr::val(hidden_widgets.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>()))
            .value("version", Expr::val(version))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("user_id").eq(Expr::from(Func::cust("auth.uid"))))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)))
            .returning_col("version");

    update_settings_contacts(email_visible: bool, phone_visible: bool, version: i32, updated_at: String, expected_version: i32) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "settings_contacts"))
            .value("email_visible", Expr::val(email_visible))
            .value("phone_visible", Expr::val(phone_visible))
            .value("version", Expr::val(version))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("user_id").eq(Expr::from(Func::cust("auth.uid"))))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)))
            .returning_col("version");

    update_api_access_write_scopes(scopes: &[String], user_id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "api_access_write_scopes"))
            .value("scopes", Expr::val(scopes.to_vec()))
            .and_where(Expr::col("user_id").eq(uuid(user_id)));

    revoke_access_batch(revoked_at: String, ids: &[String]) -> PgQueryResult, execute,
        Query::update().table(("private", "api_access_write_revoke"))
            .value("revoked_at", Expr::val(revoked_at).cast_as("text").cast_as("timestamptz"))
            .and_where(uuid_set("id", ids));

    revoke_active_access(revoked_at: String, id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "api_access_write_revoke"))
            .value("revoked_at", Expr::val(revoked_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("revoked_at").is_null());

    update_catalogue_org_policy(mode: &str, lead_hours: i32, revision: i32, expected_revision: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "catalogue_org_policy"))
            .value("mode", Expr::val(mode.to_owned()))
            .value("lead_hours", Expr::val(lead_hours))
            .value("revision", Expr::val(revision))
            .and_where(Expr::col("revision").eq(Expr::val(expected_revision)));

    update_request_write_briefs(request_id: &str, content: &str, version: i32, expected_version: i32, updated_at: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "request_write_briefs"))
            .value("content", Expr::val(content.to_owned()).cast_as("text").cast_as("jsonb"))
            .value("version", Expr::val(version))
            .value("updated_at", Expr::val(updated_at.to_owned()).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("request_id").eq(uuid(request_id)))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)));

    restore_pdf_link(id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "timed_pdf_links"))
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("id").eq(uuid(id)));

    remove_pdf_link(id: &str, removed_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "timed_pdf_links"))
            .value("removed_at", Expr::val(removed_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("removed_at").is_null());

    delete_actor_plan(kind: &str, target_id: &str, id: &str) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "removal_plans"))
            .and_where(Expr::col("kind").eq(Expr::val(kind.to_owned())))
            .and_where(Expr::col("target_id").eq(uuid(target_id)))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("actor_id").eq(Expr::from(Func::cust("auth.uid"))));

    delete_target_plans(kind: &str, target_id: &str) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "removal_plans"))
            .and_where(Expr::col("kind").eq(Expr::val(kind.to_owned())))
            .and_where(Expr::col("target_id").eq(uuid(target_id)));

    update_handover_dispatch(expected_contact_id: &str, contact_id: Option<&str>) -> PgQueryResult, execute,
        Query::update().table(("private", "handover_dispatch"))
            .value("contact_id", Expr::val(contact_id.map(str::to_owned)).cast_as("text").cast_as("uuid"))
            .and_where(Expr::col("contact_id").eq(uuid(expected_contact_id)));

    delete_removal_dependent_release(operation_id: &str) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "removal_dependent_release"))
            .and_where(Expr::col("operation_id").eq(uuid(operation_id)));

    update_identity_profile(id: &str, display_name: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "identity_profile"))
            .value("display_name", Expr::val(display_name.to_owned()))
            .and_where(Expr::col("id").eq(uuid(id)));

    update_identity_client(user_id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "identity_client"))
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("user_id").eq(uuid(user_id)));

    update_integration_cancel_hook(revoked_at: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "integration_cancel_hook"))
            .value("revoked_at", Expr::val(revoked_at.to_owned()).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("revoked_at").is_null());

    update_integration_academy_revoke(revoked_at: String, version: i32, expected_version: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "integration_academy_revoke"))
            .value("revoked_at", Expr::val(revoked_at).cast_as("text").cast_as("timestamptz"))
            .value("version", Expr::val(version))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)));

    update_deletion_account_fence(id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "deletion_account_fence"))
            .value("active", Expr::Constant(false.into()))
            .and_where(Expr::col("id").eq(uuid(id)));

    set_enrolment_origins(room_id: &str, manual: bool, unknown: bool) -> PgQueryResult, execute,
        Query::update().table(("private", "enrol_write_origins"))
            .value("assignment", Expr::Constant(true.into()))
            .value("manual", Expr::val(manual))
            .value("unknown", Expr::val(unknown))
            .and_where(Expr::col("room_id").eq(uuid(room_id)));

    join_enrolment_room(room_id: &str, joined_at: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "enrol_write_members"))
            .value("joined_at", Expr::val(joined_at.to_owned()).cast_as("text").cast_as("timestamptz"))
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("room_id").eq(uuid(room_id)));

    leave_enrolment_room(room_id: &str, removed_at: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "enrol_write_members"))
            .value("removed_at", Expr::val(removed_at.to_owned()).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("room_id").eq(uuid(room_id)))
            .and_where(Expr::col("removed_at").is_null());

    release_enrolment_origin(room_id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "enrol_write_origins"))
            .value("assignment", Expr::Constant(false.into()))
            .and_where(Expr::col("room_id").eq(uuid(room_id)));

    delete_forum_self_subscription(thread_id: String) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "forum_self_subscription"))
            .and_where(Expr::col("thread_id").eq(Expr::val(thread_id).cast_as("text").cast_as("uuid")))
            .and_where(Expr::col("user_id").eq(Expr::from(Func::cust("auth.uid"))));

    update_integration_revoke_key(version: i32, expected_version: i32, revoked_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "integration_revoke_key"))
            .value("revoked_at", Expr::val(revoked_at).cast_as("text").cast_as("timestamptz"))
            .value("version", Expr::val(version))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)))
            .and_where(Expr::col("revoked_at").is_null());

    delete_favourite_write_remove(kind: String, resource_id: String) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "favourite_write_remove"))
            .and_where(Expr::col("kind").eq(Expr::val(kind)))
            .and_where(Expr::col("resource_id").eq(Expr::val(resource_id).cast_as("text").cast_as("uuid")));

    update_comment_edit_row(body: &str, version: i32, updated_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "comment_edit_row"))
            .value("body", Expr::val(body.to_owned()))
            .value("version", Expr::val(version))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"));

    update_comment_moderate_row(hidden: bool, moderation_reason: &str, version: i32, updated_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "comment_moderate_row"))
            .value("hidden", Expr::val(hidden))
            .value("moderation_reason", Expr::val(moderation_reason.to_owned()))
            .value("version", Expr::val(version))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"));

    delete_removal_permits(operation_id: &str, id: &str) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "removal_permits"))
            .and_where(Expr::col("operation_id").eq(uuid(operation_id)))
            .and_where(Expr::col("id").ne(uuid(id)));

    update_forum_moderate_report(status: &str, id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "forum_moderate_report"))
            .value("status", Expr::val(status.to_owned()))
            .value("handled_by", Expr::from(Func::cust("auth.uid")))
            .and_where(Expr::col("id").eq(uuid(id)));

    update_comment_teaching_write_preparation(exam_version: i32, prepared_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "comment_teaching_write_preparation"))
            .value("exam_version", Expr::val(exam_version))
            .value("prepared_at", Expr::val(prepared_at).cast_as("text").cast_as("timestamptz"));

    update_mail_retry_item(available_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "mail_retry_item"))
            .value("state", Expr::Constant("pending".into()))
            .value("attempts", Expr::Constant(0.into()))
            .value("available_at", Expr::val(available_at).cast_as("text").cast_as("timestamptz"))
            .value("lease_token", Expr::Constant(Option::<String>::None.into()))
            .value("lease_until", Expr::Constant(Option::<String>::None.into()))
            .value("last_outcome", Expr::Constant(Option::<String>::None.into()))
            .value("error_code", Expr::Constant(Option::<String>::None.into()))
            .value("finished_at", Expr::Constant(Option::<String>::None.into()))
            .value("academy_authorized_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("state").eq(Expr::Constant("failed".into())));

    update_billing_worker_document(id: &str, current_version_id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "billing_worker_document"))
            .value("status", Expr::Constant("clean".into()))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("current_version_id").eq(uuid(current_version_id)));

    refresh_notifications(last_refresh_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "personal_write_notifications"))
            .value("last_refresh_at", Expr::val(last_refresh_at).cast_as("text").cast_as("timestamptz"));

    update_planner_write_links(id: String, revoked_at: String, version: i32, expected_version: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "planner_write_links"))
            .value("revoked_at", Expr::val(revoked_at.clone()).cast_as("text").cast_as("timestamptz"))
            .value("updated_at", Expr::val(revoked_at).cast_as("text").cast_as("timestamptz"))
            .value("version", Expr::val(version))
            .and_where(Expr::col("id").eq(Expr::val(id).cast_as("text").cast_as("uuid")))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)));

    update_relay_email(academy_authorized_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "relay_email"))
            .value("academy_authorized_at", Expr::val(academy_authorized_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("academy_authorized_at").is_null());

    update_relay_reminder_email(user_ids: &[String], last_reminder_scan_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "relay_reminder_email"))
            .value("last_reminder_scan_at", Expr::val(last_reminder_scan_at).cast_as("text").cast_as("timestamptz"))
            .and_where(uuid_set("user_id", user_ids));

    set_delivery_channels(delivery_channels: String, delivery_channels_version: i32, expected_delivery_channels_version: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "personal_write_notifications"))
            .value("delivery_channels", Expr::val(delivery_channels).cast_as("text").cast_as("jsonb"))
            .value("delivery_channels_version", Expr::val(delivery_channels_version))
            .and_where(Expr::col("delivery_channels_version").eq(Expr::val(expected_delivery_channels_version)));

    update_channel_write_devices(id: String, updated_at: String, consent_generation: i64) -> PgQueryResult, execute,
        Query::update().table(("private", "channel_write_devices"))
            .value("active", Expr::Constant(false.into()))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"))
            .value("consent_generation", Expr::val(consent_generation))
            .and_where(Expr::col("id").eq(Expr::val(id).cast_as("text").cast_as("uuid")));

    delete_planner_write_events(id: &str, edit_version: i32) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "planner_write_events"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("edit_version").eq(Expr::val(edit_version)));

    update_branding_edit_name(version: i32, name: Option<&str>, short_name: Option<&str>, theme_color: Option<&str>, expected_version: i32) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "branding_edit_name"))
            .value("version", Expr::val(version))
            .value("name", Expr::val(name.map(str::to_owned)))
            .value("short_name", Expr::val(short_name.map(str::to_owned)))
            .value("theme_color", Expr::val(theme_color.map(str::to_owned)))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)))
            .returning_col("version");

    update_branding_edit_links(version: i32, support_url: Option<&str>, privacy_url: Option<&str>, legal_url: Option<&str>, terms_url: Option<&str>, expected_version: i32) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "branding_edit_links"))
            .value("version", Expr::val(version))
            .value("support_url", Expr::val(support_url.map(str::to_owned)))
            .value("privacy_url", Expr::val(privacy_url.map(str::to_owned)))
            .value("legal_url", Expr::val(legal_url.map(str::to_owned)))
            .value("terms_url", Expr::val(terms_url.map(str::to_owned)))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)))
            .returning_col("version");

    update_relay_test(status: &str, error_code: Option<&str>, finished_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "relay_test"))
            .value("status", Expr::val(status.to_owned()))
            .value("error_code", Expr::val(error_code.map(str::to_owned)))
            .value("finished_at", Expr::val(finished_at).cast_as("text").cast_as("timestamptz"));

    delete_package_wiki_links(page_id: String, revision: i32, template_id: String) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "package_wiki_links"))
            .and_where(Expr::col("page_id").eq(Expr::val(page_id).cast_as("text").cast_as("uuid")))
            .and_where(Expr::col("revision").eq(Expr::val(revision)))
            .and_where(Expr::col("template_id").eq(Expr::val(template_id).cast_as("text").cast_as("uuid")));

    update_price_offer(job_id: &str, training_components: Option<String>, updated_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "price_offer"))
            .value("training_components", Expr::val(training_components).cast_as("text").cast_as("jsonb"))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("job_id").eq(uuid(job_id)));

    update_package_write_status(through: String, submitted: i32, retries: i32, failure: Option<String>, reported_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "package_write_status"))
            .value("through", Expr::val(through).cast_as("text").cast_as("timestamptz"))
            .value("reported_at", Expr::val(reported_at).cast_as("text").cast_as("timestamptz"))
            .value("submitted", Expr::val(submitted))
            .value("retries", Expr::val(retries))
            .value("failure", Expr::val(failure));

    delete_personal_write_availability(id: &str, version: i32) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "personal_write_availability"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("version").eq(Expr::val(version)));

    update_notice_write_items(read_at: Option<String>, ids: &[&str]) -> PgQueryResult, execute,
        Query::update().table(("private", "notice_write_items"))
            .value("read_at", Expr::val(read_at).cast_as("text").cast_as("timestamptz"))
            .and_where(uuid_set("id", ids));

    update_ws_lock_resource(category: &str, id: &str) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "ws_lock_resource"))
            .value("category", Expr::val(category.to_owned()))
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("id").eq(uuid(id)))
            .returning_col("id");

    delete_history_write_pin(message_id: &str) -> Option<PgRow>, fetch_optional,
        Query::delete().from_table(("private", "history_write_pin"))
            .and_where(Expr::col("message_id").eq(uuid(message_id)))
            .returning_col("message_id");

    update_history_write_message(id: &str, pin_generation: i64, expected_pin_generation: i64) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "history_write_message"))
            .value("pin_generation", Expr::val(pin_generation))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("pin_generation").eq(Expr::val(expected_pin_generation)))
            .returning_col("id");

    update_calendar_change(actor_id: String, request_id: String, patterns: String, expected_patterns: String) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "calendar_change"))
            .value("patterns", Expr::val(patterns).cast_as("text").cast_as("jsonb"))
            .and_where(Expr::col("actor_id").eq(Expr::val(actor_id).cast_as("text").cast_as("uuid")))
            .and_where(Expr::col("request_id").eq(Expr::val(request_id).cast_as("text").cast_as("uuid")))
            .and_where(Expr::col("patterns").eq(Expr::val(expected_patterns).cast_as("text").cast_as("jsonb")))
            .returning_col("request_id");

    update_discussion_change(enabled: bool, expected_version: i32, version: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "discussion_change"))
            .value("enabled", Expr::val(enabled))
            .value("version", Expr::val(version))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)));

    update_discussion_origin(manual: bool, assignment: bool) -> PgQueryResult, execute,
        Query::update().table(("private", "discussion_origin"))
            .value("manual", Expr::val(manual))
            .value("assignment", Expr::val(assignment))
            .value("unknown", Expr::Constant(false.into()));

    update_entry_worker_budget(window_start: String, attempts: i32, identifier_hash: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "entry_worker_budget"))
            .value("window_start", Expr::val(window_start).cast_as("text").cast_as("timestamptz"))
            .value("attempts", Expr::val(attempts))
            .and_where(Expr::col("identifier_hash").eq(Expr::val(identifier_hash.to_owned())));

    update_path_enrol_origins(room_id: &str, manual: bool, unknown: bool) -> PgQueryResult, execute,
        Query::update().table(("private", "path_enrol_origins"))
            .value("assignment", Expr::Constant(true.into()))
            .value("manual", Expr::val(manual))
            .value("unknown", Expr::val(unknown))
            .and_where(Expr::col("room_id").eq(uuid(room_id)));

    update_path_enrol_chat(joined_at: String, room_id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "path_enrol_chat"))
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .value("joined_at", Expr::val(joined_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("room_id").eq(uuid(room_id)));

    update_assess_text_review(exam_revision: i32, learner_id: &str, revision: i32, released_at: String) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "assess_text_review"))
            .value("released_at", Expr::val(released_at).cast_as("text").cast_as("timestamptz"))
            .value("released_by", Expr::from(Func::cust("auth.uid")))
            .and_where(Expr::col("exam_revision").eq(Expr::val(exam_revision)))
            .and_where(Expr::col("learner_id").eq(uuid(learner_id)))
            .and_where(Expr::col("revision").eq(Expr::val(revision)))
            .and_where(Expr::col("released_at").is_null())
            .returning_col("revision");

    delete_edit_topic(template_id: &str, topic_ids: &[&String]) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "edit_topic"))
            .and_where(Expr::col("template_id").eq(uuid(template_id)))
            .and_where(uuid_set("topic_id", topic_ids));

    delete_lw_assertions(expires_at: String) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "lw_assertions"))
            .and_where(Expr::col("expires_at").lte(Expr::val(expires_at).cast_as("text").cast_as("timestamptz")));

    update_path_skill_framework(id: &str, revision: i32, archived: bool) -> PgQueryResult, execute,
        Query::update().table(("private", "path_skill_framework"))
            .value("revision", Expr::val(revision))
            .value("archived", Expr::val(archived))
            .and_where(Expr::col("id").eq(uuid(id)));

    update_case_resolve(id: &str, resolved_at: String, resolution_note: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "case_resolve"))
            .value("status", Expr::Constant("resolved".into()))
            .value("resolved_by", Expr::from(Func::cust("auth.uid")))
            .value("resolved_at", Expr::val(resolved_at).cast_as("text").cast_as("timestamptz"))
            .value("resolution_note", Expr::val(resolution_note.to_owned()))
            .and_where(Expr::col("id").eq(uuid(id)));

    update_evaluation_own(id: &str, version: i32, deleted_at: String, expected_version: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "evaluation_own"))
            .value("comment", Expr::Constant("".into()))
            .value("version", Expr::val(version))
            .value("deleted_at", Expr::val(deleted_at.clone()).cast_as("text").cast_as("timestamptz"))
            .value("updated_at", Expr::val(deleted_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)));

    update_evaluation_moderate(id: &str, version: i32, hidden: bool, moderation_reason: &str, updated_at: String, expected_version: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "evaluation_moderate"))
            .value("version", Expr::val(version))
            .value("hidden", Expr::val(hidden))
            .value("moderation_reason", Expr::val(moderation_reason.to_owned()))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("version").eq(Expr::val(expected_version)));

    update_filing_outlines(version_id: &str, revision: i32, expected_revision: i32, updated_at: String) -> PgQueryResult, execute,
        Query::update().table(("private", "filing_outlines"))
            .value("version_id", uuid(version_id))
            .value("revision", Expr::val(revision))
            .value("updated_at", Expr::val(updated_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("revision").eq(Expr::val(expected_revision)));

    update_filing_resources(id: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "filing_resources"))
            .value("removed_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("id").eq(uuid(id)));

    update_commercial_status(id: &str, status: &str, revoked_at: Option<String>) -> PgQueryResult, execute,
        Query::update().table(("private", "commercial_status"))
            .value("status", Expr::val(status.to_owned()))
            .value("revoked_at", Expr::val(revoked_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("id").eq(uuid(id)));

    clear_unread_marker(room_id: &str, manual_unread_at: &str) -> PgQueryResult, execute,
        Query::update().table(("private", "messaging_write_markers"))
            .value("manual_unread_at", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("room_id").eq(uuid(room_id)))
            .and_where(Expr::col("manual_unread_at").lte(Expr::val(manual_unread_at.to_owned()).cast_as("text").cast_as("timestamptz")));

    set_unread_marker(room_id: String, manual_unread_at: String) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "messaging_write_markers"))
            .value("manual_unread_at", Expr::val(manual_unread_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("room_id").eq(Expr::val(room_id).cast_as("text").cast_as("uuid")))
            .returning_col("room_id");

    set_room_mute(room_id: &str, muted: bool) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "messaging_write_positions"))
            .value("muted", Expr::val(muted))
            .and_where(Expr::col("room_id").eq(uuid(room_id)))
            .returning_col("room_id");

    update_messaging_write_pins(room_id: String, pinned: bool, pinned_rank: Option<i64>) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "messaging_write_pins"))
            .value("pinned", Expr::val(pinned))
            .value("pinned_rank", Expr::val(pinned_rank))
            .and_where(Expr::col("room_id").eq(Expr::val(room_id).cast_as("text").cast_as("uuid")))
            .returning_col("room_id");

    delete_launch_consume_purge(registration_id: &str) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "launch_consume_purge"))
            .and_where(Expr::col("registration_id").eq(uuid(registration_id)));

    delete_launch_consume_hint(registration_id: &str) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "launch_consume_hint"))
            .and_where(Expr::col("registration_id").eq(uuid(registration_id)));

    delete_launch_prepare_remove(registration_id: &str) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "launch_prepare_remove"))
            .and_where(Expr::col("registration_id").eq(uuid(registration_id)));

    delete_launch_begin_remove(run_id: String) -> PgQueryResult, execute,
        Query::delete().from_table(("private", "launch_begin_remove"))
            .and_where(Expr::col("run_id").eq(Expr::val(run_id).cast_as("text").cast_as("uuid")));

    update_messaging_write_archives(room_id: String, personal_archived: bool) -> Option<PgRow>, fetch_optional,
        Query::update().table(("private", "messaging_write_archives"))
            .value("personal_archived", Expr::val(personal_archived))
            .and_where(Expr::col("room_id").eq(Expr::val(room_id).cast_as("text").cast_as("uuid")))
            .returning_col("room_id");

    update_messaging_write_reaction(message_id: &str, emoji: &str, removed_at: Option<&str>) -> PgQueryResult, execute,
        Query::update().table(("private", "messaging_write_reaction"))
            .value("removed_at", Expr::val(removed_at.map(str::to_owned)).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("message_id").eq(uuid(message_id)))
            .and_where(Expr::col("emoji").eq(Expr::val(emoji.to_owned())));

    update_organisation_platform_write_flag(enabled: bool, version: i32) -> PgQueryResult, execute,
        Query::update().table(("private", "organisation_platform_write_flag"))
            .value("enabled", Expr::val(enabled))
            .value("version", Expr::val(version));

    update_receipt_to_manager(resource_id: &str, kind: &str, created_at: String, user_ids: &[String]) -> PgQueryResult, execute,
        Query::update().table(("private", "receipt_to_manager"))
            .value("read_at", Expr::Constant(Option::<String>::None.into()))
            .value("created_at", Expr::val(created_at).cast_as("text").cast_as("timestamptz"))
            .and_where(Expr::col("resource_id").eq(uuid(resource_id)))
            .and_where(Expr::col("kind").eq(Expr::val(kind.to_owned())))
            .and_where(uuid_set("user_id", user_ids));
}
