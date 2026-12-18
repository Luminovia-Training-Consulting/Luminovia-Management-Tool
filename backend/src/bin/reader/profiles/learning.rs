//! Learning topic and course facts for visible profile routes.
use crate::{commands::uid, reader_scope};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

pub(super) fn profiles_topics() -> SelectStatement {
    let client_visible = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "dashboard_memberships"))
            .take(),
    )
    .and(Func::coalesce([
        Expr::col(("v", "topics_visible")),
        Expr::val(true),
    ]));
    let allowed =
        Expr::col(("a", "id"))
            .eq(uid())
            .or(Expr::case(Expr::col(("a", "client")), client_visible)
                .finally(reader_scope::grant("qualifications.verify")));
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "label_de"),
            ("t", "label_en"),
            ("t", "kind"),
            ("l", "verified"),
            ("l", "valid_until"),
        ])
        .from_as(("private", "profiles_target"), "a")
        .join_as(
            InnerJoin,
            ("public", "lecturer_topics"),
            "l",
            Expr::col(("l", "user_id")).equals(("a", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("l", "topic_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "staff_contact_visibility"),
            "v",
            Expr::col(("v", "user_id")).equals(("a", "id")),
        )
        .and_where(Expr::col(("a", "path")).eq("/rpc/person_profile"))
        .and_where(allowed)
        .take()
}

pub(super) fn profiles_courses() -> SelectStatement {
    let course_manager = reader_scope::grant("courses.manage");
    let enrollment = Expr::col(("e", "user_id")).is_not_null();
    let can_open_lecturer = reader_scope::teaching_role()
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "jobs"), "h")
                .join_as(
                    InnerJoin,
                    ("public", "job_claims"),
                    "k",
                    Expr::col(("k", "job_id")).equals(("h", "id")),
                )
                .and_where(Expr::col(("h", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("k", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("k", "status")).eq("confirmed"))
                .take(),
        ))
        .and(
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", "company_lecturer_blocks"), "b")
                    .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                    .and_where(Expr::col(("b", "lecturer_id")).eq(uid()))
                    .and_where(Expr::col(("b", "blocked")))
                    .take(),
            )
            .not(),
        );
    let can_open = enrollment
        .clone()
        .or(course_manager)
        .or(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_lms_clients"), "x")
                .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        ))
        .or(can_open_lecturer);
    let client_access = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "dashboard_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    );
    let participant_access = enrollment
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq("participant"))
                .take(),
        ))
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_participant_memberships"), "m")
                .and_where(Expr::col(("m", "user_id")).eq(uid()))
                .and_where(Expr::col(("m", "status")).eq("active"))
                .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        ));
    let management = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").is_in(["jobs.manage", "courses.manage"]))
            .take(),
    );
    let other_access = Expr::col(("a", "moderator"))
        .or(management)
        .or(participant_access);

    Query::select()
        .columns([
            ("r", "id"),
            ("r", "template_id"),
            ("t", "title"),
            ("r", "time_zone"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .expr_as(can_open, "can_open")
        .from_as(("private", "profiles_target"), "a")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "lecturer_id"))
                .equals(("a", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id")).equals(("c", "id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "user_id")).eq(uid()))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .and_where(Expr::col(("a", "path")).eq("/rpc/profile_courses"))
        .and_where(
            Expr::col(("a", "id")).eq(uid()).or(Expr::case(
                Expr::col(("a", "client")),
                client_access,
            )
            .finally(other_access)),
        )
        .take()
}

pub(super) fn profiles_course_topics() -> SelectStatement {
    let courses = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "profiles_courses"), "r")
            .and_where(Expr::col(("r", "template_id")).equals(("c", "template_id")))
            .take(),
    );
    Query::select()
        .columns([("c", "template_id"), ("t", "id")])
        .from_as(("public", "course_template_topics"), "c")
        .join_as(
            InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("c", "topic_id")),
        )
        .and_where(courses)
        .take()
}

#[test]
fn profile_learning_views_keep_route_access_and_projection_order() {
    use sea_query::PostgresQueryBuilder;
    let topics = profiles_topics().to_string(PostgresQueryBuilder);
    let courses = profiles_courses().to_string(PostgresQueryBuilder);
    let course_topics = profiles_course_topics().to_string(PostgresQueryBuilder);
    assert!(topics.contains("/rpc/person_profile"));
    assert!(topics.contains("qualifications.verify"));
    assert!(topics.contains("topics_visible"));
    assert!(courses.contains("/rpc/profile_courses"));
    assert!(courses.contains("company_lecturer_blocks"));
    assert!(!courses.contains("profile_premium"));
    assert!(courses.contains("courses.manage"));
    assert!(course_topics.contains("profiles_courses"));
    assert!(
        course_topics.find(r#""c"."template_id""#).unwrap()
            < course_topics.find(r#""t"."id""#).unwrap()
    );
}
