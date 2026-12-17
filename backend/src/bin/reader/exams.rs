//! Course membership, paper ownership and result visibility are independent.
//! These projections expose no document contents, paths or storage credentials.
use super::{
    Projection,
    commands::{path, setting_uuid, uid},
    reader_scope::{any_role, grant, role, teaching_role},
};
use sea_query::{
    Asterisk, Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
#[path = "exams/write.rs"]
mod write;
pub(super) use write::commands;

const STATE: &str = "/rpc/course_exam_state";
const EXTRA: &str = "/rpc/set_course_exam_extra_time";
const SCHEDULE: &str = "/rpc/save_course_exam_schedule";
const SAVE: &str = "/rpc/save_course_exam_grades";
const IMPORT: &str = "/rpc/import_course_exam_grades";
const SHARE: &str = "/rpc/share_course_exam_pdf";
const REMOVE: &str = "/rpc/remove_course_exam_pdf";
const WITHOUT: &str = "/rpc/confirm_course_without_exam";
const SCOPE: &str = "timed_scope";
const WRITER: &str = "timed_writer";
const PREPARATION: &str = "timed_preparation_v2";
const KEYS: &str = "timed_keys";
const RESULTS: &str = "course_exam_results";
const EXAMS: &str = "course_timed_exams";
const SETTINGS: &str = "course_exam_settings";
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("timed_keys", keys()),
    built_view!("timed_scope", scope()),
    built_view!("timed_writer", writer()),
    built_view!("timed_results", results()),
    built_view!("timed_schedule_base", schedule()),
    built_view!("timed_own_versions", own_versions()),
    built_view!("timed_allowance_versions", allowances()),
    built_view!("timed_roster_base", roster()),
    built_view!(
        "timed_student_versions",
        crate::exam_papers::versions(crate::exam_papers::Scope::Learner)
    ),
    // The installer withholds a direct grant on this guard.
    built_view!("timed_student_paper", student_paper()),
    built_view!("timed_draft", draft()),
    built_view!("timed_days", days()),
    built_view!("timed_schedule_evidence", evidence()),
    built_view!("timed_preparation_v2", preparation()),
    built_view!(
        "timed_paper_versions",
        crate::exam_papers::versions(crate::exam_papers::Scope::Preparation)
    ),
    built_view!("timed_owned_pdf", owned_pdf()),
    // The installer appends the optional website attachment registry exclusion.
    built_view!("timed_exam_source", timed_exam_source()),
];
fn col(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn c(field: &'static str) -> Expr {
    col("c", field)
}
fn staff() -> Expr {
    c("manager").or(c("teacher"))
}
fn keys() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "operational")])
        .expr_as(path(), "route")
        .expr_as(setting_uuid("luminovia.timed_user"), "person")
        .expr_as(setting_uuid("luminovia.timed_run"), "run_key")
        .expr_as(setting_uuid("luminovia.timed_version"), "version_key")
        .expr_as(setting_uuid("luminovia.timed_paper"), "paper_key")
        .from_as(("private", "reader_identity"), "a")
        .and_where(col("a", "operational").or(col("a", "participant")))
        .take()
}
fn scope() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "organisation_id",
                "manager",
                "teacher",
                "client",
                "learner",
            ]
            .map(|k| ("c", k)),
        )
        .expr_as(c("edition").eq("internal"), "internal")
        .columns([
            ("c", "writable"),
            ("k", "route"),
            ("k", "person"),
            ("k", "version_key"),
            ("k", "paper_key"),
        ])
        .from_as(("private", "learning_file_context"), "c")
        .join_as(
            InnerJoin,
            ("private", KEYS),
            "k",
            col("k", "run_key").eq(c("id")),
        )
        .and_where(c("premium"))
        .and_where(staff().or(c("client")).or(c("learner")))
        .and_where(col("k", "route").is_in([STATE, EXTRA, SCHEDULE, SAVE, IMPORT, SHARE, REMOVE]))
        .take()
}
fn writer() -> SelectStatement {
    let extra = c("route").eq(EXTRA).and(c("manager"));
    let grades = c("route").is_in([SAVE, IMPORT]).and(staff());
    let paper = c("route")
        .is_in([SCHEDULE, SHARE, REMOVE])
        .and(staff().or(c("client")));
    Query::select()
        .column(("c", Asterisk))
        .from_as(("private", SCOPE), "c")
        .and_where(c("writable"))
        .and_where(extra.or(grades).or(paper))
        .take()
}
fn eligible() -> Expr {
    let learner = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .and_where(col("u", "user_id").equals(("p", "id")))
            .and_where(col("u", "role").eq("participant"))
            .take(),
    );
    let active = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_participant_memberships"), "m")
            .and_where(col("m", "user_id").equals(("p", "id")))
            .and_where(col("m", "organisation_id").eq(c("organisation_id")))
            .and_where(col("m", "status").eq("active"))
            .take(),
    );
    col("p", "active").and(learner).and(active)
}
fn enrolled() -> Expr {
    col("e", "course_run_id")
        .eq(c("id"))
        .and(col("e", "status").is_in(["enrolled", "completed"]))
}
fn results() -> SelectStatement {
    let client = c("client").and(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "p")
            .and_where(col("p", "id").equals(("r", "participant_id")))
            .and_where(eligible())
            .take(),
    ));
    let own = c("learner").and(col("r", "participant_id").equals(("k", "id")));
    Query::select()
        .column(("r", "run_id"))
        .expr_as(c("title"), "course")
        .columns([
            ("c", "organisation_id"),
            ("t", "title"),
            ("r", "score"),
            ("t", "pass_percent"),
            ("t", "published_at"),
        ])
        .from_as(("private", KEYS), "k")
        .join_as(
            InnerJoin,
            ("private", RESULTS),
            "r",
            col("r", "participant_id").equals(("k", "person")),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_file_context"),
            "c",
            c("id").equals(("r", "run_id")).and(c("premium")),
        )
        .join_as(
            InnerJoin,
            ("private", EXAMS),
            "t",
            col("t", "run_id")
                .eq(c("id"))
                .and(col("t", "published_at").is_not_null()),
        )
        .join_as(
            InnerJoin,
            ("private", SETTINGS),
            "s",
            col("s", "run_id").eq(c("id")).and(col("s", "required")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            enrolled().and(col("e", "user_id").equals(("r", "participant_id"))),
        )
        .and_where(col("k", "route").eq("/rpc/published_course_exam_results"))
        .and_where(col("r", "score").is_not_null())
        .and_where(staff().or(own).or(client))
        .take()
}
fn schedule() -> SelectStatement {
    let active = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_enrolments"), "e")
            .and_where(col("e", "course_run_id").eq(c("id")))
            .and_where(col("e", "user_id").eq(uid()))
            .and_where(col("e", "status").eq("enrolled"))
            .take(),
    );
    Query::select()
        .columns(
            [
                "title",
                "visible_from",
                "starts_at",
                "ends_at",
                "pass_percent",
                "version",
            ]
            .map(|k| ("t", k)),
        )
        .column(("s", "required"))
        .expr_as(col("t", "published_at").is_not_null(), "published")
        .columns([
            ("c", "manager"),
            ("c", "teacher"),
            ("c", "client"),
            ("c", "learner"),
            ("c", "writable"),
            ("r", "submitted_at"),
        ])
        .expr_as(active, "enrolled")
        .from_as(("private", SCOPE), "c")
        .join_as(
            InnerJoin,
            ("private", EXAMS),
            "t",
            col("t", "run_id").eq(c("id")),
        )
        .join_as(
            LeftJoin,
            ("private", SETTINGS),
            "s",
            col("s", "run_id").eq(c("id")),
        )
        .join_as(
            LeftJoin,
            ("private", RESULTS),
            "r",
            col("r", "run_id")
                .eq(c("id"))
                .and(col("r", "participant_id").eq(uid())),
        )
        .take()
}
fn revision(user: Expr) -> Expr {
    col("x", "run_id")
        .eq(c("id"))
        .and(col("x", "participant_id").eq(user))
}
fn own_versions() -> SelectStatement {
    Query::select()
        .columns([("x", "revision"), ("x", "extra_minutes")])
        .from_as(("private", SCOPE), "c")
        .join_as(
            InnerJoin,
            ("private", "course_exam_time_revisions"),
            "x",
            revision(uid()),
        )
        .and_where(c("route").eq(STATE))
        .take()
}
fn allowances() -> SelectStatement {
    Query::select()
        .columns([
            ("x", "participant_id"),
            ("x", "revision"),
            ("x", "extra_minutes"),
            ("c", "manager"),
        ])
        .expr_as(col("e", "status").eq("enrolled"), "enrolled")
        .from_as(("private", SCOPE), "c")
        .join_as(InnerJoin, ("public", "course_enrolments"), "e", enrolled())
        .join_as(
            InnerJoin,
            ("private", "course_exam_time_revisions"),
            "x",
            revision(col("e", "user_id")),
        )
        .and_where(staff())
        .and_where(c("route").is_in([STATE, SAVE, IMPORT]))
        .take()
}
fn roster() -> SelectStatement {
    let eligibility = Query::select().expr_as(eligible(), "eligible").take();
    let client = c("client")
        .and(col("t", "published_at").is_not_null())
        .and(col("r", "score").is_not_null())
        .and(col("active", "eligible"));
    Query::select()
        .expr_as(col("e", "user_id"), "participant_id")
        .expr_as(col("p", "display_name"), "name")
        .expr_as(col("e", "status").eq("enrolled"), "enrolled")
        .columns([("r", "submitted_at"), ("r", "score")])
        .expr_as(
            Expr::case(staff(), col("r", "submitted_version_id")),
            "version_id",
        )
        .expr_as(Expr::case(staff(), col("v", "original_name")), "file_name")
        .expr_as(Expr::case(staff(), col("active", "eligible")), "eligible")
        .from_as(("private", SCOPE), "c")
        .join_as(
            InnerJoin,
            ("private", SETTINGS),
            "s",
            col("s", "run_id").eq(c("id")).and(col("s", "required")),
        )
        .join_as(
            InnerJoin,
            ("private", EXAMS),
            "t",
            col("t", "run_id").eq(c("id")),
        )
        .join_as(InnerJoin, ("public", "course_enrolments"), "e", enrolled())
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id").equals(("e", "user_id")),
        )
        .join_as(
            LeftJoin,
            ("private", RESULTS),
            "r",
            col("r", "run_id")
                .eq(c("id"))
                .and(col("r", "participant_id").equals(("e", "user_id"))),
        )
        .join_as(
            LeftJoin,
            ("public", "document_versions"),
            "v",
            col("v", "id").equals(("r", "submitted_version_id")),
        )
        .join_lateral(InnerJoin, eligibility, "active", Expr::val(true))
        .and_where(staff().or(client))
        .take()
}
fn unfenced() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "learning_file_fences"), "f")
            .and_where(col("f", "id").equals(("d", "id")))
            .take(),
    )
    .not()
}
fn student_paper() -> SelectStatement {
    // Even a removed newer version prevents a stale paper from reappearing.
    let later = Query::select()
        .expr(1)
        .from_as(("public", "document_versions"), "n")
        .join_as(
            InnerJoin,
            ("private", "course_exam_documents"),
            "later",
            col("later", "version_id")
                .equals(("n", "id"))
                .and(col("later", "run_id").eq(c("id")))
                .and(col("later", "audience").eq("students")),
        )
        .and_where(col("n", "document_id").equals(("d", "id")))
        .and_where(col("n", "version").gt(col("v", "version")))
        .take();
    Query::select()
        .column(("x", "id"))
        .from_as(("private", SCOPE), "c")
        .join_as(
            InnerJoin,
            ("private", "course_exam_documents"),
            "x",
            col("x", "run_id")
                .eq(c("id"))
                .and(col("x", "audience").eq("students"))
                .and(col("x", "removed_at").is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "id")
                .equals(("x", "version_id"))
                .and(col("v", "status").eq("clean"))
                .and(col("v", "sha256").is_not_null())
                .and(col("v", "mime_type").eq("application/pdf")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "id")
                .equals(("v", "document_id"))
                .and(col("d", "deleted_at").is_null()),
        )
        .and_where(c("learner"))
        .and_where(c("route").eq(STATE))
        .and_where(unfenced())
        .and_where(Expr::exists(later).not())
        .take()
}
fn submitted() -> Expr {
    col("s", "run_id")
        .eq(c("id"))
        .and(col("s", "is_exam"))
        .and(col("s", "withdrawn_at").is_null())
}
fn draft() -> SelectStatement {
    Query::select()
        .expr_as(col("v", "id"), "version_id")
        .expr_as(col("v", "original_name"), "name")
        .column(("v", "created_at"))
        .from_as(("private", SCOPE), "c")
        .join_as(
            InnerJoin,
            ("private", "course_submissions"),
            "s",
            submitted(),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "id")
                .equals(("s", "version_id"))
                .and(col("v", "uploaded_by").eq(uid()))
                .and(col("v", "status").eq("clean"))
                .and(col("v", "sha256").equals(("s", "expected_sha256"))),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "id")
                .equals(("v", "document_id"))
                .and(col("d", "current_version_id").equals(("v", "id")))
                .and(col("d", "owner_id").eq(uid()))
                .and(col("d", "status").eq("clean"))
                .and(col("d", "deleted_at").is_null()),
        )
        .and_where(c("learner"))
        .and_where(c("route").eq(STATE))
        .and_where(unfenced())
        .and_where(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "timed_student_paper"))
                .take(),
        ))
        .take()
}
fn days() -> SelectStatement {
    Query::select()
        .columns([("r", "time_zone"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("private", WRITER), "c")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            col("r", "id").eq(c("id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            col("s", "course_run_id").equals(("r", "id")),
        )
        .and_where(c("route").eq(SCHEDULE))
        .take()
}
fn evidence() -> SelectStatement {
    let results = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", RESULTS), "r")
            .and_where(col("r", "run_id").eq(c("id")))
            .take(),
    );
    let papers = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_submissions"), "s")
            .and_where(submitted())
            .take(),
    );
    Query::select()
        .column(("c", "id"))
        .from_as(("private", WRITER), "c")
        .and_where(c("route").eq(SCHEDULE))
        .and_where(results.or(papers))
        .take()
}
fn preparation() -> SelectStatement {
    let has = |table: &'static str| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", table), "t")
                .and_where(col("t", "run_id").equals(("r", "id")))
                .take(),
        )
    };
    let internal = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").eq("internal"))
            .take(),
    );
    let upcoming = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_sessions"), "t")
            .and_where(col("t", "course_run_id").equals(("r", "id")))
            .and_where(col("t", "ends_at").gt(Func::cust("pg_catalog.now")))
            .take(),
    );
    let assigned = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                c("job_id")
                    .equals(("j", "id"))
                    .and(c("lecturer_id").equals(("k", "id")))
                    .and(c("status").eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("public", "assignment_sessions"),
                "a",
                col("a", "claim_id")
                    .eq(c("id"))
                    .and(col("a", "released_at").is_null()),
            )
            .and_where(col("j", "course_run_id").equals(("r", "id")))
            .and_where(col("j", "status").ne("archived"))
            .take(),
    );
    let teacher = teaching_role().or(role("admin").and(grant("jobs.manage")));
    Query::select()
        .columns([("r", "id"), ("s", "required")])
        .expr_as(has("course_text_exam_versions"), "written")
        .expr_as(has(EXAMS), "timed")
        .from_as(("private", KEYS), "k")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            col("r", "id")
                .equals(("k", "run_key"))
                .and(col("r", "archived_at").is_null()),
        )
        .join_as(
            LeftJoin,
            ("private", SETTINGS),
            "s",
            col("s", "run_id").equals(("r", "id")),
        )
        .and_where(col("k", "route").eq(WITHOUT))
        .and_where(col("k", "operational"))
        .and_where(internal)
        .and_where(upcoming)
        .and_where(grant("courses.manage").or(assigned.and(teacher)))
        .take()
}
fn owned_pdf() -> SelectStatement {
    let client = col("x", "audience")
        .eq("students")
        .and(c("client"))
        .and(any_role(&["management", "lecturer", "senior_lecturer"]).not());
    Query::select()
        .column(("x", "version_id"))
        .from_as(("private", WRITER), "c")
        .join_as(
            InnerJoin,
            ("private", "course_exam_documents"),
            "x",
            col("x", "id")
                .eq(c("paper_key"))
                .and(col("x", "run_id").eq(c("id")))
                .and(col("x", "removed_at").is_null())
                .and(col("x", "created_by").eq(uid())),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "id").equals(("x", "version_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "id")
                .equals(("v", "document_id"))
                .and(col("d", "owner_id").eq(uid())),
        )
        .and_where(c("internal").not())
        .and_where(c("route").eq(REMOVE))
        .and_where(staff().or(client))
        .take()
}
fn timed_exam_source() -> sea_query::SelectStatement {
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, extension::postgres::PgBinOper};

    let direct = |table, filter| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .and_where(filter)
                .take(),
        )
    };
    let document_link = |table, filter| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "u",
                    Expr::col(("u", "id")).equals(("x", "version_id")),
                )
                .and_where(Expr::col(("u", "document_id")).equals(("d", "id")))
                .and_where(filter)
                .take(),
        )
    };
    let run_differs = || Expr::col(("x", "run_id")).ne(Expr::col(("c", "id")));
    let intake_version = || Expr::col(("x", "version_id")).equals(("v", "id"));
    let document_id = || Expr::col(("x", "document_id")).equals(("d", "id"));
    let scanned = Expr::col(("v", "sha256"))
        .binary(PgBinOper::Regex, "^[0-9a-f]{64}$")
        .and(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(Func::cust("pg_catalog.btrim").arg(Expr::col(("v", "scanner_version"))))
                    .arg(""),
            )
            .is_not_null(),
        );
    let registered = direct("support_attachments", document_id())
        .or(direct("accounting_customer_invoices", document_id()))
        .or(direct("accounting_customer_credit_notes", document_id()));
    let job = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("d", "job_id")))
            .and_where(Expr::col(("j", "course_run_id")).equals(("c", "id")))
            .take(),
    );
    let internal = || Expr::col(("c", "internal"));
    let personal = Expr::col(("d", "scope"))
        .eq("personal")
        .and(Expr::col(("d", "owner_id")).eq(uid()))
        .and(
            internal().or(Expr::col(("d", "uploaded_by"))
                .eq(uid())
                .and(Expr::col(("v", "uploaded_by")).eq(uid()))),
        );
    let job_file = internal()
        .and(Expr::col(("d", "scope")).is_in(["job_before", "job_after"]))
        .and(job);

    Query::select()
        .column(("s", "required"))
        .expr_as(Expr::col(("s", "allow_untimed_papers")), "untimed")
        .expr_as(
            direct(
                "course_timed_exams",
                Expr::col(("x", "run_id")).equals(("c", "id")),
            ),
            "scheduled",
        )
        .expr_as(scanned, "scanned")
        .expr_as(registered, "registered")
        .expr_as(
            document_link("course_resources", Expr::col(("x", "removed_at")).is_null()),
            "resource",
        )
        .expr_as(
            direct(
                "academy_course_material_intake",
                intake_version().and(
                    run_differs()
                        .or(Expr::col(("x", "purpose"))
                            .is_in(["exam_staff", "attendance_evidence"])),
                ),
            ),
            "other_intake",
        )
        .expr_as(
            document_link("course_exam_documents", run_differs()),
            "other_exam",
        )
        .expr_as(
            direct(
                "academy_course_material_intake",
                intake_version()
                    .and(Expr::col(("x", "run_id")).equals(("c", "id")))
                    .and(Expr::col(("x", "purpose")).eq("exam_staff")),
            ),
            "key_intake",
        )
        .expr_as(
            document_link(
                "academy_course_material_intake",
                Expr::col(("x", "purpose"))
                    .ne("exam_staff")
                    .or(run_differs()),
            )
            .or(document_link(
                "course_exam_documents",
                Expr::col(("x", "audience")).ne("exam_staff"),
            )),
            "key_conflict",
        )
        .expr_as(
            document_link(
                "course_exam_documents",
                Expr::col(("x", "audience")).ne("students"),
            ),
            "student_conflict",
        )
        .from_as(("private", "timed_writer"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("c", "version_key")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_exam_settings"),
            "s",
            Expr::col(("s", "run_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "route")).eq("/rpc/share_course_exam_pdf"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(crate::file_receipts::unfenced())
        .and_where(personal.or(job_file))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn roster_keeps_paper_identifiers_and_eligibility_staff_only() {
        let sql = roster().to_string(PostgresQueryBuilder);
        assert_eq!(sql.matches("CASE WHEN").count(), 3);
        for field in ["version_id", "file_name", "eligible"] {
            assert!(sql.contains(&format!("END) AS \"{field}\"")), "{field}");
        }
        assert!(sql.contains(r#""t"."published_at" IS NOT NULL"#));
        assert!(sql.contains(r#""r"."score" IS NOT NULL"#));
    }
    #[test]
    fn draft_needs_a_live_paper_and_the_owners_clean_version() {
        let sql = draft().to_string(PostgresQueryBuilder);
        for term in [
            "timed_student_paper",
            "learning_file_fences",
            "expected_sha256",
            "current_version_id",
            "owner_id",
            "uploaded_by",
        ] {
            assert!(sql.contains(term), "{term}");
        }
        let paper = student_paper().to_string(PostgresQueryBuilder);
        assert!(paper.contains(r#""n"."version" > "v"."version""#));
        assert!(paper.contains("application/pdf"));
    }
}
