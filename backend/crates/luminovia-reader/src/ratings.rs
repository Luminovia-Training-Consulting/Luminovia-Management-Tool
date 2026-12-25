use super::Projection;
mod projections {
    use crate::{commands::uid, reader_scope::teaching_role};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn class_claims() -> SelectStatement {
        let fenced = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_fenced_runs"), "f")
            .and_where(Expr::col(("f", "id")).equals(("r", "id")))
            .take();
        let deletion = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "op")
            .and_where(Expr::col(("op", "target_id")).equals(("j", "id")))
            .and_where(Expr::col(("op", "kind")).eq("job"))
            .take();
        let internal = Query::select()
            .expr(Expr::col("edition").eq("internal"))
            .from(("private", "reader_installation"))
            .take();
        Query::select()
            .columns([("c", "id"), ("c", "job_id")])
            .expr_as(Expr::col(("j", "course_run_id")), "course_id")
            .columns([("d", "class_id"), ("d", "organisation_id")])
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_unblocked_jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("j", "course_run_id"))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "job_dispatch"),
                "d",
                Expr::col(("d", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("d", "organisation_id")).equals(("r", "organisation_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("d", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_classes"),
                "cl",
                Expr::col(("cl", "id"))
                    .equals(("d", "class_id"))
                    .and(Expr::col(("cl", "organisation_id")).equals(("o", "id"))),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::from(internal))
            .and_where(teaching_role())
            .and_where(Expr::not(Expr::exists(fenced)))
            .and_where(Expr::not(Expr::exists(deletion)))
            .take()
    }
    pub(super) fn class_slots() -> SelectStatement {
        Query::select()
            .columns([("s", "claim_id"), ("s", "ends_at")])
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "class_claims"),
                "a",
                Expr::col(("a", "id")).equals(("s", "claim_id")),
            )
            .take()
    }
    pub(super) fn class_scope() -> SelectStatement {
        Query::select()
            .columns([("c", "id"), ("c", "organisation_id")])
            .expr_as(Expr::col(("d", "id")).is_not_null(), "company")
            .from_as(("private", "course_classes"), "c")
            .join_as(
                JoinType::LeftJoin,
                ("private", "class_directory"),
                "d",
                Expr::col(("d", "id")).equals(("c", "organisation_id")),
            )
            .and_where(
                Expr::col(("d", "id")).is_not_null().or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "class_claims"), "a")
                        .and_where(Expr::col(("a", "class_id")).equals(("c", "id")))
                        .take(),
                )),
            )
            .take()
    }
    pub(super) fn class_ratings() -> SelectStatement {
        let premium = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "profile_premium"), "p")
            .and_where(Expr::col(("p", "id")).equals(("c", "organisation_id")))
            .take();
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "score"),
                ("e", "comment"),
                ("e", "run_id"),
            ])
            .expr_as(Expr::col(("e", "subject_id")), "class_id")
            .column(("e", "version"))
            .expr_as(Expr::col(("e", "user_id")).eq(uid()), "mine")
            .column(("e", "available_via_dispatch"))
            .expr_as(Expr::exists(premium.clone()), "premium")
            .from_as(("private", "course_evaluations"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "class_scope"),
                "c",
                Expr::col(("c", "id")).equals(("e", "subject_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("e", "run_id"))
                    .and(Expr::col(("r", "organisation_id")).equals(("c", "organisation_id")))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .and_where(Expr::col(("e", "subject_kind")).eq("class"))
            .and_where(Expr::col(("e", "rater_role")).eq("lecturer"))
            .and_where(
                Expr::col(("e", "available_via_dispatch"))
                    .eq(true)
                    .or(Expr::col(("e", "user_id")).eq(uid()))
                    .or(Expr::exists(premium)),
            )
            .take()
    }
    pub(super) fn class_comments() -> SelectStatement {
        Query::select()
            .columns([("n", "id"), ("n", "class_id"), ("n", "comment")])
            .from_as(("private", "company_class_notes"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("private", "class_scope"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("n", "class_id"))
                    .and(Expr::col(("c", "organisation_id")).equals(("n", "organisation_id"))),
            )
            .take()
    }
}
mod write {
    use crate::commands::member;
    use crate::commands::{Commands, path, uid};
    use sea_query::{Expr, ExprTrait, Query};
    pub(crate) fn class_rating() -> Expr {
        Expr::col("rater_role")
            .eq("lecturer")
            .and(Expr::col("subject_kind").eq("class"))
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", "class_claims"), "a")
                    .and_where(
                        Expr::col(("a", "course_id")).equals(("course_evaluations", "run_id")),
                    )
                    .and_where(
                        Expr::col(("a", "class_id")).equals(("course_evaluations", "subject_id")),
                    )
                    .take(),
            ))
    }
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let job = member("id", "class_claims", "job_id");
        let course = member("id", "class_claims", "course_id");
        let company = member("id", "class_claims", "organisation_id");
        let claim = member("id", "class_claims", "id");
        let slots = member("claim_id", "class_claims", "id");
        let own = Expr::col("user_id").eq(uid()).and(class_rating());
        c.install_built(
            "class_vote_",
            path().eq("/rpc/save_job_class_rating"),
            &[
                ("job", "id", "public.jobs", job, "select,update(id)"),
                (
                    "course",
                    "id",
                    "public.course_runs",
                    course,
                    "select,update(id)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    company,
                    "select,update(id)",
                ),
                (
                    "claim",
                    "id",
                    "public.job_claims",
                    claim,
                    "select,update(id)",
                ),
                (
                    "slots",
                    "id,claim_id",
                    "public.assignment_sessions",
                    slots,
                    "select,update(id)",
                ),
                (
                    "own",
                    "id,run_id,subject_id,available_via_dispatch",
                    "private.course_evaluations",
                    own,
                    "select,update(available_via_dispatch)",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("class_claims", projections::class_claims()),
    built_view!("class_slots", projections::class_slots()),
    built_view!("class_scope", projections::class_scope()),
    built_view!("class_ratings", projections::class_ratings()),
    built_view!("class_comments", projections::class_comments()),
];

pub(super) fn commands(
    c: &mut crate::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}

pub(crate) use write::class_rating;

#[test]
fn class_vote_keeps_the_job_dispatch_scope() {
    use sea_query::PostgresQueryBuilder;
    let claims = projections::class_claims().to_string(PostgresQueryBuilder);
    assert!(
        claims.contains(r#"SELECT "edition" = 'internal' FROM "private"."reader_installation""#)
    );
    assert!(claims.contains(r#""op"."kind" = 'job'"#));
    let ratings = projections::class_ratings().to_string(PostgresQueryBuilder);
    let select = ratings.split_once(" FROM ").unwrap().0;
    assert!(!select.contains(r#""e"."user_id", "#));
}
