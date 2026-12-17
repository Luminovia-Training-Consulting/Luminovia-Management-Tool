use crate::commands::{Commands, member, path, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let active = super::active_actor();
    let manager = scalar_field("calendar_actor", "manager");
    let internal_manager = Expr::from(
        Query::select()
            .expr(Expr::col("internal").and(Expr::col("manager")))
            .from(("private", "calendar_actor"))
            .take(),
    );
    let company = member("organisation_id", "calendar_company", "id");
    c.install_built(
        "calendar_",
        active.clone().and(path().is_in([
            "/rpc/plan_course_series",
            "/rpc/revise_course_series",
            "/rpc/copy_training_course",
        ])),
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
                "role,user_id",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
            (
                "membership",
                "organisation_id,user_id",
                "public.client_organisation_memberships",
                Expr::col("user_id").eq(uid()).and(Expr::col("removed_at").is_null())
                    .and(super::text_pin(Expr::col("organisation_id"), "luminovia.series_org")),
                "select,update(user_id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("archived_at")
                    .is_null()
                    .and(super::text_pin(Expr::col("id"), "luminovia.series_org"))
                    .and(manager.clone().or(member("id", "dashboard_memberships", "organisation_id"))),
                "select,update(id)",
            ),
            (
                "templates",
                "id,owner_organisation_id,exam_required,archived_at,building_block_id,building_block_source_id",
                "public.course_templates",
                manager.clone().or(member("owner_organisation_id", "calendar_company", "id")),
                "select,update(id)",
            ),
            (
                "lock_runs",
                "id,template_id",
                "public.course_runs",
                member("id", "calendar_runs", "id"),
                "select,update(id)",
            ),
            (
                "log",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id").eq(uid())
                    .and(super::text_pin(Expr::col("resource_id"), "luminovia.series_target"))
                    .and(Expr::col("action").is_in([
                        "course.run.saved", "course.class.changed", "course.series.pattern_changed",
                        "course.template.duplicated", "course.run.duplicated",
                    ])),
                "insert",
            ),
            (
                "slots",
                "id,course_run_id,starts_at,ends_at",
                "public.course_sessions",
                super::text_pin(Expr::col("course_run_id"), "luminovia.series_target").and(
                    Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("public", "course_runs"), "r")
                            .and_where(Expr::col(("r", "id")).equals(("course_sessions", "course_run_id")))
                            .and_where(Expr::col(("r", "published")).not())
                            .and_where(Expr::col(("r", "archived_at")).is_null())
                            .and_where(member("id", "calendar_runs", "id"))
                            .take(),
                    ),
                ),
                "select,insert(course_run_id,starts_at,ends_at),delete",
            ),
        ],
    )?;
    c.install_built(
        "calendar_",
        active.clone().and(path().is_in([
            "/rpc/plan_course_series",
            "/rpc/copy_training_course",
        ])),
        &[
            (
                "new_run",
                "id,template_id,organisation_id,time_zone,delivery_type,venue,published,creation_origin,teaching_language",
                "public.course_runs",
                Expr::col("published").not()
                    .and(member("organisation_id", "calendar_company", "id").or(Expr::col("organisation_id").is_null().and(manager.clone())))
                    .and(Expr::col("creation_origin").eq("company").or(manager.clone())),
                "select,insert(template_id,organisation_id,time_zone,delivery_type,venue,published,creation_origin,teaching_language)",
            ),
            (
                "workspace",
                "run_id,contact_id,version",
                "private.course_workspace_settings",
                super::text_pin(Expr::col("run_id"), "luminovia.series_target")
                    .and(internal_manager.clone()),
                "insert",
            ),
            (
                "delivery",
                "course_run_id,defaults,overrides_enabled",
                "private.training_course_delivery",
                super::text_pin(Expr::col("course_run_id"), "luminovia.series_target")
                    .and(internal_manager.clone()),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "calendar_",
        active.and(path().eq("/rpc/plan_course_series")),
        &[
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                Expr::col("enabled"),
                "select,update(enabled)",
            ),
            (
                "classes",
                "id",
                "private.course_classes",
                company.clone(),
                "select,update(id)",
            ),
            (
                "presets",
                "id,revision,archived_at,config",
                "private.training_operational_presets",
                member("organisation_id", "calendar_company", "id").and(internal_manager),
                "select,update(id)",
            ),
            (
                "contacts",
                "id",
                "public.organisation_contacts",
                Expr::col("archived_at").is_null().and(member(
                    "organisation_id",
                    "calendar_company",
                    "id",
                )),
                "select,update(id)",
            ),
            (
                "assignment",
                "course_id,organisation_id,class_id,version",
                "private.course_class_assignments",
                super::text_pin(Expr::col("course_id"), "luminovia.series_target")
                    .and(member("class_id", "calendar_classes", "id"))
                    .and(member("organisation_id", "calendar_company", "id")),
                "insert",
            ),
            (
                "exam",
                "run_id,required,updated_by",
                "private.course_exam_settings",
                super::text_pin(Expr::col("run_id"), "luminovia.series_target")
                    .and(Expr::col("updated_by").eq(uid())),
                "insert",
            ),
            (
                "requests",
                "actor_id,request_id,request_digest,run_ids,organisation_id,time_zone,patterns",
                "private.course_series_requests",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planning_writes_keep_route_actor_row_pins_and_grants() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("reader_fixture"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for path in [
            "/rpc/plan_course_series",
            "/rpc/revise_course_series",
            "/rpc/copy_training_course",
        ] {
            assert!(sql.contains(path));
        }
        for fragment in [
            "luminovia.series_org",
            "luminovia.series_target",
            "calendar_actor",
            "calendar_company",
            "calendar_runs",
            "insert(course_run_id,starts_at,ends_at),delete",
            "grant select,update(user_id) on private.calendar_membership",
            "grant insert on private.calendar_exam",
            "grant insert on private.calendar_log",
            "grant select,insert on private.calendar_requests",
        ] {
            assert!(sql.contains(fragment), "missing {fragment}");
        }
    }
}
