//! Course, assignment, round and actor are bound independently. Learner views
//! never expose peer identities, draft reviews or internal review notes.
use super::Projection;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn coursework_attachments() -> SelectStatement {
    Query::select()
        .columns([("v", "id"), ("d", "owner_id"), ("v", "mime_type")])
        .from_as(("private", "learning_portfolio_uploads"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("u", "version_id"))
                .and(Expr::col(("v", "sha256")).equals(("u", "expected_sha256")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("v", "uploaded_by")).equals(("d", "owner_id"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "coursework_scope"),
            "s",
            Expr::val(true),
        )
        .and_where(Expr::col(("d", "kind")).eq("portfolio_evidence"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "mime_type")).is_in(["application/pdf", "text/plain"]))
        .and_where(crate::file_receipts::unfenced())
        .and_where(crate::file_receipts::accepted(Expr::col(("s", "edition"))))
        .take()
}

#[path = "coursework/reads.rs"]
mod reads;
mod write {
    use crate::commands::{
        Commands, filtered_member, member, path, scalar_field, setting_uuid, uid,
    };
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};
    use std::io::{self, Write};

    const ASSIGN: &str = "/rpc/course_assignment_action";
    const PEER: &str = "/rpc/course_peer_feedback_action";
    const SETTINGS: &str = "/rpc/set_course_submissions";
    const WITHDRAW: &str = "/rpc/withdraw_course_submission";
    const SCOPE: &str = "coursework_scope";
    fn scope(field: &'static str) -> Expr {
        scalar_field(SCOPE, field)
    }
    fn scoped(expr: Expr) -> Expr {
        Expr::from(Query::select().expr(expr).from(("private", SCOPE)).take())
    }
    fn actor(expr: Expr) -> Expr {
        Expr::from(
            Query::select()
                .expr(expr)
                .from(("private", "coursework_actor"))
                .take(),
        )
    }
    fn tuple<const N: usize>(cols: [&'static str; N]) -> Expr {
        Expr::tuple(cols.map(Expr::col))
    }
    fn fields<const N: usize>(table: &'static str, cols: [&'static str; N]) -> SelectStatement {
        Query::select()
            .columns(cols)
            .from(("private", table))
            .take()
    }
    fn scope_rows<const N: usize>(cols: [&'static str; N], filter: Expr) -> SelectStatement {
        fields(SCOPE, cols).and_where(filter).take()
    }
    fn round(filter: Expr) -> Expr {
        tuple(["run_id", "round_number"]).eq(Expr::from(scope_rows(["id", "round_id"], filter)))
    }

    const AUDIT_ACTIONS: [&str; 15] = [
        "course_assignment.save",
        "course_assignment.publish",
        "course_assignment.extend",
        "course_assignment.submit",
        "course_assignment.review",
        "course_assignment.save_team",
        "course_assignment.remove_team",
        "course_submissions.enabled",
        "course_submissions.disabled",
        "course.peer_feedback.open",
        "course.peer_feedback.approve_entry",
        "course.peer_feedback.approve_feedback",
        "course.peer_feedback.start",
        "course.peer_feedback.release",
        "course.peer_feedback.resolve",
    ];

    fn own(field: &'static str) -> Expr {
        Expr::col(field).eq(uid())
    }
    fn run(field: &'static str) -> Expr {
        Expr::col(field).eq(scope("id"))
    }
    fn org() -> Expr {
        Expr::col("organisation_id").eq(scope("organisation_id"))
    }
    fn subject(field: &'static str) -> Expr {
        member(field, "cw_lock_subject", "id")
    }
    fn other_attempt(field: &'static str) -> Expr {
        filtered_member(
            field,
            "coursework_attempts",
            "id",
            Expr::col("user_id").ne(uid()),
        )
    }
    fn task() -> Expr {
        member("assignment_id", "cw_assign_tasks", "id")
    }
    fn clean() -> Expr {
        Expr::col("status").eq("clean")
    }
    fn selected_file(field: &'static str) -> Expr {
        Expr::col(field).eq(setting_uuid("luminovia.work_file"))
    }
    fn peer_roster(field: &'static str) -> Expr {
        filtered_member(
            field,
            "lms_peer_entries",
            "id",
            member("user_id", "coursework_roster", "user_id"),
        )
    }

    fn install_lock(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let staff_or_client = scoped(Expr::col("staff").or(Expr::col("client")));
        let jobs = Query::select()
            .column("id")
            .from(("public", "jobs"))
            .and_where(run("course_run_id"))
            .take();
        let audit = run("resource_id")
            .and(Expr::col("action").is_in(AUDIT_ACTIONS))
            .or(Expr::col("action")
                .eq("course_submissions.withdrawn")
                .and(selected_file("resource_id")));
        c.install_built(
            "cw_lock_",
            path()
                .is_in([ASSIGN, PEER, SETTINGS, WITHDRAW])
                .and(scope("writable")),
            &[
                (
                    "installation",
                    "singleton",
                    "private.installation_identity",
                    Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                    "select,update(singleton)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    Expr::col("id").eq(scope("id")),
                    "select,update(id)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    Expr::col("id").eq(scope("organisation_id")),
                    "select,update(id)",
                ),
                (
                    "platform",
                    "enabled",
                    "private.platform_lms_settings",
                    Expr::col("enabled"),
                    "select,update(enabled)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    org().and(Expr::col("enabled")).and(Expr::col("activation")),
                    "select,update(organisation_id)",
                ),
                (
                    "account",
                    "id,email_confirmed_at",
                    "auth.users",
                    Expr::col("id").eq(uid()),
                    "select,update(id)",
                ),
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
                    own("user_id"),
                    "select,update(role)",
                ),
                (
                    "client",
                    "organisation_id",
                    "public.client_organisation_memberships",
                    own("user_id")
                        .and(org())
                        .and(Expr::col("removed_at").is_null()),
                    "select,update(organisation_id)",
                ),
                (
                    "claims",
                    "id",
                    "public.job_claims",
                    own("lecturer_id")
                        .and(Expr::col("status").eq("confirmed"))
                        .and(Expr::col("job_id").in_subquery(jobs)),
                    "select,update(id)",
                ),
                (
                    "subject",
                    "id",
                    "public.profiles",
                    member("id", "coursework_roster", "user_id")
                        .and(Expr::col("id").eq(uid()).or(staff_or_client)),
                    "select,update(id)",
                ),
                (
                    "participant",
                    "user_id",
                    "public.user_roles",
                    subject("user_id").and(Expr::col("role").eq("participant")),
                    "select,update(user_id)",
                ),
                (
                    "membership",
                    "user_id",
                    "private.company_participant_memberships",
                    Expr::col("status")
                        .eq("active")
                        .and(org())
                        .and(subject("user_id")),
                    "select,update(user_id)",
                ),
                (
                    "enrolment",
                    "user_id,status",
                    "public.course_enrolments",
                    run("course_run_id").and(subject("user_id")),
                    "select,update(user_id)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    own("actor_id").and(audit),
                    "insert",
                ),
            ],
        )
    }

    fn install_settings(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "cw_settings_",
            path().eq(SETTINGS).and(scoped(
                Expr::col("writable").and(Expr::col("manager").or(Expr::col("client"))),
            )),
            &[(
                "intake",
                "run_id,enabled",
                "private.course_submission_settings",
                run("run_id"),
                "select,insert,update(enabled)",
            )],
        )
    }

    fn install_remove(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let manager_or_client = scoped(Expr::col("manager").or(Expr::col("client")));
        c.install_built(
            "cw_remove_",
            path().eq(WITHDRAW).and(actor(
                Expr::col("writable").and(
                    Expr::col("manager")
                        .or(Expr::col("client"))
                        .or(Expr::col("learner")
                            .and(Expr::col("intake"))
                            .and(Expr::col("status").eq("enrolled"))),
                ),
            )),
            &[
                (
                    "uploader",
                    "id,uploaded_by",
                    "public.document_versions",
                    selected_file("id").and(filtered_member(
                        "id",
                        "coursework_files",
                        "id",
                        Expr::col("own").or(manager_or_client),
                    )),
                    "select",
                ),
                (
                    "file",
                    "version_id,withdrawn_at",
                    "private.course_submissions",
                    run("run_id")
                        .and(Expr::col("is_exam").not())
                        .and(Expr::col("assignment_id").is_null())
                        .and(member("version_id", "cw_remove_uploader", "id")),
                    "select,update(withdrawn_at)",
                ),
            ],
        )
    }

    fn install_assign(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let enrolled = Query::select()
            .column("user_id")
            .from(("public", "course_enrolments"))
            .and_where(run("course_run_id"))
            .and_where(Expr::col("status").eq("enrolled"))
            .take();
        c.install_built(
            "cw_assign_",
            path().eq(ASSIGN).and(scoped(
                Expr::col("writable").and(Expr::col("staff").or(Expr::col("editor"))),
            )),
            &[
                (
                    "tasks",
                    "id,run_id,current_version,published_version",
                    "private.course_assignments",
                    run("run_id").and(Expr::col("id").eq(scope("task"))),
                    "select,insert,update(current_version,published_version)",
                ),
                (
                    "definitions",
                    "assignment_id,version,title,instructions,due_at,max_attempts,rubric",
                    "private.course_assignment_definitions",
                    task(),
                    "insert",
                ),
                (
                    "extensions",
                    "assignment_id,user_id,version,due_at",
                    "private.course_assignment_extensions",
                    task()
                        .and(Expr::col("user_id").ne(uid()))
                        .and(Expr::col("user_id").in_subquery(enrolled)),
                    "insert",
                ),
                (
                    "teams",
                    "id,assignment_id,title,due_at,version,max_attempts,rubric",
                    "private.course_assignment_teams",
                    scope("staff").and(task()),
                    concat!(
                        "select,insert,update(title,due_at,version,",
                        "max_attempts,rubric),delete",
                    ),
                ),
                (
                    "members",
                    "assignment_id,team_id,user_id",
                    "private.course_assignment_team_members",
                    member("team_id", "cw_assign_teams", "id").and(task()),
                    "select,insert,delete",
                ),
                (
                    "reviews",
                    "attempt_id,version,state,scores,feedback,private_note",
                    "private.course_assignment_reviews",
                    scope("staff").and(other_attempt("attempt_id")),
                    "insert",
                ),
                (
                    "notifications",
                    "user_id,kind,resource_id,created_at,read_at,id",
                    "public.notifications",
                    scope("staff")
                        .and(Expr::col("kind").eq("course_assignment_feedback"))
                        .and(other_attempt("resource_id")),
                    "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
                ),
            ],
        )
    }

    fn install_submit(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "cw_submit_",
            path().eq(ASSIGN).and(actor(
                Expr::col("writable")
                    .and(Expr::col("learner"))
                    .and(Expr::col("status").eq("enrolled")),
            )),
            &[
                (
                    "intake",
                    "version_id,expected_sha256,assignment_version",
                    "private.course_submissions",
                    tuple(["run_id", "assignment_id"])
                        .eq(Expr::from(scope_rows(["id", "task"], Expr::val(true))))
                        .and(Expr::col("withdrawn_at").is_null())
                        .and(selected_file("version_id")),
                    "select",
                ),
                (
                    "version",
                    "id,document_id,original_name",
                    "public.document_versions",
                    own("uploaded_by")
                        .and(clean())
                        .and(tuple(["id", "sha256"]).in_subquery(fields(
                            "cw_submit_intake",
                            ["version_id", "expected_sha256"],
                        ))),
                    "select,update(id)",
                ),
                (
                    "document",
                    "id",
                    "public.documents",
                    own("owner_id")
                        .and(clean())
                        .and(Expr::col("deleted_at").is_null())
                        .and(
                            tuple(["id", "current_version_id"])
                                .in_subquery(fields("cw_submit_version", ["document_id", "id"])),
                        )
                        .and(
                            Expr::col("id").not_in_subquery(fields("learning_file_fences", ["id"])),
                        ),
                    "select,update(id)",
                ),
                (
                    "attempt",
                    concat!(
                        "id,assignment_id,assignment_version,user_id,",
                        "attempt_no,file_version_id,file_name,team_id,",
                        "team_rubric",
                    ),
                    "private.course_assignment_attempts",
                    Expr::col("assignment_id")
                        .eq(scope("task"))
                        .and(own("user_id"))
                        .and(filtered_member(
                            "file_version_id",
                            "cw_submit_version",
                            "id",
                            member("document_id", "cw_submit_document", "id"),
                        )),
                    "select(id),insert",
                ),
            ],
        )
    }

    fn install_peer(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "cw_peer_",
            path().eq(PEER).and(scoped(
                Expr::col("writable").and(Expr::col("staff").or(Expr::col("learner"))),
            )),
            &[
                (
                    "rounds",
                    "run_id,round_number,prompt,assignment_rubric,scoring_rubric,stage",
                    "private.lms_peer_rounds",
                    scope("staff").and(round(Expr::val(true))),
                    "select,insert,update(stage)",
                ),
                (
                    "assignment",
                    "id",
                    "private.course_assignments",
                    Expr::col("run_id")
                        .eq(Expr::from(scope_rows(["id"], Expr::col("staff"))))
                        .and(Expr::col("published_version").is_not_null()),
                    "select,update(id)",
                ),
                (
                    "attachment",
                    "id",
                    "public.document_versions",
                    filtered_member("id", "coursework_attachments", "id", own("owner_id")),
                    "select",
                ),
                (
                    "capacity",
                    "id",
                    "private.lms_peer_entries",
                    round(Expr::val(true)),
                    "select",
                ),
                (
                    "own",
                    concat!(
                        "id,run_id,round_number,user_id,revision,body,",
                        "approved,attachment_version",
                    ),
                    "private.lms_peer_entries",
                    own("user_id").and(round(Expr::col("learner"))),
                    concat!(
                        "select,insert,delete,update(revision,body,approved,",
                        "attachment_version)",
                    ),
                ),
                (
                    "approve",
                    "id,revision,approved",
                    "private.lms_peer_entries",
                    round(Expr::col("staff")).and(member(
                        "user_id",
                        "coursework_roster",
                        "user_id",
                    )),
                    "select,update(approved)",
                ),
                (
                    "matches",
                    concat!(
                        "id,run_id,round_number,author_entry,reviewer_entry,",
                        "feedback,approved,dispute,resolution",
                    ),
                    "private.lms_peer_matches",
                    round(Expr::col("staff")),
                    "select,insert,update(approved,resolution)",
                ),
                (
                    "outgoing",
                    "feedback,scores",
                    "private.lms_peer_matches",
                    round(Expr::col("learner"))
                        .and(member("reviewer_entry", "cw_peer_own", "id"))
                        .and(peer_roster("author_entry")),
                    "select,update(feedback,scores)",
                ),
                (
                    "incoming",
                    "dispute,approved,resolution",
                    "private.lms_peer_matches",
                    round(Expr::col("learner"))
                        .and(member("author_entry", "cw_peer_own", "id"))
                        .and(peer_roster("reviewer_entry")),
                    "select,update(dispute)",
                ),
            ],
        )
    }

    pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        for install in [
            install_lock,
            install_settings,
            install_remove,
            install_assign,
            install_submit,
            install_peer,
        ] {
            install(c)?;
        }
        Ok(())
    }
}
pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("coursework_scope", reads::coursework_scope()),
    built_view!("coursework_roster", reads::coursework_roster()),
    built_view!("coursework_actor", reads::coursework_actor()),
    built_view!("coursework_cursor", reads::coursework_cursor()),
    built_view!("coursework_files", reads::coursework_files()),
    built_view!("coursework_definitions", reads::coursework_definitions()),
    built_view!("coursework_extensions", reads::coursework_extensions()),
    built_view!("coursework_teams", reads::coursework_teams()),
    built_view!("coursework_members", reads::coursework_members()),
    built_view!("coursework_attempts", reads::coursework_attempts()),
    built_view!("coursework_reviews", reads::coursework_reviews()),
    built_view!("coursework_rounds", reads::coursework_rounds()),
    built_view!("coursework_attachments", coursework_attachments()),
    built_view!("coursework_entries", reads::coursework_entries()),
    built_view!("coursework_outgoing", reads::coursework_outgoing()),
    built_view!("coursework_incoming", reads::coursework_incoming()),
    built_view!("coursework_moderation", reads::coursework_moderation()),
];
