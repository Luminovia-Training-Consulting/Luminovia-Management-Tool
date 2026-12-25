use crate::commands::{setting, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn exists(schema: &'static str, table: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from((schema, table))
            .and_where(predicate)
            .take(),
    )
}

fn roster_user() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "r")
            .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("r", "role")).eq("participant"))
            .take(),
    )
}

pub(super) fn coursework_scope() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "manager"),
            ("c", "client"),
            ("c", "teacher"),
            ("c", "learner"),
            ("c", "edition"),
            ("c", "writable"),
        ])
        .expr_as(
            Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))),
            "staff",
        )
        .expr_as(
            Expr::col(("c", "edition"))
                .eq("internal")
                .and(Expr::col(("c", "client")))
                .and(Expr::col(("c", "learner")).not()),
            "editor",
        )
        .expr_as(setting_uuid("luminovia.work_assignment"), "task")
        .expr_as(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.work_round"))
                    .arg(""),
            )
            .cast_as("int"),
            "round_id",
        )
        .from_as(("private", "learning_file_context"), "c")
        .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.work_run")))
        .and_where(Expr::col(("c", "premium")))
        .and_where(
            Expr::col(("c", "manager"))
                .or(Expr::col(("c", "teacher")))
                .or(Expr::col(("c", "learner")))
                .or(Expr::col(("c", "client"))),
        )
        .take()
}

pub(super) fn coursework_roster() -> SelectStatement {
    Query::select()
        .columns([("e", "user_id"), ("e", "status")])
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("s", "id"))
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
                .and(Expr::col(("m", "organisation_id")).equals(("s", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(roster_user())
        .take()
}

pub(super) fn coursework_actor() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "organisation_id"),
            ("s", "manager"),
            ("s", "client"),
            ("s", "teacher"),
            ("s", "learner"),
            ("s", "edition"),
            ("s", "writable"),
            ("s", "staff"),
            ("s", "editor"),
            ("s", "task"),
            ("s", "round_id"),
        ])
        .expr_as(uid(), "actor")
        .expr_as(Expr::col(("r", "status")), "status")
        .expr_as(
            exists(
                "private",
                "course_submission_settings",
                Expr::col("run_id")
                    .equals(("s", "id"))
                    .and(Expr::col("enabled")),
            ),
            "intake",
        )
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::LeftJoin,
            ("private", "coursework_roster"),
            "r",
            Expr::col(("r", "user_id")).eq(uid()),
        )
        .take()
}

pub(super) fn coursework_cursor() -> SelectStatement {
    Query::select()
        .columns([("v", "id"), ("v", "created_at")])
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_submissions"),
            "sub",
            Expr::col(("sub", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("sub", "is_exam")).not())
                .and(Expr::col(("sub", "assignment_id")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("sub", "version_id")),
        )
        .and_where(
            Expr::col(("v", "uploaded_by"))
                .eq(uid())
                .or(Expr::col(("s", "manager")))
                .or(Expr::col(("s", "client"))
                    .or(Expr::col(("s", "teacher")))
                    .and(
                        Expr::col(("v", "uploaded_by")).in_subquery(
                            Query::select()
                                .column("user_id")
                                .from(("private", "coursework_roster"))
                                .take(),
                        ),
                    )),
        )
        .take()
}

pub(super) fn coursework_files() -> SelectStatement {
    let visible_roster_owner = Expr::col(("s", "client"))
        .or(Expr::col(("s", "teacher")))
        .and(
            Expr::col(("d", "owner_id")).in_subquery(
                Query::select()
                    .column("user_id")
                    .from(("private", "coursework_roster"))
                    .take(),
            ),
        );
    Query::select()
        .columns([
            ("v", "id"),
            ("v", "original_name"),
            ("v", "size_bytes"),
            ("v", "created_at"),
        ])
        .expr_as(Expr::col(("d", "owner_id")).eq(uid()), "own")
        .column(("d", "status"))
        .expr_as(
            Expr::case(
                Expr::col(("s", "staff")).or(Expr::col(("s", "client"))),
                Expr::col(("p", "display_name")),
            ),
            "participant",
        )
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_submissions"),
            "sub",
            Expr::col(("sub", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("sub", "is_exam")).not())
                .and(Expr::col(("sub", "assignment_id")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("sub", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("d", "owner_id")),
        )
        .and_where(Expr::col(("sub", "withdrawn_at")).is_null())
        .and_where(Expr::not(exists(
            "private",
            "learning_file_fences",
            Expr::col("id").equals(("d", "id")),
        )))
        .and_where(
            Expr::col(("d", "owner_id"))
                .eq(uid())
                .or(Expr::col(("s", "manager")))
                .or(visible_roster_owner),
        )
        .take()
}

pub(super) fn coursework_definitions() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "published_version"),
            ("d", "version"),
            ("d", "title"),
            ("d", "due_at"),
            ("d", "max_attempts"),
            ("d", "rubric"),
        ])
        .expr_as(
            Func::cust("pg_catalog.to_jsonb").arg(Expr::col("d")),
            "definition",
        )
        .expr_as(
            Expr::col(("d", "version")).equals(("a", "current_version")),
            "latest",
        )
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignments"),
            "a",
            Expr::col(("a", "run_id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_definitions"),
            "d",
            Expr::col(("d", "assignment_id")).equals(("a", "id")),
        )
        .and_where(
            Expr::col(("s", "staff"))
                .or(Expr::col(("s", "editor")))
                .or(Expr::col(("s", "learner"))
                    .and(Expr::col(("d", "version")).equals(("a", "published_version")))),
        )
        .take()
}

pub(super) fn coursework_extensions() -> SelectStatement {
    Query::select()
        .columns([("e", "user_id"), ("e", "version"), ("e", "due_at")])
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignments"),
            "a",
            Expr::col(("a", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("a", "id")).equals(("s", "task"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_extensions"),
            "e",
            Expr::col(("e", "assignment_id")).equals(("a", "id")),
        )
        .and_where(
            Expr::col(("s", "staff"))
                .or(Expr::col(("s", "editor")))
                .or(Expr::col(("e", "user_id")).eq(uid())),
        )
        .take()
}

pub(super) fn coursework_teams() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "title"),
            ("t", "due_at"),
            ("t", "version"),
            ("t", "max_attempts"),
            ("t", "rubric"),
        ])
        .expr_as(
            exists(
                "private",
                "course_assignment_attempts",
                Expr::col("team_id").equals(("t", "id")),
            ),
            "locked",
        )
        .expr_as(
            exists(
                "private",
                "course_assignment_team_members",
                Expr::col("team_id")
                    .equals(("t", "id"))
                    .and(Expr::col("user_id").eq(uid())),
            ),
            "mine",
        )
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignments"),
            "a",
            Expr::col(("a", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("a", "id")).equals(("s", "task"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_teams"),
            "t",
            Expr::col(("t", "assignment_id")).equals(("a", "id")),
        )
        .and_where(
            Expr::col(("s", "staff")).or(Expr::col(("s", "learner")).and(exists(
                "private",
                "course_assignment_team_members",
                Expr::col("team_id")
                    .equals(("t", "id"))
                    .and(Expr::col("user_id").eq(uid())),
            ))),
        )
        .take()
}

pub(super) fn coursework_members() -> SelectStatement {
    Query::select()
        .columns([("m", "team_id"), ("m", "user_id"), ("r", "status")])
        .from_as(("private", "coursework_teams"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_team_members"),
            "m",
            Expr::col(("m", "team_id")).equals(("t", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "coursework_roster"),
            "r",
            Expr::col(("r", "user_id")).equals(("m", "user_id")),
        )
        .and_where(scalar("coursework_scope", "staff"))
        .take()
}

pub(super) fn coursework_attempts() -> SelectStatement {
    Query::select()
        .columns([
            ("f", "id"),
            ("f", "user_id"),
            ("p", "display_name"),
            ("p", "active"),
            ("f", "team_id"),
            ("f", "attempt_no"),
            ("f", "file_version_id"),
            ("f", "file_name"),
            ("f", "submitted_at"),
        ])
        .expr_as(Expr::col(("t", "title")), "team_title")
        .columns([
            ("f", "assignment_version"),
            ("f", "team_rubric"),
            ("d", "rubric"),
            ("t", "mine"),
        ])
        .expr_as(
            exists(
                "private",
                "coursework_roster",
                Expr::col("user_id").equals(("f", "user_id")),
            ),
            "current_member",
        )
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignments"),
            "a",
            Expr::col(("a", "id"))
                .equals(("s", "task"))
                .and(Expr::col(("a", "run_id")).equals(("s", "id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_attempts"),
            "f",
            Expr::col(("f", "assignment_id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("f", "user_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_assignment_definitions"),
            "d",
            Expr::col(("d", "assignment_id"))
                .equals(("a", "id"))
                .and(Expr::col(("d", "version")).equals(("f", "assignment_version"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "coursework_teams"),
            "t",
            Expr::col(("t", "id")).equals(("f", "team_id")),
        )
        .and_where(
            Expr::col(("s", "staff")).or(Expr::col(("s", "learner")).and(
                Expr::col(("f", "team_id"))
                    .is_null()
                    .and(Expr::col(("f", "user_id")).eq(uid()))
                    .or(Expr::col(("t", "mine"))),
            )),
        )
        .take()
}

pub(super) fn coursework_reviews() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "attempt_id"),
            ("r", "version"),
            ("r", "state"),
            ("r", "scores"),
            ("r", "feedback"),
        ])
        .expr_as(
            Expr::case(Expr::col(("s", "staff")), Expr::col(("r", "private_note"))),
            "private_note",
        )
        .from_as(("private", "course_assignment_reviews"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "coursework_attempts"),
            "a",
            Expr::col(("a", "id")).equals(("r", "attempt_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "coursework_scope"),
            "s",
            Expr::val(true),
        )
        .and_where(Expr::col(("s", "staff")).or(Expr::col(("r", "state")).ne("draft")))
        .take()
}

pub(super) fn coursework_rounds() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "round_number"),
            ("r", "prompt"),
            ("r", "stage"),
            ("r", "assignment_rubric"),
            ("r", "scoring_rubric"),
        ])
        .from_as(("private", "lms_peer_rounds"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "coursework_scope"),
            "s",
            Expr::col(("s", "id")).equals(("r", "run_id")),
        )
        .and_where(Expr::col(("s", "staff")).or(Expr::col(("s", "learner"))))
        .take()
}

pub(super) fn coursework_entries() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "body"),
            ("e", "approved"),
            ("e", "revision"),
            ("e", "attachment_version"),
            ("f", "mime_type"),
        ])
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_entries"),
            "e",
            Expr::col(("e", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("e", "round_number")).equals(("s", "round_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "coursework_roster"),
            "p",
            Expr::col(("p", "user_id")).equals(("e", "user_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "coursework_attachments"),
            "f",
            Expr::col(("f", "id"))
                .equals(("e", "attachment_version"))
                .and(Expr::col(("f", "owner_id")).equals(("e", "user_id"))),
        )
        .and_where(
            Expr::col(("s", "learner"))
                .and(Expr::col(("e", "user_id")).eq(uid()))
                .or(Expr::col(("s", "staff")).and(exists(
                    "private",
                    "coursework_rounds",
                    Expr::col("round_number")
                        .equals(("s", "round_id"))
                        .and(Expr::col("stage").eq("collecting")),
                ))),
        )
        .take()
}

pub(super) fn coursework_outgoing() -> SelectStatement {
    Query::select()
        .columns([
            ("m", "feedback"),
            ("m", "scores"),
            ("a", "body"),
            ("a", "attachment_version"),
            ("f", "mime_type"),
        ])
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_matches"),
            "m",
            Expr::col(("m", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("m", "round_number")).equals(("s", "round_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_entries"),
            "r",
            Expr::col(("r", "id"))
                .equals(("m", "reviewer_entry"))
                .and(Expr::col(("r", "user_id")).eq(uid())),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_entries"),
            "a",
            Expr::col(("a", "id"))
                .equals(("m", "author_entry"))
                .and(Expr::col(("a", "approved"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "coursework_roster"),
            "p",
            Expr::col(("p", "user_id")).equals(("a", "user_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "coursework_attachments"),
            "f",
            Expr::col(("f", "id"))
                .equals(("a", "attachment_version"))
                .and(Expr::col(("f", "owner_id")).equals(("a", "user_id"))),
        )
        .and_where(Expr::col(("s", "learner")))
        .take()
}

pub(super) fn coursework_incoming() -> SelectStatement {
    Query::select()
        .columns([("m", "dispute"), ("m", "resolution")])
        .expr_as(
            Expr::case(
                Expr::col(("m", "approved")).and(
                    Expr::col(("m", "dispute"))
                        .is_null()
                        .or(Expr::col(("m", "resolution")).is_not_null()),
                ),
                Expr::col(("m", "feedback")),
            ),
            "feedback",
        )
        .expr_as(
            Expr::case(
                Expr::col(("m", "approved")).and(
                    Expr::col(("m", "dispute"))
                        .is_null()
                        .or(Expr::col(("m", "resolution")).is_not_null()),
                ),
                Expr::col(("m", "scores")),
            ),
            "scores",
        )
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "coursework_rounds"),
            "rd",
            Expr::col(("rd", "round_number"))
                .equals(("s", "round_id"))
                .and(Expr::col(("rd", "stage")).eq("released")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_matches"),
            "m",
            Expr::col(("m", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("m", "round_number")).equals(("s", "round_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_entries"),
            "a",
            Expr::col(("a", "id"))
                .equals(("m", "author_entry"))
                .and(Expr::col(("a", "user_id")).eq(uid())),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_entries"),
            "r",
            Expr::col(("r", "id")).equals(("m", "reviewer_entry")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "coursework_roster"),
            "p",
            Expr::col(("p", "user_id")).equals(("r", "user_id")),
        )
        .and_where(Expr::col(("s", "learner")))
        .and_where(Expr::col(("m", "approved")).or(Expr::col(("m", "dispute")).is_not_null()))
        .take()
}

pub(super) fn coursework_moderation() -> SelectStatement {
    Query::select()
        .columns([
            ("m", "id"),
            ("m", "feedback"),
            ("m", "scores"),
            ("m", "approved"),
            ("m", "dispute"),
            ("m", "resolution"),
        ])
        .from_as(("private", "coursework_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_matches"),
            "m",
            Expr::col(("m", "run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("m", "round_number")).equals(("s", "round_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_entries"),
            "a",
            Expr::col(("a", "id")).equals(("m", "author_entry")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "coursework_roster"),
            "p",
            Expr::col(("p", "user_id")).equals(("a", "user_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_peer_entries"),
            "r",
            Expr::col(("r", "id")).equals(("m", "reviewer_entry")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "coursework_roster"),
            "q",
            Expr::col(("q", "user_id")).equals(("r", "user_id")),
        )
        .and_where(Expr::col(("s", "staff")))
        .and_where(Expr::col(("m", "feedback")).is_not_null())
        .take()
}

fn scalar(relation: &'static str, column: &'static str) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(column)
                .from(("private", relation))
                .take()
                .into(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn coursework_reads_keep_actor_and_peer_privacy_fences() {
        let scope = coursework_scope().to_string(PostgresQueryBuilder);
        assert!(scope.contains("work_assignment"));
        assert!(scope.contains("learner"));

        let files = coursework_files().to_string(PostgresQueryBuilder);
        assert!(files.contains("learning_file_fences"));
        assert!(files.contains(r#""d"."owner_id" = (SELECT auth.uid())"#));
        assert!(files.contains("coursework_roster"));
        let attempts = coursework_attempts().to_string(PostgresQueryBuilder);
        assert!(attempts.contains(r#"AS "team_title""#));

        let reviews = coursework_reviews().to_string(PostgresQueryBuilder);
        assert!(reviews.contains("private_note"));
        assert!(reviews.contains("draft"));

        let moderation = coursework_moderation().to_string(PostgresQueryBuilder);
        assert!(moderation.contains("feedback"));
        assert!(moderation.contains("coursework_roster"));
    }
}
