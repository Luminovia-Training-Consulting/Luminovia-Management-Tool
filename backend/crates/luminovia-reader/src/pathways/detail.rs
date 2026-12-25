use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(q: SelectStatement) -> Expr {
    Expr::exists(q)
}
fn role(user: Expr, roles: &'static [&'static str]) -> Expr {
    exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).eq(user))
            .and_where(Expr::col(("u", "role")).is_in(roles.iter().copied()))
            .take(),
    )
}

pub(super) fn paths_available() -> SelectStatement {
    let enrolled = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_enrolments"), "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("e", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .take(),
    );
    let claimed = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    let has_premium = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_premium_settings"), "s")
            .and_where(Expr::col(("s", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("s", "enabled")))
            .and_where(Expr::col(("s", "activation")))
            .take(),
    );
    let internal_or = Expr::col(("a", "edition"))
        .ne("internal")
        .or(Expr::col(("i", "enabled")).and(has_premium));
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id"), ("t", "title")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "paths_course_access"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "premium")))
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(internal_or)
        .and_where(Expr::col(("a", "staff")).or(enrolled).or(claimed))
        .take()
}
pub(super) fn paths_instructor() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run")
        .distinct()
        .from_as(("private", "paths_available"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
        .and_where(exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
                .take(),
        ))
        .and_where(
            exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "company_lecturer_blocks"), "b")
                    .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                    .and_where(Expr::col(("b", "lecturer_id")).equals(("c", "lecturer_id")))
                    .and_where(Expr::col(("b", "blocked")))
                    .take(),
            )
            .not(),
        )
        .and_where(
            crate::commands::scalar_field("paths_actor", "edition")
                .eq("internal")
                .or(exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "academy_course_instructors"), "x")
                        .and_where(Expr::col(("x", "course_id")).equals(("r", "id")))
                        .and_where(Expr::col(("x", "instructor_id")).equals(("c", "lecturer_id")))
                        .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
                        .and_where(Expr::col(("x", "released_at")).is_null())
                        .take(),
                )),
        )
        .take()
}
pub(super) fn paths_learners() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run")
        .expr_as(Expr::col(("p", "id")), "learner")
        .column(("p", "display_name"))
        .column(("r", "title"))
        .from_as(("private", "paths_available"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(role(Expr::col(("p", "id")), &["participant"]))
        .and_where(
            Expr::col(("p", "id"))
                .eq(uid())
                .or(crate::commands::scalar_field("paths_actor", "staff"))
                .or(exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "paths_instructor"), "t")
                        .and_where(Expr::col(("t", "run")).equals(("r", "id")))
                        .take(),
                )),
        )
        .take()
}
pub(super) fn paths_teachers() -> SelectStatement {
    let internal = crate::commands::scalar_field("paths_actor", "edition")
        .eq("internal")
        .or(exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "academy_course_instructors"), "x")
                .and_where(Expr::col(("x", "course_id")).equals(("r", "id")))
                .and_where(Expr::col(("x", "instructor_id")).equals(("p", "id")))
                .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("x", "released_at")).is_null())
                .take(),
        ));
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run")
        .expr_as(Expr::col(("p", "id")), "teacher")
        .column(("p", "display_name"))
        .distinct()
        .from_as(("private", "paths_available"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(role(
            Expr::col(("p", "id")),
            &["lecturer", "senior_lecturer"],
        ))
        .and_where(
            exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "company_lecturer_blocks"), "b")
                    .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                    .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
                    .and_where(Expr::col(("b", "blocked")))
                    .take(),
            )
            .not(),
        )
        .and_where(internal)
        .and_where(
            Expr::col(("p", "id")).eq(uid()).or(exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "paths_learners"), "l")
                    .and_where(Expr::col(("l", "run")).equals(("r", "id")))
                    .and_where(Expr::col(("l", "learner")).eq(uid()))
                    .take(),
            )),
        )
        .take()
}
pub(super) fn paths_entries() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("e", "archived_at"), ("e", "state_revision")])
        .from_as(("private", "learning_portfolio_entries"), "e")
        .and_where(Expr::col(("e", "owner_id")).eq(uid()))
        .and_where(Expr::col(("e", "deleted_at")).is_null())
        .and_where(exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "paths_actor"))
                .take(),
        ))
        .take()
}
pub(super) fn paths_history() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "entry_id"),
            ("r", "revision"),
            ("r", "title"),
            ("r", "body"),
            ("r", "reflection"),
            ("r", "created_at"),
        ])
        .from_as(("private", "learning_portfolio_revisions"), "r")
        .and_where(exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "paths_entries"), "pe")
                .and_where(Expr::col(("pe", "id")).equals(("r", "entry_id")))
                .take(),
        ))
        .take()
}
pub(super) fn paths_shared() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "entry_id"),
            ("s", "revision"),
            ("s", "shared_at"),
            ("s", "course_id"),
            ("e", "owner_id"),
            ("l", "display_name"),
            ("r", "title"),
            ("r", "body"),
            ("r", "reflection"),
        ])
        .from_as(("private", "learning_portfolio_shares"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_portfolio_entries"),
            "e",
            Expr::col(("e", "id")).equals(("s", "entry_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_portfolio_revisions"),
            "r",
            Expr::col(("r", "entry_id"))
                .equals(("s", "entry_id"))
                .and(Expr::col(("r", "revision")).equals(("s", "revision"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_learners"),
            "l",
            Expr::col(("l", "run"))
                .equals(("s", "course_id"))
                .and(Expr::col(("l", "learner")).equals(("e", "owner_id"))),
        )
        .and_where(Expr::col(("s", "teacher_id")).eq(uid()))
        .and_where(
            Expr::col(("s", "course_id")).eq(crate::commands::scalar_field(
                "paths_course_access",
                "course",
            )),
        )
        .and_where(Expr::col(("s", "revoked_at")).is_null())
        .and_where(exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "paths_teachers"), "pt")
                .and_where(Expr::col(("pt", "run")).equals(("s", "course_id")))
                .and_where(Expr::col(("pt", "teacher")).eq(uid()))
                .take(),
        ))
        .take()
}
pub(super) fn paths_shares() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "entry_id"),
            ("s", "revision"),
            ("s", "shared_at"),
            ("s", "revoked_at"),
            ("t", "title"),
            ("p", "display_name"),
        ])
        .from_as(("private", "learning_portfolio_shares"), "s")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("s", "teacher_id")),
        )
        .and_where(exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "paths_entries"), "pe")
                .and_where(Expr::col(("pe", "id")).equals(("s", "entry_id")))
                .take(),
        ))
        .take()
}
pub(super) fn paths_evidence() -> SelectStatement {
    Query::select()
        .columns([
            ("l", "entry_id"),
            ("l", "revision"),
            ("l", "version_id"),
            ("f", "original_name"),
        ])
        .from_as(("private", "learning_portfolio_evidence"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_portfolio_entries"),
            "e",
            Expr::col(("e", "id")).equals(("l", "entry_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_files"),
            "f",
            Expr::col(("f", "id"))
                .equals(("l", "version_id"))
                .and(Expr::col(("f", "owner_id")).equals(("e", "owner_id"))),
        )
        .and_where(
            Expr::col(("e", "owner_id")).eq(uid()).or(exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "paths_shared"), "s")
                    .and_where(Expr::col(("s", "entry_id")).equals(("l", "entry_id")))
                    .and_where(Expr::col(("s", "revision")).equals(("l", "revision")))
                    .take(),
            )),
        )
        .take()
}
pub(super) fn paths_skills() -> SelectStatement {
    let teacher = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "paths_teachers"), "t")
            .and_where(Expr::col(("t", "run")).equals(("r", "id")))
            .and_where(Expr::col(("t", "teacher")).equals(("a", "id")))
            .take(),
    );
    let learner = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "paths_learners"), "l")
            .and_where(Expr::col(("l", "run")).equals(("r", "id")))
            .and_where(Expr::col(("l", "learner")).equals(("a", "id")))
            .take(),
    );
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id")])
        .expr_as(Expr::col(("a", "staff")), "manager")
        .expr_as(Expr::col(("a", "writable")), "writable")
        .columns([("a", "person"), ("a", "edition")])
        .expr_as(Expr::col(("a", "staff")).or(teacher.clone()), "assessor")
        .from_as(("private", "paths_available"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_course_access"),
            "a",
            Expr::col(("a", "course")).equals(("r", "id")),
        )
        .and_where(Expr::col(("a", "staff")).or(teacher).or(learner))
        .take()
}
pub(super) fn paths_subject() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "organisation_id"),
            ("s", "person"),
            ("s", "assessor"),
            ("s", "writable"),
        ])
        .from_as(("private", "paths_skills"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_learners"),
            "l",
            Expr::col(("l", "run"))
                .equals(("s", "id"))
                .and(Expr::col(("l", "learner")).equals(("s", "person"))),
        )
        .and_where(Expr::col(("s", "assessor")).or(Expr::col(("s", "person")).eq(uid())))
        .take()
}
pub(super) fn paths_pins() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "revision"),
            ("p", "framework_id"),
            ("p", "framework_revision"),
        ])
        .from_as(("private", "lms_course_competency_pins"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_skills"),
            "s",
            Expr::col(("s", "id")).equals(("p", "run_id")),
        )
        .take()
}
pub(super) fn paths_frameworks() -> SelectStatement {
    Query::select()
        .columns([("h", "id"), ("h", "archived"), ("h", "revision")])
        .from_as(("private", "lms_competency_frameworks"), "h")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_skills"),
            "s",
            Expr::col(("s", "organisation_id")).equals(("h", "organisation_id")),
        )
        .and_where(Expr::col(("s", "manager")))
        .take()
}
pub(super) fn paths_definitions() -> SelectStatement {
    Query::select()
        .columns([("d", "framework_id"), ("d", "revision"), ("d", "content")])
        .from_as(("private", "lms_competency_framework_revisions"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_competency_frameworks"),
            "h",
            Expr::col(("h", "id")).equals(("d", "framework_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_skills"),
            "s",
            Expr::col(("s", "organisation_id")).equals(("h", "organisation_id")),
        )
        .and_where(
            Expr::col(("s", "manager")).or(exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "paths_pins"), "p")
                    .and_where(Expr::col(("p", "framework_id")).equals(("d", "framework_id")))
                    .and_where(Expr::col(("p", "framework_revision")).equals(("d", "revision")))
                    .take(),
            )),
        )
        .take()
}
pub(super) fn paths_decisions() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "pin_revision"),
            ("d", "revision"),
            ("d", "competency_id"),
            ("d", "level_id"),
            ("d", "evidence_note"),
            ("d", "created_at"),
            ("d", "assignment_evidence"),
            ("d", "text_exam_evidence"),
        ])
        .expr_as(Expr::col(("q", "id")), "quiz_id")
        .columns([("q", "quiz_version"), ("q", "score")])
        .from_as(("private", "lms_competency_decisions"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_subject"),
            "s",
            Expr::col(("s", "id"))
                .equals(("d", "run_id"))
                .and(Expr::col(("s", "person")).equals(("d", "user_id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_quiz_attempts"),
            "q",
            Expr::col(("q", "id")).equals(("d", "quiz_attempt_id")),
        )
        .take()
}
pub(super) fn paths_exam() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("e", "revision")), "exam_revision")
        .expr_as(Expr::col(("r", "revision")), "review_revision")
        .columns([("e", "title"), ("e", "questions"), ("r", "points")])
        .from_as(("private", "course_text_exam_versions"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_subject"),
            "s",
            Expr::col(("s", "id"))
                .equals(("e", "run_id"))
                .and(Expr::col(("s", "assessor")))
                .and(Expr::col(("s", "writable"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_text_exam_reviews"),
            "r",
            Expr::col(("r", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("r", "learner_id")).equals(("s", "person")))
                .and(Expr::col(("r", "exam_revision")).equals(("e", "revision"))),
        )
        .and_where(Expr::col(("e", "published_at")).is_not_null())
        .and_where(Expr::col(("r", "released_at")).is_not_null())
        .take()
}
pub(super) fn paths_quiz() -> SelectStatement {
    Query::select()
        .columns([("q", "id"), ("q", "score"), ("q", "created_at")])
        .from_as(("private", "course_quiz_attempts"), "q")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_subject"),
            "s",
            Expr::col(("s", "id")).equals(("q", "run_id")).and(
                Expr::col(("s", "person"))
                    .equals(("q", "user_id"))
                    .and(Expr::col(("s", "assessor")).and(Expr::col(("s", "writable")))),
            ),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quizzes"),
            "h",
            Expr::col(("h", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("h", "version")).equals(("q", "quiz_version"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id")).equals(("h", "run_id")).and(
                Expr::col(("v", "version"))
                    .equals(("h", "version"))
                    .and(Expr::col(("v", "published"))),
            ),
        )
        .take()
}
pub(super) fn paths_attempt_history() -> SelectStatement {
    let team = Expr::col(("t", "team_id"))
        .is_null()
        .and(Expr::col(("t", "user_id")).equals(("s", "person")))
        .or(exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "course_assignment_team_members"), "m")
                .and_where(Expr::col(("m", "team_id")).equals(("t", "team_id")))
                .and_where(Expr::col(("m", "assignment_id")).equals(("t", "assignment_id")))
                .and_where(Expr::col(("m", "user_id")).equals(("s", "person")))
                .take(),
        ));
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "published_version"),
            ("d", "title"),
            ("d", "rubric"),
            ("t", "team_rubric"),
        ])
        .expr_as(Expr::col(("t", "id")), "attempt_id")
        .columns([
            ("t", "attempt_no"),
            ("r", "version"),
            ("r", "state"),
            ("r", "scores"),
        ])
        .from_as(("private", "course_assignments"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "paths_subject"),
            "s",
            Expr::col(("s", "id"))
                .equals(("a", "run_id"))
                .and(Expr::col(("s", "assessor")).and(Expr::col(("s", "writable")))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_attempts"),
            "t",
            Expr::col(("t", "assignment_id"))
                .equals(("a", "id"))
                .and(team),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_definitions"),
            "d",
            Expr::col(("d", "assignment_id"))
                .equals(("a", "id"))
                .and(Expr::col(("d", "version")).equals(("t", "assignment_version"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_assignment_reviews"),
            "r",
            Expr::col(("r", "attempt_id"))
                .equals(("t", "id"))
                .and(Expr::col(("r", "state")).ne("draft")),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn pathways_detail_preserves_course_and_subject_pins() {
        let sql = paths_available().to_string(PostgresQueryBuilder);
        assert!(sql.contains("course_enrolments"));
        assert!(sql.contains("reader_installation"));
        let sql = paths_attempt_history().to_string(PostgresQueryBuilder);
        assert!(sql.contains("course_assignment_team_members"));
        assert!(sql.contains("assignment_version"));
    }
}
