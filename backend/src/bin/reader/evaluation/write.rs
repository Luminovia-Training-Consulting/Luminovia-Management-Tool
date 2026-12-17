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
