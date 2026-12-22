//! Course membership and version-scoped persistence for evaluations and reviews.
use super::Projection;
mod people {
    use crate::commands::uid;
    use sea_query::JoinType::{InnerJoin, LeftJoin};
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn evaluation_participants() -> SelectStatement {
        let participant = Expr::exists(
            Query::select()
                .expr(1)
                .from(("public", "user_roles"))
                .and_where(Expr::col("user_id").equals(("p", "id")))
                .and_where(Expr::col("role").eq("participant"))
                .take(),
        );
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([("p", "id"), ("p", "display_name")])
            .from_as(("private", "evaluation_courses"), "r")
            .join_as(
                InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                LeftJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "organisation_id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("m", "user_id")).equals(("p", "id"))),
            )
            .and_where(
                Expr::col(("r", "manager"))
                    .or(Expr::col(("r", "teacher")))
                    .or(Expr::col(("r", "client")))
                    .or(Expr::col(("p", "id")).eq(uid())),
            )
            .and_where(
                Expr::col(("m", "user_id"))
                    .is_null()
                    .or(Expr::col(("m", "status")).eq("active")),
            )
            .and_where(participant)
            .take()
    }
    pub(super) fn evaluation_classes() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([("c", "id"), ("c", "name")])
            .from_as(("private", "evaluation_courses"), "r")
            .join_as(
                InnerJoin,
                ("private", "course_class_assignments"),
                "a",
                Expr::col(("a", "course_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("a", "organisation_id")).equals(("r", "organisation_id"))),
            )
            .join_as(
                InnerJoin,
                ("private", "course_classes"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("a", "class_id"))
                    .and(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id"))),
            )
            .take()
    }
    pub(super) fn evaluation_ratings() -> SelectStatement {
        let subject = Expr::col(("e", "subject_kind"));
        let manager = Expr::col(("r", "manager"));
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "run_id"),
                ("e", "rater_role"),
                ("e", "subject_kind"),
                ("e", "subject_id"),
                ("e", "score"),
            ])
            .expr_as(Expr::col(("e", "user_id")).eq(uid()), "mine")
            .columns([("e", "version"), ("e", "comment"), ("p", "display_name")])
            .expr_as(Expr::col(("o", "name")), "company")
            .expr_as(Expr::col(("c", "name")), "class")
            .from_as(("private", "course_evaluations"), "e")
            .join_as(
                InnerJoin,
                ("private", "evaluation_courses"),
                "r",
                Expr::col(("r", "id")).equals(("e", "run_id")),
            )
            .join_as(
                LeftJoin,
                ("public", "profiles"),
                "p",
                manager
                    .clone()
                    .and(subject.clone().is_in(["lecturer", "participant"]))
                    .and(Expr::col(("p", "id")).equals(("e", "subject_id"))),
            )
            .join_as(
                LeftJoin,
                ("public", "organisations"),
                "o",
                manager
                    .clone()
                    .and(subject.clone().eq("company"))
                    .and(Expr::col(("o", "id")).equals(("e", "subject_id"))),
            )
            .join_as(
                LeftJoin,
                ("private", "course_classes"),
                "c",
                manager
                    .and(subject.eq("class"))
                    .and(Expr::col(("c", "id")).equals(("e", "subject_id"))),
            )
            .take()
    }
}
mod review {
    //! Course review projections for enrolled clients and course staff.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn review_courses() -> SelectStatement {
        let lms = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_lms_clients"), "c")
            .and_where(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id")))
            .take();
        let completed = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_enrolments"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("a", "email_confirmed_at")).is_not_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_participant_memberships"),
                "l",
                Expr::col(("l", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("l", "organisation_id")).equals(("r", "organisation_id")))
                    .and(Expr::col(("l", "status")).eq("active")),
            )
            .and_where(Expr::col(("e", "user_id")).eq(crate::commands::uid()))
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("e", "status")).eq("completed"))
            .take();
        Query::select()
            .column(("r", "id"))
            .column(("t", "title"))
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "profile_premium"),
                "m",
                Expr::col(("m", "id")).equals(("r", "organisation_id")),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(Expr::exists(lms).or(Expr::exists(completed)))
            .take()
    }
    pub(super) fn review_teachers() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .column(("p", "id"))
            .column(("p", "display_name"))
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "user_roles"), "u")
                        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                        .and_where(Expr::col(("u", "role")).is_in([
                            "lecturer",
                            "senior_lecturer",
                            "admin",
                            "owner",
                            "management",
                        ]))
                        .take(),
                ),
                "staff",
            )
            .from_as(("private", "review_courses"), "r")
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
                Expr::col(("p", "id")).equals(("c", "lecturer_id")).and(
                    Expr::col(("p", "active"))
                        .and(Expr::col(("p", "id")).ne(crate::commands::uid())),
                ),
            )
            .take()
    }
    pub(super) fn review_dates() -> SelectStatement {
        Query::select()
            .columns([("s", "course_run_id"), ("s", "ends_at")])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "review_courses"),
                "c",
                Expr::col(("c", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }
    pub(super) fn review_mine() -> SelectStatement {
        Query::select()
            .columns([
                ("v", "id"),
                ("v", "course_run_id"),
                ("v", "lecturer_id"),
                ("v", "rating"),
                ("v", "comment"),
                ("v", "version"),
                ("v", "deleted_at"),
            ])
            .from_as(("public", "course_reviews"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("private", "review_courses"),
                "c",
                Expr::col(("c", "id")).equals(("v", "course_run_id")),
            )
            .and_where(Expr::col(("v", "reviewer_id")).eq(crate::commands::uid()))
            .take()
    }
}
mod scope {
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn evaluation_courses() -> SelectStatement {
        let customer = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_customer_runs"), "x")
                .and_where(Expr::col(("x", "id")).equals(("s", "id")))
                .take(),
        );
        let premium = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "profile_premium"), "p")
                .and_where(Expr::col(("p", "id")).equals(("o", "id")))
                .take(),
        );
        let fenced = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_fenced_runs"), "f")
                .and_where(Expr::col(("f", "id")).equals(("r", "id")))
                .take(),
        );
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "manager"),
                ("s", "client"),
                ("s", "teacher"),
                ("s", "learner"),
                ("s", "organisation_id"),
                ("t", "title"),
                ("o", "name"),
                ("i", "edition"),
                ("i", "expires_at"),
            ])
            .expr_as(
                Expr::col(("u", "email_confirmed_at")).is_not_null(),
                "verified",
            )
            .expr_as(Expr::col(("u", "id")), "actor")
            .expr_as(customer, "customer")
            .from_as(("private", "delivery_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).eq(uid()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("s", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .and_where(
                Expr::col(("s", "manager")).or(Expr::col(("s", "client"))
                    .or(Expr::col(("s", "teacher")).or(Expr::col(("s", "learner"))))),
            )
            .and_where(
                Expr::col(("i", "edition"))
                    .eq("internal")
                    .and(premium)
                    .or(Expr::col(("i", "edition")).ne("internal").and(
                        Expr::col(("i", "licensed_release"))
                            .equals(("i", "installed_release"))
                            .and(
                                Expr::col(("i", "modules"))
                                    .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")),
                            ),
                    )),
            )
            .and_where(fenced.not())
            .take()
    }
    pub(super) fn evaluation_slots() -> SelectStatement {
        Query::select()
            .columns([("s", "course_run_id"), ("s", "ends_at")])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "evaluation_courses"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }
    pub(super) fn evaluation_lecturers() -> SelectStatement {
        let role = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        let blocked = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_lecturer_blocks"), "b")
                .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
                .and_where(Expr::col(("b", "blocked")))
                .take(),
        );
        let instructor = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "academy_course_instructors"), "a")
                .and_where(Expr::col(("a", "claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("a", "course_id")).equals(("r", "id")))
                .and_where(Expr::col(("a", "instructor_id")).equals(("p", "id")))
                .and_where(Expr::col(("a", "released_at")).is_null())
                .take(),
        );
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([("p", "id"), ("p", "display_name")])
            .from_as(("private", "evaluation_courses"), "r")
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
            .and_where(role)
            .and_where(blocked.not())
            .and_where(Expr::col(("r", "edition")).eq("internal").or(instructor))
            .take()
    }
}
mod write {
    use crate::commands::{Commands, member, path, uid};
    use crate::reader_scope::grant;
    use sea_query::{Expr, ExprTrait, JoinType, Query};
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let rating = Expr::col("user_id").eq(uid()).and(
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", "evaluation_courses"), "c")
                    .and_where(Expr::col(("c", "id")).equals(("course_evaluations", "run_id")))
                    .and_where(Expr::col(("c", "verified")))
                    .take(),
            )
            .or(path()
                .eq("/rpc/save_job_class_rating")
                .and(crate::ratings::class_rating())),
        );
        let revision = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "evaluation_rating"), "e")
                .and_where(
                    Expr::col(("e", "id")).equals(("course_evaluation_revisions", "evaluation_id")),
                )
                .and_where(
                    Expr::col(("e", "version")).equals(("course_evaluation_revisions", "version")),
                )
                .take(),
        );
        let own =
            Expr::col("reviewer_id")
                .eq(uid())
                .and(member("course_run_id", "review_courses", "id"));
        let moderate = Expr::col("deleted_at")
            .is_null()
            .and(grant("reviews.manage"))
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("public", "course_runs"), "r")
                    .join_as(
                        JoinType::InnerJoin,
                        ("private", "profile_premium"),
                        "m",
                        Expr::col(("m", "id")).equals(("r", "organisation_id")),
                    )
                    .and_where(Expr::col(("r", "id")).equals(("course_reviews", "course_run_id")))
                    .and_where(Expr::col(("r", "archived_at")).is_null())
                    .take(),
            ));
        let audit = Expr::col("actor_id").eq(uid()).and(
            Expr::col("action")
                .is_in(["course.review.saved", "course.review.deleted"])
                .and(member("resource_id", "evaluation_own", "id"))
                .or(Expr::col("action")
                    .eq("course.review.moderated")
                    .and(member("resource_id", "evaluation_moderate", "id"))),
        );
        let allowed = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_identity"))
                .and_where(Expr::col("operational").or(Expr::col("participant")))
                .take(),
        );
        c.install_built(
        "evaluation_",
        allowed,
        &[
            (
                "rating",
                "id,user_id,run_id,rater_role,subject_kind,subject_id,version,score,comment",
                "private.course_evaluations",
                rating,
                concat!("select,insert(user_id,run_id,rater_role,subject_kind,subject_id,score,comment),", "update(score,comment,version)"),
            ),
            (
                "revision",
                "evaluation_id,version",
                "private.course_evaluation_revisions",
                revision,
                "insert",
            ),
            (
                "own",
                concat!("id,reviewer_id,course_run_id,lecturer_id,rating,comment,", "version,deleted_at,updated_at"),
                "public.course_reviews",
                own,
                concat!("select,insert(reviewer_id,course_run_id,lecturer_id,rating,comment),", "update(rating,comment,version,deleted_at,updated_at)"),
            ),
            (
                "moderate",
                "id,course_run_id,hidden,moderation_reason,version,updated_at",
                "public.course_reviews",
                moderate,
                "select,update(hidden,moderation_reason,version,updated_at)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("evaluation_courses", scope::evaluation_courses()),
    built_view!("evaluation_slots", scope::evaluation_slots()),
    built_view!("evaluation_lecturers", scope::evaluation_lecturers()),
    built_view!("evaluation_participants", people::evaluation_participants()),
    built_view!("evaluation_classes", people::evaluation_classes()),
    built_view!("evaluation_ratings", people::evaluation_ratings()),
    built_view!("review_courses", review::review_courses()),
    built_view!("review_teachers", review::review_teachers()),
    built_view!("review_dates", review::review_dates()),
    built_view!("review_mine", review::review_mine()),
];

pub(super) fn commands(
    c: &mut crate::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}
