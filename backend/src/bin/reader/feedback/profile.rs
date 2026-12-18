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
                Expr::col("permission").is_in(["jobs.manage", "courses.manage", "reviews.manage"]),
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
