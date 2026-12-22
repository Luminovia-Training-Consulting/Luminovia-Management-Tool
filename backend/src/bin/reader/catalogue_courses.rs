//! Catalogue snapshots. Read only the resource selected by the transaction.
//! Course dependencies are facts, not permission to read individual learners.
use super::{Projection, commands::Commands};
use crate::commands::path;
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

mod dependencies {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn run() -> Expr {
        Expr::col(("r", "id"))
    }

    fn relation(schema: &'static str, table: &'static str, field: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from((schema, table))
            .and_where(Expr::col(field).eq(run()))
            .take()
    }

    pub(super) fn catalogue_dependencies() -> SelectStatement {
        let attendance = Query::select()
            .expr(1)
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_attendance"),
                "a",
                Expr::col(("a", "session_id")).equals(("s", "id")),
            )
            .and_where(Expr::col(("s", "course_run_id")).eq(run()))
            .take();
        let programs = Query::select()
            .expr(1)
            .from(("private", "learning_program_courses"))
            .and_where(
                Expr::col("course_id")
                    .eq(run())
                    .or(Expr::col("curriculum_course_id").eq(run())),
            )
            .take();
        let rooms = relation("public", "chat_rooms", "course_run_id")
            .and_where(Expr::col("kind").eq("participant_course"))
            .take();
        let meeting = relation("private", "course_meeting_links", "course_run_id")
            .and_where(Expr::col("url").ne("").or(Expr::col("company_platform")))
            .take();
        let readiness = relation("private", "course_readiness_settings", "course_run_id")
            .and_where(
                Expr::col("instructions")
                    .ne("")
                    .or(Expr::col("meeting_url").ne(""))
                    .or(Expr::col("confirmed_at").is_not_null()),
            )
            .take();
        let mut dependencies =
            Expr::exists(relation("public", "course_enrolments", "course_run_id"))
                .or(Expr::exists(rooms))
                .or(Expr::exists(relation(
                    "public",
                    "course_reviews",
                    "course_run_id",
                )))
                .or(Expr::exists(attendance))
                .or(Expr::exists(relation(
                    "private",
                    "course_class_assignments",
                    "course_id",
                )))
                .or(Expr::exists(programs));
        for table in [
            "course_completion_records",
            "course_evaluations",
            "course_feedback",
            "course_submissions",
            "course_resources",
            "course_exam_documents",
            "course_timed_exams",
            "course_text_exam_versions",
            "course_assignments",
            "course_quizzes",
            "course_h5p_packages",
            "course_scorm_packages",
            "lti_course_registrations",
        ] {
            dependencies = dependencies.or(Expr::exists(relation("private", table, "run_id")));
        }
        for table in [
            "course_content_drafts",
            "course_content_revisions",
            "course_welcome_revisions",
            "training_course_delivery",
        ] {
            dependencies =
                dependencies.or(Expr::exists(relation("private", table, "course_run_id")));
        }
        Query::select()
            .column(("r", "id"))
            .from_as(("private", "catalogue_runs"), "r")
            .and_where(
                dependencies
                    .or(Expr::exists(meeting))
                    .or(Expr::exists(readiness)),
            )
            .take()
    }

    #[test]
    fn course_dependencies_include_both_program_edges_and_only_nonempty_settings() {
        let sql = catalogue_dependencies().to_string(sea_query::PostgresQueryBuilder);
        assert_eq!(sql.matches("EXISTS").count(), 25);
        for marker in [
            "curriculum_course_id",
            "participant_course",
            "company_platform",
            "confirmed_at",
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
    }
}
mod export {
    use crate::{
        commands::path,
        reader_scope::{grant, teaching_role},
    };
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }

    pub(super) fn library_export_runs() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "template_id"),
                ("r", "venue"),
                ("r", "delivery_type"),
                ("r", "time_zone"),
                ("r", "teaching_language"),
                ("e", "required"),
            ])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("private", "framework_companies"),
                "c",
                c("c", "listed").and(c("c", "id").equals(("r", "organisation_id"))),
            )
            .join_as(
                InnerJoin,
                ("private", "reader_customer_runs"),
                "v",
                c("v", "id").equals(("r", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "library_templates"),
                "t",
                c("t", "id").equals(("r", "template_id")).and(
                    c("t", "owner_organisation_id")
                        .is_null()
                        .or(c("t", "owner_organisation_id").equals(("r", "organisation_id"))),
                ),
            )
            .join_as(
                LeftJoin,
                ("private", "course_exam_settings"),
                "e",
                c("e", "run_id").equals(("r", "id")),
            )
            .and_where(grant("courses.manage").or(super::lms_company(c("r", "organisation_id"))))
            .take()
    }

    pub(super) fn library_export_sessions() -> SelectStatement {
        Query::select()
            .columns([("s", "course_run_id"), ("s", "starts_at"), ("s", "ends_at")])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                InnerJoin,
                ("private", "library_export_runs"),
                "r",
                c("r", "id").equals(("s", "course_run_id")),
            )
            .take()
    }

    pub(super) fn library_export_topics() -> SelectStatement {
        Query::select()
            .columns([
                ("x", "template_id"),
                ("t", "kind"),
                ("t", "label_de"),
                ("t", "label_en"),
            ])
            .from_as(("private", "library_topics"), "x")
            .join_as(
                InnerJoin,
                ("public", "topics"),
                "t",
                c("t", "id").equals(("x", "topic_id")),
            )
            .take()
    }

    pub(super) fn library_blocks() -> SelectStatement {
        let client = Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("client"))
            .take();
        let external = Query::select()
            .expr(1)
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").ne("internal"))
            .take();
        let delivery = Query::select()
            .expr(1)
            .from_as(("private", "delivery_scope"), "s")
            .and_where(c("s", "id").equals(("r", "id")))
            .and_where(c("s", "client").or(c("s", "teacher")))
            .take();
        let dispatch = Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("private", "dispatch_scope"),
                "d",
                c("d", "id").equals(("j", "id")).and(c("d", "visible")),
            )
            .and_where(c("j", "course_run_id").equals(("r", "id")))
            .and_where(teaching_role())
            .take();
        let visible_run = Query::select()
            .expr(1)
            .from_as(("public", "course_templates"), "t")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                c("r", "template_id").equals(("t", "id")),
            )
            .and_where(c("t", "building_block_id").equals(("b", "id")))
            .and_where(Expr::exists(delivery).or(Expr::exists(dispatch)))
            .take();
        Query::select()
            .columns([
                ("b", "id"),
                ("b", "code"),
                ("b", "duration_days"),
                ("b", "duration_hours"),
                ("b", "notes"),
            ])
            .from_as(("public", "building_blocks"), "b")
            .and_where(super::library_scope())
            .and_where(
                grant("courses.manage").or(Expr::exists(client)
                    .not()
                    .or(Expr::exists(external))
                    .and(Expr::exists(visible_run))),
            )
            .take()
    }

    pub(super) fn library_sources() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "building_block_id"),
                ("s", "file_name"),
                ("s", "sha256"),
                ("s", "page_count"),
                ("s", "content_pages"),
                ("s", "created_on"),
                ("s", "revision_on"),
                ("s", "is_primary"),
            ])
            .from_as(("public", "building_block_sources"), "s")
            .join_as(
                InnerJoin,
                ("private", "library_blocks"),
                "b",
                c("b", "id").equals(("s", "building_block_id")),
            )
            .take()
    }

    pub(super) fn library_linked_runs() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "template_id"),
                ("r", "created_at"),
                ("r", "time_zone"),
            ])
            .from_as(("public", "course_runs"), "r")
            .and_where(path().eq("/rpc/course_library"))
            .and_where(grant("courses.manage"))
            .take()
    }

    pub(super) fn library_linked_sessions() -> SelectStatement {
        Query::select()
            .columns([("s", "course_run_id"), ("s", "starts_at")])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                InnerJoin,
                ("private", "library_linked_runs"),
                "r",
                c("r", "id").equals(("s", "course_run_id")),
            )
            .take()
    }

    #[test]
    fn export_and_block_scope_remain_independent() {
        let export = library_export_runs().to_string(sea_query::PostgresQueryBuilder);
        assert!(export.contains("framework_companies") && export.contains("library_templates"));
        assert!(export.contains("reader_lms_clients") && export.contains(r#""c"."listed""#));
        let blocks = library_blocks().to_string(sea_query::PostgresQueryBuilder);
        for marker in [
            "reader_installation",
            "dispatch_scope",
            "delivery_scope",
            "/rpc/course_library",
        ] {
            assert!(blocks.contains(marker), "{blocks}");
        }
    }
}
#[path = "catalogue_courses/library.rs"]
mod library;
mod selected {
    //! Catalogue facts scoped to the currently selected course or template.
    use crate::commands::setting_uuid;
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    pub(super) fn catalogue_template() -> SelectStatement {
        let live = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_runs"), "r")
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "course_run_id")).equals(("r", "id")),
                )
                .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
                .take(),
        );
        Query::select()
            .columns([
                ("t", "id"),
                ("t", "title"),
                ("t", "description"),
                ("t", "syllabus"),
                ("t", "prerequisites"),
                ("t", "exam_required"),
                ("t", "archived_at"),
                ("t", "owner_organisation_id"),
                ("t", "building_block_id"),
                ("t", "building_block_source_id"),
                ("b", "amount"),
                ("b", "currency"),
                ("b", "rate_unit"),
            ])
            .expr_as(live, "live")
            .from_as(("public", "course_templates"), "t")
            .join_as(
                InnerJoin,
                ("private", "catalogue_actor"),
                "a",
                Expr::col(("a", "target"))
                    .equals(("t", "id"))
                    .and(Expr::col(("a", "courses"))),
            )
            .join_as(
                LeftJoin,
                ("private", "course_template_planning_budgets"),
                "b",
                Expr::col(("b", "template_id")).equals(("t", "id")),
            )
            .take()
    }

    pub(super) fn catalogue_subjects() -> SelectStatement {
        Query::select()
            .column(("s", "topic_id"))
            .from_as(("public", "course_template_topics"), "s")
            .join_as(
                InnerJoin,
                ("private", "catalogue_template"),
                "t",
                Expr::col(("t", "id")).equals(("s", "template_id")),
            )
            .take()
    }

    pub(super) fn catalogue_runs() -> SelectStatement {
        let exam_editor = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "evaluation_courses"), "c")
                .and_where(Expr::col(("c", "id")).equals(("r", "id")))
                .and_where(
                    Expr::col(("c", "manager"))
                        .or(Expr::col(("c", "teacher")))
                        .or(Expr::col(("c", "client"))),
                )
                .take(),
        );
        let available = Expr::col(("t", "archived_at")).is_null().and(
            Expr::col(("r", "organisation_id"))
                .is_null()
                .or(Expr::col(("o", "id"))
                    .is_not_null()
                    .and(Expr::col(("o", "archived_at")).is_null())),
        );
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "template_id"),
                ("r", "organisation_id"),
                ("r", "time_zone"),
                ("r", "delivery_type"),
                ("r", "venue"),
                ("r", "teaching_language"),
                ("r", "published"),
                ("r", "archived_at"),
                ("e", "required"),
                ("e", "version"),
            ])
            .expr_as(exam_editor, "exam_editor")
            .expr_as(available, "available")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("private", "catalogue_actor"),
                "a",
                Expr::col(("a", "target"))
                    .equals(("r", "id"))
                    .and(Expr::col(("a", "courses"))),
            )
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "course_exam_settings"),
                "e",
                Expr::col(("e", "run_id")).equals(("r", "id")),
            )
            .take()
    }

    pub(super) fn catalogue_offers() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("j", "status"), ("j", "lifecycle_version")])
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("private", "catalogue_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .take()
    }

    pub(super) fn catalogue_times() -> SelectStatement {
        Query::select()
            .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                InnerJoin,
                ("private", "catalogue_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }

    pub(super) fn exam_editors() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "organisation_id"),
                ("c", "edition"),
                ("c", "expires_at"),
            ])
            .from_as(("private", "evaluation_courses"), "c")
            .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.catalogue_id")))
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("c", "client"))),
            )
            .take()
    }

    #[test]
    fn catalogue_selected_views_keep_target_and_availability_facts() {
        use sea_query::PostgresQueryBuilder;
        let template = catalogue_template().to_string(PostgresQueryBuilder);
        let subjects = catalogue_subjects().to_string(PostgresQueryBuilder);
        let runs = catalogue_runs().to_string(PostgresQueryBuilder);
        let offers = catalogue_offers().to_string(PostgresQueryBuilder);
        let times = catalogue_times().to_string(PostgresQueryBuilder);
        let editors = exam_editors().to_string(PostgresQueryBuilder);
        assert!(template.contains("catalogue_actor"));
        assert!(template.contains("live"));
        assert!(subjects.contains("catalogue_template"));
        assert!(runs.contains("available"));
        assert!(runs.contains("exam_editor"));
        assert!(offers.contains("catalogue_runs"));
        assert!(times.contains("catalogue_runs"));
        assert!(editors.contains("luminovia.catalogue_id"));
        assert!(editors.contains("manager"));
    }
}
mod write {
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
                sql.contains(
                    "grant select,update(organisation_id) on private.catalogue_course_move"
                )
            );
            assert!(
                sql.contains(r#""id" IN (SELECT "organisation_id" FROM "private"."exam_editors")"#)
            );
        }
    }
}
fn library_scope() -> Expr {
    path().eq("/rpc/course_library").and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_identity"))
            .and_where(Expr::col("operational"))
            .take(),
    ))
}

fn lms_company(company: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_lms_clients"), "x")
            .and_where(Expr::col(("x", "organisation_id")).eq(company))
            .take(),
    )
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("library_templates", library::library_templates()),
    built_view!("library_topics", library::library_topics()),
    built_view!("library_runs", library::library_runs()),
    built_view!("library_customers", library::library_customers()),
    built_view!("library_slots", library::library_slots()),
    built_view!("library_offers_v2", library::library_offers_v2()),
    built_view!("library_offer_slots", library::library_offer_slots()),
    built_view!("library_assignments", library::library_assignments()),
    built_view!("library_export_runs", export::library_export_runs()),
    built_view!("library_export_sessions", export::library_export_sessions()),
    built_view!("library_export_topics", export::library_export_topics()),
    built_view!("library_blocks", export::library_blocks()),
    built_view!("library_sources", export::library_sources()),
    built_view!("library_linked_runs", export::library_linked_runs()),
    built_view!("library_linked_sessions", export::library_linked_sessions()),
    built_view!("catalogue_template", selected::catalogue_template()),
    built_view!("catalogue_subjects", selected::catalogue_subjects()),
    built_view!("catalogue_runs", selected::catalogue_runs()),
    built_view!("catalogue_offers", selected::catalogue_offers()),
    built_view!("catalogue_times", selected::catalogue_times()),
    built_view!(
        "catalogue_dependencies",
        dependencies::catalogue_dependencies()
    ),
    built_view!("exam_editors", selected::exam_editors()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}
