use crate::commands::{Commands, member, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let exam_editors = member("id", "exam_editors", "id");
    let exam_organisations = member("organisation_id", "exam_editors", "organisation_id");
    let operational = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_identity"))
            .and_where(Expr::col("operational"))
            .take(),
    );
    c.install_built(
        "exam_lock_",
        operational,
        &[
            (
                "installation",
                "singleton,edition",
                "private.installation_identity",
                Expr::col("singleton"),
                "select,update(singleton)",
            ),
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
            ("course", "id", "public.course_runs", exam_editors.clone(), "select,update(id)"),
            (
                "company",
                "id",
                "public.organisations",
                member("id", "exam_editors", "organisation_id").and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                exam_organisations.clone()
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "membership",
                "organisation_id",
                "public.client_organisation_memberships",
                exam_organisations
                    .and(Expr::col("user_id").eq(uid()))
                    .and(Expr::col("removed_at").is_null()),
                "select,update(organisation_id)",
            ),
            (
                "settings",
                "run_id,required,version,updated_by,updated_at",
                "private.course_exam_settings",
                member("run_id", "exam_editors", "id"),
                "select,insert(run_id,required,version,updated_by,updated_at),update(required,version,updated_by,updated_at)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.exam_requirement_changed"))
                    .and(member("resource_id", "exam_editors", "id")),
                "insert",
            ),
        ],
    )?;

    let target = scalar_field("catalogue_actor", "target");
    let can_edit_courses = scalar_field("catalogue_actor", "courses");
    let no_jobs = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("public", "jobs"))
            .and_where(Expr::col("course_run_id").equals(("course_runs", "id")))
            .take(),
    )
    .not();
    let no_dependencies = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "catalogue_dependencies"))
            .take(),
    )
    .not();
    c.install_built(
        "catalogue_course_",
        can_edit_courses,
        &[
            (
                "templates",
                "id",
                "public.course_templates",
                Expr::col("id").eq(target.clone()),
                "select,update(id)",
            ),
            (
                "offers",
                "id,status,lifecycle_version",
                "public.jobs",
                Expr::col("course_run_id").eq(target.clone()),
                "select,update(id)",
            ),
            (
                "runs",
                "id,organisation_id,published,archived_at,venue",
                "public.course_runs",
                Expr::col("id").eq(target.clone()),
                "select,update(published,archived_at,venue)",
            ),
            (
                "move",
                "id,organisation_id",
                "public.course_runs",
                Expr::col("id")
                    .eq(target)
                    .and(Expr::col("archived_at").is_null())
                    .and(Expr::col("published").not())
                    .and(no_jobs)
                    .and(no_dependencies),
                "select,update(organisation_id)",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_course_writes_keep_editor_and_move_guards() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("reader_fixture"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for name in [
            "exam_lock_installation",
            "exam_lock_profile",
            "exam_lock_roles",
            "exam_lock_course",
            "exam_lock_company",
            "exam_lock_premium",
            "exam_lock_membership",
            "exam_lock_settings",
            "exam_lock_audit",
            "catalogue_course_templates",
            "catalogue_course_offers",
            "catalogue_course_runs",
            "catalogue_course_move",
        ] {
            assert!(sql.contains(name), "missing {name}");
        }
        assert!(sql.contains("catalogue_dependencies"));
        assert!(sql.contains(r#"NOT "published""#));
        assert!(sql.contains("course.exam_requirement_changed"));
        assert!(
            sql.contains("grant select,update(organisation_id) on private.catalogue_course_move")
        );
        assert!(
            sql.contains(r#""id" IN (SELECT "organisation_id" FROM "private"."exam_editors")"#)
        );
    }
}
