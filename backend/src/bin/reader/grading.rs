//! Gradebook operations share the existing course and active participant scope.
//! Current published grades and unpublished reviews use separate projections.
use super::{Projection, commands::Commands};
use crate::commands::{member, path, uid};
use sea_query::{
    BinOper, Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
use std::io::{self, Write};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("grading_people", people()),
    built_view!("grading_subject", subject()),
    built_view!("grading_revisions", revisions()),
    built_view!("grading_policies", policies()),
    built_view!("grading_attempts", attempts()),
    built_view!("grading_exams", exams()),
    built_view!("grading_submissions", submissions()),
    built_view!("grading_scores", scores()),
    built_view!("grading_policy", policy()),
    built_view!("grading_sources", sources()),
    built_view!("grading_exemptions", exemptions()),
    built_view!("grading_reviews", reviews()),
    built_view!("grading_releases", releases()),
    built_view!("grading_timed", timed()),
    built_view!("grading_attempt_history", attempt_history()),
];

const COMMAND: &str = "/rpc/course_weighted_gradebook_command";

fn skills(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .from_as(("private", table), alias)
        .join_as(
            InnerJoin,
            ("private", "paths_skills"),
            "s",
            Expr::col(("s", "id"))
                .equals((alias, "run_id"))
                .and(Expr::col(("s", "assessor"))),
        )
        .take()
}

fn for_subject(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .from_as(("private", table), alias)
        .join_as(
            InnerJoin,
            ("private", "grading_subject"),
            "s",
            Expr::col(("s", "run"))
                .equals((alias, "run_id"))
                .and(Expr::col(("s", "user_id")).equals((alias, "user_id"))),
        )
        .take()
}

fn people() -> SelectStatement {
    let learner = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "paths_learners"), "l")
            .and_where(Expr::col(("l", "learner")).equals(("e", "user_id")))
            .and_where(Expr::col(("l", "run")).equals(("s", "id")))
            .take(),
    );
    let command = Expr::col(("s", "assessor"))
        .and(Expr::col(("s", "writable")))
        .and(path().eq(COMMAND))
        .and(Expr::col(("e", "user_id")).equals(("s", "person")))
        .and(Expr::col(("e", "user_id")).ne(uid()));
    Query::select()
        .expr_as(Expr::col(("e", "course_run_id")), "run")
        .columns([
            ("e", "user_id"),
            ("e", "status"),
            ("p", "display_name"),
            ("s", "assessor"),
            ("s", "manager"),
            ("s", "person"),
            ("s", "writable"),
        ])
        .from_as(("private", "paths_skills"), "s")
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id")).equals(("s", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "user_id")),
        )
        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
        .and_where(Expr::col(("s", "assessor")).or(Expr::col(("e", "user_id")).eq(uid())))
        .and_where(Expr::col(("s", "manager")).or(learner).or(command))
        .take()
}

fn subject() -> SelectStatement {
    Query::select()
        .columns(["run", "user_id", "assessor", "writable"])
        .from(("private", "grading_people"))
        .and_where(Expr::col("person").equals("user_id"))
        .take()
}

fn revisions() -> SelectStatement {
    Query::select()
        .columns([
            ("g", "user_id"),
            ("g", "revision"),
            ("g", "attempt_id"),
            ("g", "quiz_version"),
            ("g", "source_score"),
            ("g", "source_passed"),
            ("g", "policy_version"),
            ("g", "grade_percent"),
            ("g", "grade_label"),
            ("g", "created_at"),
        ])
        .expr_as(
            Expr::col(("g", "correction_reason")).is_not_null(),
            "corrected",
        )
        .expr_as(
            Expr::case(
                Expr::col(("e", "assessor")),
                Expr::col(("g", "correction_reason")),
            ),
            "reason",
        )
        .from_as(("private", "course_gradebook_revisions"), "g")
        .join_as(
            InnerJoin,
            ("private", "grading_people"),
            "e",
            Expr::col(("e", "run"))
                .equals(("g", "run_id"))
                .and(Expr::col(("e", "user_id")).equals(("g", "user_id"))),
        )
        .take()
}

fn policies() -> SelectStatement {
    skills("course_gradebook_policies", "p")
        .columns([
            ("p", "version"),
            ("p", "scheme"),
            ("p", "bands"),
            ("p", "created_at"),
        ])
        .take()
}

fn attempts() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "quiz_version"),
            ("a", "score"),
            ("a", "passed"),
            ("a", "created_at"),
            ("a", "user_id"),
        ])
        .from_as(("private", "course_quiz_attempts"), "a")
        .join_as(
            InnerJoin,
            ("private", "grading_people"),
            "e",
            Expr::col(("e", "run"))
                .equals(("a", "run_id"))
                .and(Expr::col(("e", "user_id")).equals(("a", "user_id")))
                .and(Expr::col(("e", "assessor"))),
        )
        .join_as(
            InnerJoin,
            ("private", "course_quizzes"),
            "h",
            Expr::col(("h", "run_id"))
                .equals(("a", "run_id"))
                .and(Expr::col(("h", "version")).equals(("a", "quiz_version"))),
        )
        .join_as(
            InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id"))
                .equals(("h", "run_id"))
                .and(Expr::col(("v", "version")).equals(("h", "version")))
                .and(Expr::col(("v", "published"))),
        )
        .take()
}

fn exams() -> SelectStatement {
    skills("course_text_exam_versions", "e")
        .columns([("e", "revision"), ("e", "questions"), ("e", "pass_percent")])
        .and_where(Expr::col(("e", "published_at")).is_not_null())
        .take()
}

fn submissions() -> SelectStatement {
    skills("course_text_exam_attempts", "a")
        .columns([
            ("a", "learner_id"),
            ("a", "exam_revision"),
            ("a", "submitted_at"),
            ("l", "display_name"),
        ])
        .join_as(
            InnerJoin,
            ("private", "paths_learners"),
            "l",
            Expr::col(("l", "run"))
                .equals(("a", "run_id"))
                .and(Expr::col(("l", "learner")).equals(("a", "learner_id"))),
        )
        .and_where(Expr::col(("a", "submitted_at")).is_not_null())
        .and_where(Expr::col(("a", "learner_id")).ne(uid()))
        .take()
}

fn scores() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "learner_id"),
            ("r", "exam_revision"),
            ("r", "revision"),
            ("r", "points"),
            ("r", "released_at"),
        ])
        .from_as(("private", "course_text_exam_reviews"), "r")
        .join_as(
            InnerJoin,
            ("private", "grading_people"),
            "g",
            Expr::col(("g", "run"))
                .equals(("r", "run_id"))
                .and(Expr::col(("g", "user_id")).equals(("r", "learner_id")))
                .and(Expr::col(("g", "assessor"))),
        )
        .and_where(Expr::col(("r", "released_at")).is_not_null())
        .take()
}

fn policy() -> SelectStatement {
    skills("course_weighted_policies", "p")
        .columns([
            ("p", "version"),
            ("p", "threshold"),
            ("p", "missing_required"),
            ("p", "separate_reviewer"),
            ("p", "items"),
            ("p", "categories"),
            ("p", "created_at"),
        ])
        .take()
}

fn sources() -> SelectStatement {
    skills("course_assignments", "a")
        .columns([("a", "id"), ("d", "title")])
        .join_as(
            InnerJoin,
            ("private", "course_assignment_definitions"),
            "d",
            Expr::col(("d", "assignment_id"))
                .equals(("a", "id"))
                .and(Expr::col(("d", "version")).equals(("a", "published_version"))),
        )
        .take()
}

fn exemptions() -> SelectStatement {
    for_subject("course_weighted_exemptions", "x")
        .columns([
            ("x", "policy_version"),
            ("x", "item_key"),
            ("x", "revision"),
            ("x", "excused"),
            ("x", "reason"),
        ])
        .and_where(Expr::col(("s", "assessor")))
        .take()
}

fn reviews() -> SelectStatement {
    for_subject("course_weighted_reviews", "r")
        .columns([
            ("r", "revision"),
            ("r", "policy_version"),
            ("r", "prior_release"),
            ("r", "fingerprint"),
            ("r", "reviewed_at"),
        ])
        .expr_as(Expr::col(("r", "reviewed_by")).eq(uid()), "own_review")
        .column(("r", "reason"))
        .and_where(Expr::col(("s", "assessor")))
        .take()
}

fn releases() -> SelectStatement {
    for_subject("course_weighted_releases", "g")
        .columns([("g", "revision"), ("g", "released_at")])
        .expr_as(
            Expr::col(("r", "snapshot")).binary(BinOper::Sub, "basis"),
            "result",
        )
        .expr_as(
            Expr::case(Expr::col(("s", "assessor")), Expr::col(("r", "reason"))),
            "reason",
        )
        .join_as(
            InnerJoin,
            ("private", "course_weighted_reviews"),
            "r",
            Expr::col(("r", "run_id"))
                .equals(("g", "run_id"))
                .and(Expr::col(("r", "user_id")).equals(("g", "user_id")))
                .and(Expr::col(("r", "revision")).equals(("g", "review_revision"))),
        )
        .take()
}

fn timed() -> SelectStatement {
    Query::select()
        .columns([("e", "version"), ("r", "score")])
        .from_as(("private", "course_timed_exams"), "e")
        .join_as(
            InnerJoin,
            ("private", "grading_subject"),
            "s",
            Expr::col(("s", "run"))
                .equals(("e", "run_id"))
                .and(Expr::col(("s", "assessor"))),
        )
        .join_as(
            InnerJoin,
            ("private", "course_exam_results"),
            "r",
            Expr::col(("r", "run_id"))
                .equals(("e", "run_id"))
                .and(Expr::col(("r", "participant_id")).equals(("s", "user_id"))),
        )
        .and_where(Expr::col(("e", "published_at")).is_not_null())
        .and_where(Expr::col(("r", "score")).is_not_null())
        .take()
}

fn attempt_history() -> SelectStatement {
    let team = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_assignment_team_members"), "m")
            .join_as(
                InnerJoin,
                ("private", "paths_learners"),
                "l",
                Expr::col(("l", "run"))
                    .equals(("s", "run"))
                    .and(Expr::col(("l", "learner")).equals(("m", "user_id"))),
            )
            .and_where(Expr::col(("m", "assignment_id")).equals(("t", "assignment_id")))
            .and_where(Expr::col(("m", "team_id")).equals(("t", "team_id")))
            .and_where(Expr::col(("m", "user_id")).equals(("s", "user_id")))
            .take(),
    );
    Query::select()
        .column(("a", "id"))
        .expr_as(Expr::col(("t", "id")), "attempt_id")
        .columns([
            ("t", "attempt_no"),
            ("t", "assignment_version"),
            ("t", "team_rubric"),
            ("d", "rubric"),
            ("r", "version"),
            ("r", "state"),
            ("r", "scores"),
        ])
        .from_as(("private", "course_assignments"), "a")
        .join_as(
            InnerJoin,
            ("private", "grading_subject"),
            "s",
            Expr::col(("s", "run"))
                .equals(("a", "run_id"))
                .and(Expr::col(("s", "assessor"))),
        )
        .join_as(
            InnerJoin,
            ("private", "course_assignment_attempts"),
            "t",
            Expr::col(("t", "assignment_id")).equals(("a", "id")).and(
                Expr::col(("t", "team_id"))
                    .is_null()
                    .and(Expr::col(("t", "user_id")).equals(("s", "user_id")))
                    .or(team),
            ),
        )
        .join_as(
            InnerJoin,
            ("private", "course_assignment_definitions"),
            "d",
            Expr::col(("d", "assignment_id"))
                .equals(("a", "id"))
                .and(Expr::col(("d", "version")).equals(("t", "assignment_version"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_assignment_reviews"),
            "r",
            Expr::col(("r", "attempt_id"))
                .equals(("t", "id"))
                .and(Expr::col(("r", "state")).ne("draft")),
        )
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let assessor = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "paths_skills"))
            .and_where(Expr::col("assessor"))
            .and_where(Expr::col("writable"))
            .take(),
    );
    let other = |run| {
        Expr::col("user_id").ne(uid()).and(
            Expr::tuple([Expr::col(run), Expr::col("user_id")]).in_subquery(
                Query::select()
                    .columns(["run", "user_id"])
                    .from(("private", "grading_subject"))
                    .take(),
            ),
        )
    };
    let own = |field| Expr::col(field).eq(uid());
    c.install_built(
        "grading_write_",
        assessor.and(path().eq(COMMAND)),
        &[
            (
                "policy",
                concat!(
                    "run_id,version,threshold,missing_required,",
                    "separate_reviewer,items,created_by,categories",
                ),
                "private.course_weighted_policies",
                own("created_by").and(member("run_id", "paths_skills", "id")),
                "insert",
            ),
            (
                "enrolment",
                "course_run_id,user_id",
                "public.course_enrolments",
                other("course_run_id"),
                "select,update(user_id)",
            ),
            (
                "exemption",
                concat!(
                    "run_id,user_id,policy_version,item_key,revision,",
                    "excused,reason,created_by",
                ),
                "private.course_weighted_exemptions",
                own("created_by").and(other("run_id")),
                "insert",
            ),
            (
                "review",
                concat!(
                    "run_id,user_id,revision,policy_version,",
                    "prior_release,fingerprint,snapshot,reason,",
                    "reviewed_by",
                ),
                "private.course_weighted_reviews",
                own("reviewed_by").and(other("run_id")),
                "insert",
            ),
            (
                "release",
                "run_id,user_id,revision,review_revision,released_by",
                "private.course_weighted_releases",
                own("released_by").and(other("run_id")),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                own("actor_id")
                    .and(member("resource_id", "paths_skills", "id"))
                    .and(Expr::col("action").is_in([
                        "course.weighted_policy_saved",
                        "course.weighted_grade_exempt",
                        "course.weighted_grade_review",
                        "course.weighted_grade_release",
                    ])),
                "insert",
            ),
        ],
    )
}

#[test]
fn released_grades_redact_the_basis_and_the_assessor_reason() {
    let sql = releases().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#""r"."snapshot" - 'basis' AS "result""#));
    assert!(
        sql.contains(r#"CASE WHEN ("s"."assessor") THEN "r"."reason""#)
            || sql.contains(r#"CASE WHEN "s"."assessor" THEN "r"."reason""#)
    );
}
