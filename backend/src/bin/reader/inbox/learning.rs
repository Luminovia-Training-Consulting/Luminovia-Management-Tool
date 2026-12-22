//! Course-linked notices inherit the current actor's run membership.
//! Never expose message bodies or assessment results in these projections.
use super::Projection;
use crate::commands::uid;
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
};
mod events {
    use crate::{commands::uid, reader_scope::grant};
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement, UnionType};

    fn event(
        source: &'static str,
        id: Expr,
        run: Expr,
        related: Option<Expr>,
        flag: Option<Expr>,
        title: Option<Expr>,
    ) -> SelectStatement {
        let null = |ty: &'static str| Expr::val(None::<String>).cast_as(ty);
        Query::select()
            .expr_as(Expr::val(source), "source")
            .expr_as(id, "id")
            .expr_as(run, "run_id")
            .expr_as(related.unwrap_or_else(|| null("uuid")), "related")
            .expr_as(flag.unwrap_or_else(|| null("boolean")), "flag")
            .expr_as(title.unwrap_or_else(|| null("text")), "title")
            .take()
    }
    pub(super) fn all() -> SelectStatement {
        let mut attendance = event(
            "attendance",
            Expr::col(("s", "id")),
            Expr::col(("s", "course_run_id")),
            None,
            None,
            None,
        );
        attendance
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                InnerJoin,
                ("private", "course_attendance"),
                "a",
                Expr::col(("a", "session_id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("a", "user_id")).eq(uid())),
            );
        let quiz = event(
            "quiz",
            Expr::col(("q", "run_id")),
            Expr::col(("q", "run_id")),
            None,
            None,
            None,
        )
        .from_as(("private", "course_quizzes"), "q")
        .join_as(
            InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id"))
                .equals(("q", "run_id"))
                .and(Expr::col(("v", "version")).equals(("q", "version")))
                .and(Expr::col(("v", "published"))),
        )
        .take();
        let source = |kind: &'static str, table: &'static str, related, flag, title| {
            event(
                kind,
                Expr::col("id"),
                Expr::col("run_id"),
                related,
                flag,
                title,
            )
            .from(("private", table))
            .take()
        };
        for branch in [
            source(
                "completion",
                "course_completion_records",
                None,
                Some(Expr::col("revoked_at").is_null()),
                None,
            )
            .and_where(Expr::col("user_id").eq(uid()))
            .take(),
            quiz,
            source(
                "preparation",
                "course_preparation_items",
                None,
                Some(Expr::col("client_visible")),
                None,
            ),
            source(
                "question",
                "course_questions",
                None,
                Some(Expr::col("author_id").eq(uid())),
                None,
            ),
            source(
                "assignment",
                "notice_assignments",
                None,
                None,
                Some(Expr::col("title")),
            ),
            source(
                "feedback",
                "notice_feedback",
                Some(Expr::col("assignment_id")),
                None,
                None,
            ),
            source(
                "file",
                "notice_course_files",
                None,
                Some(Expr::col("category").eq("material")),
                None,
            ),
        ] {
            attendance.union(UnionType::All, branch);
        }
        attendance
    }

    pub(super) fn visible() -> SelectStatement {
        let receipt = Query::select()
            .expr(1)
            .from_as(("private", "notice_items"), "n")
            .and_where(Expr::col(("n", "resource_id")).equals(("e", "id")))
            .take();
        Query::select()
            .columns(
                ["source", "id", "run_id", "related", "flag", "title"].map(|field| ("e", field)),
            )
            .from_as(("private", "notice_course_events"), "e")
            .join_as(
                InnerJoin,
                ("private", "notice_runs"),
                "r",
                Expr::col(("r", "id")).equals(("e", "run_id")),
            )
            .and_where(Expr::exists(receipt))
            .take()
    }
    pub(super) fn start() -> SelectStatement {
        Query::select()
            .columns([("n", "id"), ("t", "title")])
            .expr_as(Expr::col(("r", "id")), "run_id")
            .from_as(("private", "notice_items"), "n")
            .join_as(
                InnerJoin,
                ("private", "course_start_alerts"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("n", "resource_id"))
                    .and(Expr::col(("a", "stage")).equals(("n", "kind"))),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("a", "course_run_id"))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .and_where(grant("courses.manage"))
            .take()
    }
    #[test]
    fn eight_sources_require_both_visible_run_and_receipt() {
        use sea_query::PostgresQueryBuilder;
        assert_eq!(
            all()
                .to_string(PostgresQueryBuilder)
                .matches("UNION ALL")
                .count(),
            7
        );
        let sql = visible().to_string(PostgresQueryBuilder);
        assert!(sql.contains("notice_runs") && sql.contains("notice_items"));
    }
}
pub(crate) const LEARNING: &[Projection] = &[
    built_view!("notice_runs", runs()),
    built_view!("notice_chats", chats()),
    built_view!("notice_assignments", assignments()),
    built_view!("notice_feedback", feedback()),
    built_view!("notice_grade_releases", grades()),
    built_view!("notice_course_files", notice_course_files()),
    built_view!("notice_course_events", events::all()),
    built_view!("notice_run_events", events::visible()),
    built_view!("notice_start", events::start()),
];

fn runs() -> SelectStatement {
    let enrolled = Query::select()
        .expr(1)
        .from_as(("public", "course_enrolments"), "e")
        .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("e", "user_id")).equals(("u", "id")))
        .and_where(Expr::col(("e", "status")).eq("enrolled"))
        .take();
    let premium = Query::select()
        .expr(1)
        .from(("private", "profile_premium"))
        .and_where(Expr::col("id").equals(("o", "id")))
        .take();
    let external = Expr::col(("i", "edition")).ne("internal");
    let licensed = Expr::col(("i", "licensed_release"))
        .equals(("i", "installed_release"))
        .and(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")));
    let standard = external
        .clone()
        .and(Expr::from(Func::coalesce([licensed, Expr::val(false)])).not());
    let fenced = Query::select()
        .expr(1)
        .from(("private", "reader_fenced_runs"))
        .and_where(Expr::col("id").equals(("r", "id")))
        .take();
    Query::select()
        .columns([
            ("r", "id"),
            ("t", "title"),
            ("s", "manager"),
            ("s", "teacher"),
            ("s", "client"),
            ("s", "learner"),
        ])
        .expr_as(
            Expr::col(("u", "email_confirmed_at")).is_not_null(),
            "verified",
        )
        .column(("i", "edition"))
        .expr_as(Expr::exists(enrolled), "enrolled")
        .expr_as(Expr::exists(premium), "premium")
        .expr_as(standard, "standard_only")
        .from_as(("private", "delivery_scope"), "s")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).eq(uid()),
        )
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("s", "manager"))
                .or(Expr::col(("s", "teacher")))
                .or(Expr::col(("s", "client")))
                .or(Expr::col(("s", "learner"))),
        )
        .and_where(external.or(Expr::col(("i", "enabled"))))
        .and_where(Expr::exists(fenced).not())
        .take()
}

fn chats() -> SelectStatement {
    let task = Query::select()
        .expr(1)
        .from(("private", "reader_task_rooms"))
        .and_where(Expr::col("id").equals(("room", "id")))
        .take();
    let internal = Expr::col(("a", "edition")).eq("internal");
    let participant = Expr::col(("a", "participant"));
    let learner = Expr::col(("r", "learner"));
    let task_room = internal
        .clone()
        .and(participant.clone().not())
        .and(Expr::exists(task));
    let premium = internal
        .and(participant)
        .and(learner.clone())
        .and(Expr::col(("r", "premium")));
    let academy = Expr::col(("a", "edition"))
        .ne("internal")
        .and(Expr::col(("r", "standard_only")).not())
        .and(
            Expr::col(("r", "manager"))
                .or(Expr::col(("r", "teacher")))
                .or(learner.and(Expr::col(("r", "verified")))),
        );
    let course_room = Expr::col(("r", "id"))
        .is_not_null()
        .and(premium.or(academy));
    Query::select()
        .columns([("n", "id"), ("m", "room_id"), ("room", "title")])
        .expr_as(Expr::col(("r", "id")), "run_id")
        .expr_as(Expr::col(("r", "title")), "course")
        .columns([
            ("r", "premium"),
            ("r", "standard_only"),
            ("r", "learner"),
            ("r", "verified"),
            ("r", "teacher"),
            ("r", "manager"),
            ("a", "edition"),
            ("a", "participant"),
        ])
        .from_as(("private", "notice_items"), "n")
        .join_as(
            InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "id"))
                .equals(("n", "resource_id"))
                .and(Expr::col(("m", "deleted_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "chat_rooms"),
            "room",
            Expr::col(("room", "id")).equals(("m", "room_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "chat_members"),
            "member",
            Expr::col(("member", "room_id"))
                .equals(("room", "id"))
                .and(Expr::col(("member", "user_id")).eq(uid()))
                .and(Expr::col(("member", "removed_at")).is_null()),
        )
        .join_as(CrossJoin, ("private", "notice_actor"), "a", Expr::val(true))
        .join_as(
            LeftJoin,
            ("private", "notice_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("room", "course_run_id"))
                .and(Expr::col(("room", "kind")).eq("participant_course")),
        )
        .and_where(Expr::col(("n", "kind")).eq("chat_message"))
        .and_where(task_room.or(course_room))
        .take()
}

fn assignments() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "run_id"), ("d", "title")])
        .from_as(("private", "course_assignments"), "a")
        .join_as(
            InnerJoin,
            ("private", "course_assignment_definitions"),
            "d",
            Expr::col(("d", "assignment_id"))
                .equals(("a", "id"))
                .and(Expr::col(("d", "version")).equals(("a", "published_version"))),
        )
        .join_as(
            InnerJoin,
            ("private", "notice_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "run_id"))
                .and(Expr::col(("r", "learner"))),
        )
        .take()
}

fn feedback() -> SelectStatement {
    let own = Expr::col(("t", "team_id"))
        .is_null()
        .and(Expr::col(("t", "user_id")).eq(uid()));
    let team = Query::select()
        .expr(1)
        .from_as(("private", "course_assignment_team_members"), "m")
        .and_where(Expr::col(("m", "team_id")).equals(("t", "team_id")))
        .and_where(Expr::col(("m", "assignment_id")).equals(("a", "id")))
        .and_where(Expr::col(("m", "user_id")).eq(uid()))
        .take();
    let review = Query::select()
        .expr(1)
        .from_as(("private", "course_assignment_reviews"), "review")
        .and_where(Expr::col(("review", "attempt_id")).equals(("t", "id")))
        .and_where(Expr::col(("review", "state")).ne("draft"))
        .take();
    Query::select()
        .column(("t", "id"))
        .expr_as(Expr::col(("a", "id")), "assignment_id")
        .column(("a", "run_id"))
        .from_as(("private", "course_assignment_attempts"), "t")
        .join_as(
            InnerJoin,
            ("private", "notice_assignments"),
            "a",
            Expr::col(("a", "id")).equals(("t", "assignment_id")),
        )
        .and_where(own.or(Expr::exists(team)))
        .and_where(Expr::exists(review))
        .take()
}

fn grades() -> SelectStatement {
    let weighted = Query::select()
        .expr(1)
        .from_as(("private", "course_weighted_releases"), "w")
        .and_where(Expr::col(("w", "run_id")).equals(("r", "id")))
        .and_where(Expr::col(("w", "user_id")).eq(uid()))
        .take();
    Query::select()
        .column(("r", "id"))
        .expr_as(Expr::exists(weighted), "weighted")
        .expr_as(Expr::col(("g", "exam_revision")), "revision")
        .column(("g", "released_at"))
        .expr_as(Expr::col(("g", "revision")), "review_revision")
        .from_as(("private", "notice_runs"), "r")
        .join_as(
            LeftJoin,
            ("private", "course_text_exam_reviews"),
            "g",
            Expr::col(("g", "run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("g", "learner_id")).eq(uid()))
                .and(Expr::col(("g", "released_at")).is_not_null()),
        )
        .and_where(Expr::col(("r", "learner")))
        .take()
}

#[test]
fn feedback_requires_matching_team_and_published_review() {
    let sql = feedback().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#""m"."assignment_id" = "a"."id""#));
    assert!(sql.contains(r#""m"."team_id" = "t"."team_id""#));
    assert!(sql.contains(r#""review"."state" <> 'draft'"#));
}
fn notice_course_files() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};
    let audience = Expr::col(("r", "manager"))
        .or(Expr::col(("r", "teacher")))
        .or(Expr::col(("f", "audience")).eq("all"))
        .or(Expr::col(("r", "client")).and(Expr::col(("f", "audience")).eq("client")))
        .or(Expr::col(("r", "learner")).and(Expr::col(("f", "audience")).eq("participants")));
    let attendance = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_attendance_evidence"), "e")
        .and_where(
            Expr::col(("e", "version_id"))
                .equals(("v", "id"))
                .or(Expr::col(("e", "resource_id")).equals(("f", "id"))),
        )
        .take();
    let deleting = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_operations"), "op")
        .and_where(
            Expr::col(("op", "kind"))
                .eq("document")
                .and(Expr::col(("op", "target_id")).equals(("d", "id")))
                .or(Expr::col(("op", "status")).ne("completed").and(
                    Expr::col(("op", "target_id")).is_in(
                        [
                            ("d", "owner_id"),
                            ("d", "uploaded_by"),
                            ("d", "job_id"),
                            ("d", "room_id"),
                            ("f", "id"),
                        ]
                        .map(Expr::col),
                    ),
                )),
        )
        .take();
    let storage = Query::select()
        .expr(Expr::val(1))
        .from(("private", "deletion_storage_fences"))
        .and_where(Expr::col("path").equals(("v", "object_path")))
        .and_where(Expr::col("bucket").is_in(["portal-clean", "portal-quarantine"]))
        .take();
    Query::select()
        .columns([
            ("f", "id"),
            ("f", "run_id"),
            ("f", "audience"),
            ("f", "category"),
        ])
        .from_as(("private", "course_resources"), "f")
        .join_as(
            InnerJoin,
            ("private", "notice_runs"),
            "r",
            Expr::col(("r", "id")).equals(("f", "run_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("f", "version_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null())
                .and(Expr::col(("d", "kind")).eq("material"))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .and_where(Expr::col(("f", "removed_at")).is_null())
        .and_where(audience)
        .and_where(Expr::exists(attendance).not())
        .and_where(crate::outline_dao::outside_exam_and_attendance())
        .and_where(crate::file_receipts::outside_support_and_billing())
        .and_where(Expr::exists(deleting).not())
        .and_where(Expr::exists(storage).not())
        .take()
}
