//! Only authorised programme rows are projected. Reports and transitions live in Rust.
use super::Projection;
#[path = "pathways/detail.rs"]
mod detail;
#[path = "pathways/scope.rs"]
mod scope;
mod write {
    use crate::commands::{Commands, filtered_member, member, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};
    use std::io::{self, Write};

    fn actor(field: &'static str) -> Expr {
        scalar_field("paths_actor", field)
    }

    fn portfolio() -> Expr {
        Expr::from(
            Query::select()
                .expr(Expr::col("writable").and(Expr::col("premium")))
                .from(("private", "paths_course_access"))
                .take(),
        )
    }

    pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        enrolment(c)?;
        entries(c)?;
        competencies(c)?;
        locks(c)?;
        programs(c)
    }
    fn own() -> Expr {
        Expr::col("actor_id").eq(uid())
    }
    fn writable() -> Expr {
        actor("writable")
    }
    fn active_org() -> Expr {
        Expr::col("archived_at").is_null()
    }
    fn manager() -> Expr {
        Expr::col("manager")
    }
    fn managed_program(name: &'static str) -> Expr {
        filtered_member(name, "paths_selected", "id", manager())
    }
    fn managed_org(name: &'static str) -> Expr {
        filtered_member(name, "paths_orgs", "id", manager())
    }

    fn enrolment(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let person = |name| member(name, "paths_person", "id");
        let activation = |name| member(name, "paths_activation", "run");
        let selected = |name, field| member(name, "paths_selected", field);
        let room_person = || member("room_id", "path_enrol_rooms", "id").and(person("user_id"));
        let enrol_audit = Expr::col("action")
            .eq("learning.program.enrolled")
            .and(managed_program("resource_id"))
            .or(Expr::col("action")
                .eq("course.enrolment.changed")
                .and(activation("resource_id")));
        c.install_built(
            "path_enrol_",
            writable(),
            &[
                (
                    "program",
                    "id",
                    "private.learning_programs",
                    filtered_member("id", "paths_selected", "id", Expr::col("learner")),
                    "select,update(id)",
                ),
                (
                    "org",
                    "id",
                    "public.organisations",
                    selected("id", "organisation_id").and(active_org()),
                    "select,update(id)",
                ),
                (
                    "profile",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).or(person("id")),
                    "select,update(id)",
                ),
                (
                    "role",
                    "user_id,role",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()).or(person("user_id")),
                    "select,update(user_id)",
                ),
                (
                    "placement",
                    "user_id",
                    "private.company_participant_memberships",
                    person("user_id").and(selected("organisation_id", "organisation_id")),
                    "select,update(user_id)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    activation("id"),
                    "select,update(id)",
                ),
                (
                    "receipts",
                    "run_id",
                    "private.course_completion_records",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(member("run_id", "paths_steps", "run"))
                        .and(Expr::col("revoked_at").is_null()),
                    "select,update(run_id)",
                ),
                (
                    "members",
                    "program_id,user_id",
                    "private.learning_program_members",
                    filtered_member(
                        "program_id",
                        "paths_selected",
                        "id",
                        manager().and(active_org()),
                    )
                    .and(person("user_id")),
                    "insert",
                ),
                (
                    "courses",
                    concat!(
                        "course_run_id,user_id,status,enrolled_by,",
                        "course_content_version,",
                        "course_completion_policy_version",
                    ),
                    "public.course_enrolments",
                    activation("course_run_id").and(person("user_id")),
                    "select,insert,update(user_id)",
                ),
                (
                    "rooms",
                    "id",
                    "public.chat_rooms",
                    activation("course_run_id").and(Expr::col("kind").eq("participant_course")),
                    "select,update(id)",
                ),
                (
                    "chat",
                    "room_id,user_id,removed_at,joined_at",
                    "public.chat_members",
                    room_person(),
                    "select,insert,update(removed_at,joined_at)",
                ),
                (
                    "origins",
                    "room_id,user_id,assignment,manual,unknown",
                    "private.participant_chat_origins",
                    room_person(),
                    "select,insert,update(assignment,manual,unknown)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    own().and(enrol_audit),
                    "insert",
                ),
            ],
        )
    }

    fn entries(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let entry = || member("entry_id", "paths_entries", "id");
        c.install_built(
            "path_port_",
            portfolio(),
            &[
                (
                    "entries",
                    "id,owner_id,archived_at,deleted_at,state_revision",
                    "private.learning_portfolio_entries",
                    Expr::col("owner_id").eq(uid()),
                    concat!(
                        "select,insert(id,owner_id),update(archived_at,",
                        "deleted_at,state_revision)",
                    ),
                ),
                (
                    "revisions",
                    "entry_id,revision,title,body,reflection",
                    "private.learning_portfolio_revisions",
                    entry(),
                    "select,insert,delete",
                ),
                (
                    "evidence",
                    "entry_id,revision,version_id",
                    "private.learning_portfolio_evidence",
                    entry(),
                    "select,insert",
                ),
                (
                    "shares",
                    "id,entry_id,revision,course_id,teacher_id,revoked_at",
                    "private.learning_portfolio_shares",
                    entry(),
                    concat!(
                        "select,insert(entry_id,revision,course_id,",
                        "teacher_id),update(revoked_at)",
                    ),
                ),
            ],
        )
    }

    fn competencies(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let framework = |name| member(name, "paths_frameworks", "id");
        let skills_gate = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "paths_skills"))
                .and_where(Expr::col("assessor"))
                .and_where(Expr::col("writable"))
                .take(),
        );
        let skill_jobs = Query::select()
            .column(("j", "id"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("private", "paths_skills"),
                "s",
                Expr::col(("s", "id")).equals(("j", "course_run_id")),
            )
            .take();
        let subject = |first, second, field| {
            Expr::tuple([Expr::col(first), Expr::col(second)]).in_subquery(
                Query::select()
                    .columns(["person", field])
                    .from(("private", "paths_subject"))
                    .take(),
            )
        };
        c.install_built(
            "path_skill_",
            skills_gate,
            &[
                (
                    "course",
                    "id",
                    "public.course_runs",
                    member("id", "paths_skills", "id"),
                    "select,update(id)",
                ),
                (
                    "org",
                    "id",
                    "public.organisations",
                    member("id", "paths_skills", "organisation_id"),
                    "select,update(id)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    member("organisation_id", "paths_skills", "organisation_id")
                        .and(Expr::col("enabled"))
                        .and(Expr::col("activation")),
                    "select,update(organisation_id)",
                ),
                (
                    "claims",
                    "id",
                    "public.job_claims",
                    Expr::col("lecturer_id")
                        .eq(uid())
                        .and(Expr::col("status").eq("confirmed"))
                        .and(Expr::col("job_id").in_subquery(skill_jobs)),
                    "select,update(id)",
                ),
                (
                    "profile",
                    "id",
                    "public.profiles",
                    Expr::col("active").and(member("id", "paths_subject", "person")),
                    "select,update(id)",
                ),
                (
                    "role",
                    "user_id",
                    "public.user_roles",
                    member("user_id", "paths_subject", "person")
                        .and(Expr::col("role").eq("participant")),
                    "select,update(user_id)",
                ),
                (
                    "placement",
                    "user_id",
                    "private.company_participant_memberships",
                    subject("user_id", "organisation_id", "organisation_id")
                        .and(Expr::col("status").eq("active")),
                    "select,update(user_id)",
                ),
                (
                    "enrol",
                    "user_id",
                    "public.course_enrolments",
                    subject("user_id", "course_run_id", "id")
                        .and(Expr::col("status").is_in(["enrolled", "completed"])),
                    "select,update(user_id)",
                ),
                (
                    "framework",
                    "id,organisation_id,revision,archived",
                    "private.lms_competency_frameworks",
                    filtered_member(
                        "organisation_id",
                        "paths_skills",
                        "organisation_id",
                        manager(),
                    ),
                    "select,insert,update(revision,archived)",
                ),
                (
                    "definition",
                    "framework_id,revision,content,created_by",
                    "private.lms_competency_framework_revisions",
                    Expr::col("created_by")
                        .eq(uid())
                        .and(framework("framework_id")),
                    "insert",
                ),
                (
                    "pins",
                    "run_id,revision,framework_id,framework_revision,created_by",
                    "private.lms_course_competency_pins",
                    Expr::col("created_by")
                        .eq(uid())
                        .and(filtered_member("run_id", "paths_skills", "id", manager()))
                        .and(framework("framework_id")),
                    "insert",
                ),
                (
                    "decisions",
                    concat!(
                        "run_id,pin_revision,user_id,competency_id,revision,",
                        "level_id,evidence_note,quiz_attempt_id,created_by,",
                        "assignment_evidence,text_exam_evidence",
                    ),
                    "private.lms_competency_decisions",
                    Expr::col("created_by")
                        .eq(uid())
                        .and(subject("user_id", "run_id", "id")),
                    "insert",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    own()
                        .and(Expr::col("action").eq("competency.framework_archive_changed"))
                        .and(framework("resource_id")),
                    "insert",
                ),
            ],
        )
    }

    fn locks(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let selected_person = |name| {
            filtered_member(
                name,
                "paths_members",
                "user_id",
                Expr::col("user_id").eq(actor("person")),
            )
        };
        c.install_built(
            "path_lock_",
            writable(),
            &[
                (
                    "identity",
                    "singleton",
                    "private.installation_identity",
                    Expr::col("singleton"),
                    "select,update(singleton)",
                ),
                (
                    "platform",
                    "singleton",
                    "private.platform_lms_settings",
                    Expr::col("enabled"),
                    "select,update(singleton)",
                ),
                (
                    "org",
                    "id",
                    "public.organisations",
                    Expr::col("id")
                        .eq(actor("org"))
                        .and(active_org())
                        .and(managed_org("id")),
                    "select,update(id)",
                ),
                (
                    "profile",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).or(selected_person("id")),
                    "select,update(id)",
                ),
                (
                    "role",
                    "user_id,role",
                    "public.user_roles",
                    Expr::col("user_id")
                        .eq(uid())
                        .or(selected_person("user_id")),
                    "select,update(user_id)",
                ),
                (
                    "client",
                    "organisation_id",
                    "public.client_organisation_memberships",
                    Expr::col("organisation_id")
                        .eq(actor("org"))
                        .and(Expr::col("user_id").eq(uid()))
                        .and(Expr::col("removed_at").is_null()),
                    "select,update(organisation_id)",
                ),
                (
                    "placement",
                    "user_id",
                    "private.company_participant_memberships",
                    Expr::col("user_id")
                        .eq(actor("person"))
                        .and(Expr::col("organisation_id").eq(actor("org")))
                        .and(actor("staff")),
                    "select,update(user_id)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    Expr::col("organisation_id")
                        .eq(actor("org"))
                        .and(Expr::col("published"))
                        .and(active_org())
                        .and(managed_org("organisation_id")),
                    "select,update(id)",
                ),
            ],
        )
    }

    fn programs(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "path_write_",
            writable(),
            &[
                (
                    "program",
                    concat!(
                        "id,organisation_id,title,description,sequential,",
                        "version,archived_at,path_rules",
                    ),
                    "private.learning_programs",
                    Expr::col("id")
                        .eq(actor("program"))
                        .and(managed_org("organisation_id")),
                    concat!(
                        "select,insert,update(title,description,sequential,",
                        "version,archived_at,path_rules)",
                    ),
                ),
                (
                    "steps",
                    "program_id,course_id,title,position,curriculum_course_id",
                    "private.learning_program_courses",
                    managed_program("program_id"),
                    "select,insert,delete",
                ),
                (
                    "curricula",
                    "program_id,revision,curriculum",
                    "private.learning_program_curriculum_revisions",
                    managed_program("program_id"),
                    "insert",
                ),
                (
                    "member",
                    "program_id,user_id",
                    "private.learning_program_members",
                    managed_program("program_id").and(Expr::col("user_id").eq(actor("person"))),
                    "select,update(user_id)",
                ),
                (
                    "exceptions",
                    "program_id,user_id,position,revision,active,reason,decided_by",
                    "private.learning_program_path_exceptions",
                    managed_program("program_id")
                        .and(Expr::col("user_id").eq(actor("person")))
                        .and(actor("staff")),
                    "select,insert",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    own()
                        .and(managed_program("resource_id"))
                        .and(Expr::col("action").is_in([
                            "learning.program.saved",
                            "learning.program.prerequisite_changed",
                            "learning.program.curriculum_changed",
                            "learning.program.prerequisite_exception",
                        ])),
                    "insert",
                ),
            ],
        )
    }

    #[test]
    fn competency_writes_keep_assessor_and_subject_pins() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("paths_writer_test"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains(r#""assessor" AND "writable""#));
        assert!(sql.contains(
            r#"("user_id", "run_id") IN (SELECT "person", "id" FROM "private"."paths_subject")"#
        ));
        assert!(sql.contains("grant insert on private.path_skill_decisions"));
    }
}
pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("paths_actor", scope::paths_actor()),
    built_view!("paths_orgs", scope::paths_orgs()),
    built_view!("paths_programs", scope::paths_programs()),
    built_view!("paths_selected", scope::paths_selected()),
    built_view!("paths_classes", scope::paths_classes()),
    built_view!("paths_members", scope::paths_members()),
    built_view!("paths_candidates", scope::paths_candidates()),
    built_view!("paths_runs_v2", scope::paths_runs_v2()),
    built_view!("paths_run_sessions", scope::paths_run_sessions()),
    built_view!("paths_steps", scope::paths_steps()),
    built_view!("paths_curricula", scope::paths_curricula()),
    built_view!("paths_exceptions", scope::paths_exceptions()),
    built_view!("paths_enrolments", scope::paths_enrolments()),
    built_view!("paths_receipts", scope::paths_receipts()),
    built_view!("paths_grades", scope::paths_grades()),
    built_view!("paths_person", scope::paths_person()),
    built_view!("paths_activation", scope::paths_activation()),
    built_view!("paths_course_access", scope::paths_course_access()),
    built_view!("paths_available", detail::paths_available()),
    built_view!("paths_instructor", detail::paths_instructor()),
    built_view!("paths_learners", detail::paths_learners()),
    built_view!("paths_teachers", detail::paths_teachers()),
    built_view!("paths_entries", detail::paths_entries()),
    built_view!("paths_history", detail::paths_history()),
    built_view!("paths_shared", detail::paths_shared()),
    built_view!("paths_shares", detail::paths_shares()),
    built_view!("paths_files", paths_files()),
    built_view!("paths_evidence", detail::paths_evidence()),
    built_view!("paths_skills", detail::paths_skills()),
    built_view!("paths_subject", detail::paths_subject()),
    built_view!("paths_pins", detail::paths_pins()),
    built_view!("paths_frameworks", detail::paths_frameworks()),
    built_view!("paths_definitions", detail::paths_definitions()),
    built_view!("paths_decisions", detail::paths_decisions()),
    built_view!("paths_exam", detail::paths_exam()),
    built_view!("paths_quiz", detail::paths_quiz()),
    built_view!("paths_attempt_history", detail::paths_attempt_history()),
];

fn paths_files() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType, Query};
    let shares = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "paths_shared"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_portfolio_evidence"),
                "x",
                Expr::col(("x", "entry_id"))
                    .equals(("s", "entry_id"))
                    .and(Expr::col(("x", "revision")).equals(("s", "revision"))),
            )
            .and_where(Expr::col(("s", "owner_id")).equals(("d", "owner_id")))
            .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .columns([("v", "id"), ("v", "original_name"), ("d", "owner_id")])
        .from_as(("private", "learning_portfolio_uploads"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("u", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("d", "kind")).eq("portfolio_evidence"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).equals(("u", "expected_sha256")))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(crate::file_receipts::accepted(Expr::col(("a", "edition"))))
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(Expr::col(("d", "owner_id")).equals(("a", "id")).or(shares))
        .take()
}
