use super::{Commands, actor_check};
use crate::commands::{scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let actor_exists = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "catalogue_actor"))
            .take(),
    );
    c.install_built(
        "catalogue_lock_",
        actor_exists.clone(),
        &[
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(role)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").is_in([
                        "knowledge.category_saved",
                        "taxonomy.created",
                        "taxonomy.updated",
                        "taxonomy.archived",
                        "taxonomy.restored",
                        "training_block.module_qualification",
                        "account.api_token_issued",
                        "account.api_token_revoked",
                        "account.api_access_changed",
                        "account.roles_changed",
                        "company.participant_placement_saved",
                        "client.membership_added",
                        "user.activated",
                        "user.deactivated",
                        "assignment.takeover_exemption_changed",
                        "course.visibility.changed",
                        "catalogue.json.saved",
                        "qualification.expertise_selection_changed",
                        "account.profile_updated",
                        "organisation.saved",
                        "organisation.contact.saved",
                        "assignment.customer_visibility_changed",
                        "company.lms_activation",
                        "company.lms_delegation",
                        "company.premium.updated",
                        "company.premium.conflict",
                        "company.premium.unchanged",
                    ])),
                "insert",
            ),
            (
                "receipts",
                "actor_id,request_id,request_digest",
                "private.course_catalogue_json_receipts",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
        ],
    )?;

    let actor = |field| scalar_field("catalogue_actor", field);
    let company = Query::select()
        .column("id")
        .from(("private", "catalogue_org_company"))
        .take();
    let active_company = Query::select()
        .column("id")
        .from(("private", "catalogue_org_company"))
        .and_where(Expr::col("archived_at").is_null())
        .take();
    let staff_licence = Query::select()
        .column("id")
        .from(("private", "catalogue_licence"))
        .and_where(Expr::col("staff"))
        .take();
    c.install_built("catalogue_org_", actor("companies"), &[
        ("company", "id,name,country,time_zone,industry,city,tags,archived_at", "public.organisations", Expr::col("id").eq(actor("target")), "select,insert,update(name,country,time_zone,industry,city,tags,archived_at)"),
        ("contacts", "id,organisation_id,name,position,email,phone,notes,archived_at", "public.organisation_contacts", Expr::col("organisation_id").in_subquery(company.clone()), "select,insert,update(name,position,email,phone,notes,archived_at)"),
        ("notes", "organisation_id,private_notes", "public.organisation_private_details", Expr::col("organisation_id").in_subquery(company), "select,insert,update(private_notes)"),
        ("policy", "organisation_id,mode,lead_hours,revision", "private.organisation_assignment_customer_policies", actor("jobs").and(Expr::col("organisation_id").in_subquery(active_company)), "select,insert,update(mode,lead_hours,revision)"),
        ("history", "actor_id,request_id,organisation_id,requested_enabled,expected_version,result", "private.company_premium_commands", Expr::col("actor_id").eq(uid()).and(actor_check(Expr::col("admin").or(Expr::col("management")))), "select,insert"),
        ("events", "actor_id,organisation_id,request_id,previous_enabled,requested_enabled,previous_version,expected_version,result", "private.company_premium_audit", Expr::col("actor_id").eq(uid()).and(Expr::col("organisation_id").in_subquery(staff_licence)), "insert"),
    ])?;

    let licence = Query::select()
        .column("id")
        .from(("private", "catalogue_licence"))
        .take();
    let staff_licence = Query::select()
        .column("id")
        .from(("private", "catalogue_licence"))
        .and_where(Expr::col("staff"))
        .take();
    c.install_built("catalogue_lms_", actor_exists, &[
        ("platform", "enabled", "private.platform_lms_settings", Expr::col("enabled"), "select,update(enabled)"),
        ("company", "id", "public.organisations", Expr::col("id").in_subquery(licence.clone()), "select,update(id)"),
        ("membership", "organisation_id", "public.client_organisation_memberships", Expr::col("user_id").eq(uid()).and(Expr::col("removed_at").is_null()).and(Expr::col("organisation_id").eq(actor("target"))), "select,update(organisation_id)"),
        ("settings", "organisation_id,enabled,activation,self_service,version,updated_by,updated_at,webhook_access_epoch", "private.company_premium_settings", Expr::col("organisation_id").in_subquery(licence), "select,insert(organisation_id),update(activation,version,updated_by,updated_at,webhook_access_epoch)"),
        ("entitled", "organisation_id,enabled,version,self_service,updated_by,updated_at,webhook_access_epoch", "private.company_premium_settings", Expr::col("organisation_id").in_subquery(staff_licence), "select,update(enabled,self_service,version,updated_by,updated_at,webhook_access_epoch)"),
    ])?;
    Ok(())
}
