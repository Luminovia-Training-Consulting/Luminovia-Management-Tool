//! Only course scores for current company memberships. No author identities
//! or free text are present in the company feedback projection.
use super::Projection;
mod profile {
    use crate::commands::uid;
    use crate::reader_scope::grant;
    use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    fn col(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn exists(schema: &'static str, table: &'static str, predicate: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from((schema, table))
                .and_where(predicate)
                .take(),
        )
    }
    fn role(name: &'static str) -> Expr {
        exists("private", "reader_roles", Expr::col("role").eq(name))
    }
    const STAFF: [&str; 5] = [
        "lecturer",
        "senior_lecturer",
        "admin",
        "owner",
        "management",
    ];

    pub(super) fn profile_premium() -> SelectStatement {
        Query::select()
            .column(("o", "id"))
            .from_as(("public", "organisations"), "o")
            .join_as(
                InnerJoin,
                ("private", "company_premium_settings"),
                "s",
                col("s", "organisation_id").equals(("o", "id")),
            )
            .join_as(
                CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(col("o", "archived_at").is_null())
            .and_where(col("s", "enabled"))
            .and_where(col("s", "activation"))
            .and_where(col("i", "edition").ne("internal").or(col("i", "enabled")))
            .take()
    }
    pub(super) fn profile_history() -> SelectStatement {
        let foreign = Query::select()
            .expr(1)
            .from_as(("private", "reader_job_links"), "k")
            .and_where(col("k", "job_id").equals(("c", "job_id")))
            .and_where(col("k", "organisation_id").ne(col("m", "organisation_id")))
            .take();
        Query::select()
            .column(("c", "lecturer_id"))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                InnerJoin,
                ("private", "feedback_people"),
                "p",
                col("p", "id").equals(("c", "lecturer_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "reader_job_owners"),
                "o",
                col("o", "job_id").equals(("c", "job_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "claim_revenue_ledger"),
                "l",
                col("l", "claim_id").equals(("c", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                col("m", "organisation_id").eq(Func::coalesce([
                    col("o", "organisation_id"),
                    col("l", "organisation_id"),
                ])),
            )
            .and_where(col("c", "status").is_in(["confirmed", "cancelled"]))
            .and_where(
                col("l", "organisation_id")
                    .is_null()
                    .or(col("l", "organisation_id").equals(("m", "organisation_id"))),
            )
            .and_where(Expr::exists(foreign).not())
            .take()
    }
    pub(super) fn profile_people() -> SelectStatement {
        let subject_role = |roles| {
            exists(
                "public",
                "user_roles",
                Expr::col("user_id").equals(("p", "id")).and(roles),
            )
        };
        let history = exists(
            "private",
            "profile_history",
            Expr::col("lecturer_id").equals(("p", "id")),
        );
        let client = role("client");
        let actor_staff = exists("private", "reader_roles", Expr::col("role").is_in(STAFF));
        Query::select()
            .column(("p", "id"))
            .from_as(("public", "profiles"), "p")
            .and_where(
                col("p", "id").eq(uid()).or(col("p", "active")
                    .and(subject_role(Expr::col("role").eq("client")).not())
                    .and(
                        client.clone().and(history).or(client
                            .not()
                            .and(actor_staff)
                            .and(subject_role(Expr::col("role").is_in(STAFF)))),
                    )),
            )
            .take()
    }
    pub(super) fn profile_reviews() -> SelectStatement {
        let mine = col("v", "reviewer_id").eq(uid());
        let moderator = grant("reviews.manage");
        let identifiable = mine.clone().or(moderator.clone());
        let participant = Query::select()
            .expr(1)
            .from_as(("private", "company_participant_memberships"), "m")
            .join_as(
                InnerJoin,
                ("public", "course_enrolments"),
                "c",
                col("c", "user_id").equals(("m", "user_id")),
            )
            .and_where(col("m", "user_id").eq(uid()))
            .and_where(col("m", "status").eq("active"))
            .and_where(col("m", "organisation_id").equals(("r", "organisation_id")))
            .and_where(col("c", "course_run_id").equals(("r", "id")))
            .and_where(col("c", "status").is_in(["enrolled", "completed"]))
            .and_where(role("participant"))
            .take();
        Query::select()
            .columns([
                ("v", "lecturer_id"),
                ("v", "id"),
                ("v", "course_run_id"),
                ("v", "created_at"),
                ("v", "updated_at"),
                ("v", "rating"),
                ("v", "comment"),
                ("v", "version"),
            ])
            .expr_as(mine, "mine")
            .expr_as(Expr::val(false), "hidden")
            .columns([
                ("v", "deleted_at"),
                ("r", "organisation_id"),
                ("t", "title"),
                ("e", "status"),
            ])
            .expr_as(moderator, "moderator")
            .expr_as(
                Expr::case(identifiable.clone(), col("v", "reviewer_id")),
                "reviewer_id",
            )
            .expr_as(
                Expr::case(identifiable, col("v", "moderation_reason")),
                "reason",
            )
            .expr_as(
                exists(
                    "private",
                    "profile_premium",
                    Expr::col("id").equals(("r", "organisation_id")),
                ),
                "premium",
            )
            .expr_as(role("client"), "client")
            .expr_as(
                exists(
                    "private",
                    "dashboard_memberships",
                    Expr::col("organisation_id").equals(("r", "organisation_id")),
                ),
                "member",
            )
            .expr_as(
                exists(
                    "private",
                    "reader_grants",
                    Expr::col("permission").is_in([
                        "jobs.manage",
                        "courses.manage",
                        "reviews.manage",
                    ]),
                ),
                "staff",
            )
            .expr_as(Expr::exists(participant), "participant")
            .expr_as(col("v", "lecturer_id").eq(uid()), "own_profile")
            .from_as(("public", "course_reviews"), "v")
            .join_as(
                InnerJoin,
                ("private", "profile_people"),
                "p",
                col("p", "id").equals(("v", "lecturer_id")),
            )
            .join_as(
                LeftJoin,
                ("public", "course_runs"),
                "r",
                col("r", "id").equals(("v", "course_run_id")),
            )
            .join_as(
                LeftJoin,
                ("public", "course_templates"),
                "t",
                col("t", "id").equals(("r", "template_id")),
            )
            .join_as(
                LeftJoin,
                ("public", "course_enrolments"),
                "e",
                col("e", "course_run_id")
                    .equals(("r", "id"))
                    .and(col("e", "user_id").equals(("v", "reviewer_id"))),
            )
            .take()
    }
}
mod scope {
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn reader_fenced_runs() -> SelectStatement {
        let active = Expr::col(("op", "status")).ne("completed").and(
            Expr::col(("op", "kind"))
                .eq("organisation")
                .and(Expr::col(("op", "target_id")).equals(("r", "organisation_id")))
                .or(Expr::col(("op", "kind"))
                    .eq("course_template")
                    .and(Expr::col(("op", "target_id")).equals(("r", "template_id")))),
        );
        Query::select()
            .column(("r", "id"))
            .from_as(("public", "course_runs"), "r")
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "deletion_operations"), "op")
                    .and_where(
                        Expr::col(("op", "kind"))
                            .eq("course_run")
                            .and(Expr::col(("op", "target_id")).equals(("r", "id")))
                            .or(active),
                    )
                    .take(),
            ))
            .take()
    }

    pub(super) fn feedback_people() -> SelectStatement {
        Query::select()
            .columns([("p", "id"), ("p", "display_name")])
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "dashboard_memberships"))
                    .take(),
            ))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("public", "user_roles"))
                    .and_where(
                        Expr::col("user_id")
                            .equals(("p", "id"))
                            .and(Expr::col("role").is_in(["lecturer", "senior_lecturer"])),
                    )
                    .take(),
            ))
            .take()
    }

    pub(super) fn feedback_topics() -> SelectStatement {
        Query::select()
        .columns([
            ("q", "user_id"),
            ("t", "id"),
            ("t", "label_de"),
            ("t", "label_en"),
            ("q", "valid_until"),
        ])
        .from_as(("public", "lecturer_topics"), "q")
        .join_as(
            JoinType::InnerJoin,
            ("private", "feedback_people"),
            "p",
            Expr::col(("p", "id")).equals(("q", "user_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("q", "topic_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "staff_contact_visibility"),
            "v",
            Expr::col(("v", "user_id")).equals(("q", "user_id")),
        )
        .and_where(Expr::col(("q", "verified")))
        .and_where(
            Expr::col(("q", "user_id"))
                .eq(uid())
                .or(Expr::col(("v", "topics_visible")).binary(sea_query::BinOper::IsNot, false)),
        )
        .take()
    }

    pub(super) fn feedback_delivery() -> SelectStatement {
        let mut first = Query::select()
            .columns([("a", "lecturer_id")])
            .expr_as(Expr::col(("s", "actual_start")), "starts_at")
            .expr_as(Expr::col(("s", "actual_end")), "ends_at")
            .column(("t", "break_minutes"))
            .from_as(("public", "assignment_sessions"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "feedback_people"),
                "p",
                Expr::col(("p", "id")).equals(("a", "lecturer_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "delivery_records"),
                "r",
                Expr::col(("r", "session_id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("r", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "delivery_submissions"),
                "s",
                Expr::col(("s", "id"))
                    .equals(("r", "latest_submission_id"))
                    .and(
                        Expr::col(("s", "session_id"))
                            .equals(("a", "id"))
                            .and(Expr::col(("s", "lecturer_id")).equals(("a", "lecturer_id"))),
                    ),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "teaching_timesheets"),
                "t",
                Expr::col(("t", "session_id")).equals(("a", "id")).and(
                    Expr::col(("t", "lecturer_id"))
                        .equals(("a", "lecturer_id"))
                        .and(Expr::col(("t", "state")).eq("approved"))
                        .and(
                            Expr::col(("t", "starts_at"))
                                .equals(("s", "actual_start"))
                                .and(Expr::col(("t", "ends_at")).equals(("s", "actual_end"))),
                        ),
                ),
            )
            .take();
        let second = Query::select()
            .columns([
                ("t", "lecturer_id"),
                ("t", "starts_at"),
                ("t", "ends_at"),
                ("t", "break_minutes"),
            ])
            .from_as(("private", "teaching_timesheets"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("private", "feedback_people"),
                "p",
                Expr::col(("p", "id")).equals(("t", "lecturer_id")),
            )
            .and_where(Expr::col(("t", "state")).eq("approved"))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "delivery_records"), "r")
                        .and_where(Expr::col(("r", "session_id")).equals(("t", "session_id")))
                        .take(),
                )
                .not(),
            )
            .take();
        first.union(sea_query::UnionType::All, second).take()
    }

    pub(super) fn feedback_runs() -> SelectStatement {
        Query::select()
            .expr(Expr::col(("r", "id")))
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_fenced_runs"), "f")
                        .and_where(Expr::col(("f", "id")).equals(("r", "id")))
                        .take(),
                )
                .not(),
            )
            .take()
    }

    pub(super) fn feedback_scores() -> SelectStatement {
        let mut first = Query::select()
            .columns([("e", "id")])
            .expr_as(Expr::col(("e", "subject_id")), "lecturer_id")
            .columns([("e", "run_id"), ("e", "rater_role"), ("e", "score")])
            .from_as(("private", "course_evaluations"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "feedback_runs"),
                "r",
                Expr::col(("r", "id")).equals(("e", "run_id")),
            )
            .and_where(Expr::col(("e", "subject_kind")).eq("lecturer"))
            .take();
        let prior = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_evaluations"), "e")
            .and_where(Expr::col(("e", "run_id")).equals(("v", "course_run_id")))
            .and_where(Expr::col(("e", "user_id")).equals(("v", "reviewer_id")))
            .and_where(Expr::col(("e", "rater_role")).eq("learner"))
            .and_where(Expr::col(("e", "subject_kind")).eq("lecturer"))
            .and_where(Expr::col(("e", "subject_id")).equals(("v", "lecturer_id")))
            .take();
        let second = Query::select()
            .columns([("v", "id"), ("v", "lecturer_id"), ("v", "course_run_id")])
            .expr_as(Expr::val("learner"), "rater_role")
            .expr_as(Expr::col(("v", "rating")), "score")
            .from_as(("public", "course_reviews"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("private", "feedback_runs"),
                "r",
                Expr::col(("r", "id")).equals(("v", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_enrolments"),
                "c",
                Expr::col(("c", "course_run_id"))
                    .equals(("v", "course_run_id"))
                    .and(
                        Expr::col(("c", "user_id"))
                            .equals(("v", "reviewer_id"))
                            .and(Expr::col(("c", "status")).eq("completed")),
                    ),
            )
            .and_where(Expr::col(("v", "deleted_at")).is_null())
            .and_where(Expr::exists(prior).not())
            .take();
        first.union(sea_query::UnionType::All, second).take()
    }

    pub(super) fn feedback_sessions() -> SelectStatement {
        Query::select()
            .columns([("s", "course_run_id"), ("s", "ends_at")])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "feedback_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_fenced_runs", scope::reader_fenced_runs()),
    built_view!("feedback_people", scope::feedback_people()),
    built_view!("feedback_topics", scope::feedback_topics()),
    built_view!("feedback_delivery", scope::feedback_delivery()),
    built_view!("feedback_runs", scope::feedback_runs()),
    built_view!("feedback_scores", scope::feedback_scores()),
    built_view!("feedback_sessions", scope::feedback_sessions()),
    built_view!("profile_premium", profile::profile_premium()),
    built_view!("profile_history", profile::profile_history()),
    built_view!("profile_people", profile::profile_people()),
    built_view!("profile_reviews", profile::profile_reviews()),
];

#[test]
fn feedback_keeps_topics_visible_by_default_and_masks_review_identity() {
    use sea_query::PostgresQueryBuilder;
    let topics = scope::feedback_topics().to_string(PostgresQueryBuilder);
    assert!(topics.contains(r#""v"."topics_visible" IS NOT FALSE"#));
    let reviews = profile::profile_reviews().to_string(PostgresQueryBuilder);
    for (field, alias) in [
        ("reviewer_id", "reviewer_id"),
        ("moderation_reason", "reason"),
    ] {
        let suffix = format!(r#" THEN "v"."{field}" END) AS "{alias}""#);
        let (prefix, _) = reviews.split_once(&suffix).expect("masked review column");
        let (_, gate) = prefix
            .rsplit_once("CASE WHEN ")
            .expect("conditional disclosure");
        assert!(gate.starts_with(r#"("v"."reviewer_id" = (SELECT auth.uid()) OR EXISTS("#));
        assert!(gate.ends_with(
            r#"FROM "private"."reader_grants" WHERE "permission" = 'reviews.manage'))"#
        ));
    }
}
