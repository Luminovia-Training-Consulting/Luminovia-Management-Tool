//! Single organisation/course/plan facts for internal operations. These views
//! do not give customers broader access to instructor or LMS records.
use super::{
    Projection,
    commands::{Commands, member, path, setting_uuid, uid},
};
use sea_query::{Expr, ExprTrait, Query};
#[path = "organisations/access.rs"]
mod access;
#[path = "organisations/retained.rs"]
mod retained;
fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}

#[path = "organisations/courses.rs"]
mod courses;
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("organisation_action_actor", access::actor()),
    built_view!("organisation_platform_read", access::platform()),
    built_view!("organisation_retained_company", retained::company()),
    built_view!("organisation_retained_courses", retained::courses()),
    built_view!("organisation_retained_facts", retained::facts()),
    built_view!("organisation_retained_resources", retained::resources()),
    built_view!("organisation_contact_plan", access::plan()),
    built_view!("organisation_contact_options", access::options()),
    built_view!("organisation_company_course", courses::course()),
    built_view!("organisation_course_jobs_v2", courses::jobs()),
    built_view!("organisation_course_claims", courses::claims()),
    built_view!("organisation_course_claim_times", courses::times()),
    built_view!("organisation_schedule_state", courses::state()),
    built_view!("organisation_offer_facts", courses::offers()),
    built_view!("organisation_confirmed_slots", courses::occupied()),
    built_view!("organisation_schedule_slots", courses::slots()),
];

fn gate(route: &'static str, permission: &'static str) -> Expr {
    path().eq(route).and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "organisation_action_actor"))
            .and_where(Expr::col(permission))
            .take(),
    ))
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let audit = |action: &'static str, scope: Expr| {
        Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").eq(action))
            .and(scope)
    };
    let target = |key| member(key, "organisation_action_actor", "target");
    let platform = [
        (
            "actor",
            "id",
            "public.profiles",
            Expr::col("id").eq(uid()).and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "roles",
            "role",
            "public.user_roles",
            Expr::col("user_id")
                .eq(uid())
                .and(Expr::col("role").is_in(["admin", "owner"])),
            "select,update(role)",
        ),
        (
            "flag",
            "enabled,version",
            "private.platform_lms_settings",
            Expr::col("singleton"),
            "select,update(enabled,version)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit(
                "platform.lms_changed",
                member(
                    "resource_id",
                    "organisation_action_actor",
                    "installation_id",
                ),
            ),
            "insert",
        ),
    ];
    c.install_built(
        "organisation_platform_write_",
        gate("/rpc/set_platform_lms_enabled", "admin"),
        &platform,
    )?;
    let create = [
        (
            "org",
            "id,name,country,time_zone,industry,city,tags,archived_at",
            "public.organisations",
            target("id"),
            "insert",
        ),
        (
            "details",
            "organisation_id,private_notes",
            "public.organisation_private_details",
            target("organisation_id"),
            "select,insert,update(private_notes)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit("organisation.saved", target("resource_id")),
            "insert",
        ),
        (
            "receipt",
            "actor_id,request_id,name_fingerprint,organisation_id",
            "private.account_organisation_creations",
            Expr::col("actor_id").eq(uid()).and(
                Expr::col("request_id").eq(setting_uuid("luminovia.organisation_create_request")),
            ),
            "select,insert",
        ),
    ];
    c.install_built(
        "organisation_create_",
        gate("/rpc/create_account_organisation", "companies"),
        &create,
    )?;
    let retained = "organisation_retained_company";
    c.install_built(
        "organisation_retained_",
        Expr::exists(Query::select().expr(1).from(("private", retained)).take()),
        &[(
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit(
                "company.premium_retained_data_viewed",
                member("resource_id", retained, "id"),
            ),
            "insert",
        )],
    )
}

#[test]
fn organisation_creation_keeps_target_and_receipt_scoped() {
    let mut out = Vec::new();
    commands(&mut Commands::new(&mut out, Some("scope_fixture"))).unwrap();
    let ddl = String::from_utf8(out).unwrap();
    let details = ddl
        .split_once("view private.organisation_create_details ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    for marker in [
        "public.organisation_private_details",
        "organisation_action_actor",
        "target",
        "/rpc/create_account_organisation",
        "companies",
    ] {
        assert!(details.contains(marker), "{details}");
    }
    assert!(ddl.contains("luminovia.organisation_create_request"));
}
