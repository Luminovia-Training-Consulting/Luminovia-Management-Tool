use crate::{commands::selected_uuid, reader_scope::teaching_role};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin},
    Query, SelectStatement, UnionType, WithClause,
    extension::postgres::PgFunc,
};

fn confirmed_claims() -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take()
}

fn assigned() -> Expr {
    let membership = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "academy_course_instructors"), "x")
            .and_where(Expr::col(("x", "course_id")).equals(("r", "id")))
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("x", "instructor_id")).equals(("a", "id")))
            .and_where(Expr::col(("x", "released_at")).is_null())
            .take(),
    );
    Expr::exists(
        confirmed_claims()
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("i", "edition")).eq("internal").or(membership))
            .take(),
    )
}

fn requirements_met() -> Expr {
    let template = Query::select()
        .column(("q", "topic_id"))
        .from_as(("public", "course_template_topics"), "q")
        .and_where(Expr::col(("q", "template_id")).equals(("r", "template_id")))
        .take();
    let required = Query::select()
        .column(("q", "topic_id"))
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_requirements"),
            "q",
            Expr::col(("q", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("j", "status")).eq("published"))
        .union(UnionType::All, template)
        .take();
    let exists = || Query::select().expr(1).from("required").take();
    let any = Expr::exists(exists());
    let accepted = Expr::exists(
        exists()
            .and_where(selected_uuid(
                Expr::col("topic_id"),
                "luminovia.support_topics",
            ))
            .take(),
    );
    Expr::from(
        Query::select()
            .expr(any.not().or(accepted))
            .with_cte(
                WithClause::new()
                    .cte(
                        CommonTableExpression::new()
                            .table_name("required")
                            .query(required)
                            .to_owned(),
                    )
                    .to_owned(),
            )
            .take(),
    )
}

pub(super) fn assist_courses() -> SelectStatement {
    let language = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "lecturer_matching_preferences"), "m")
            .and_where(Expr::col(("m", "user_id")).equals(("a", "id")))
            .and_where(
                Expr::col(("r", "teaching_language"))
                    .eq(PgFunc::any(Expr::col(("m", "teaching_languages")))),
            )
            .take(),
    );
    let unfilled = Expr::col(("i", "edition"))
        .ne("internal")
        .and(Expr::col(("r", "published")))
        .and(Expr::col(("r", "archived_at")).is_null())
        .and(Expr::col(("r", "teaching_language")).is_null().or(language))
        .and(Expr::exists(confirmed_claims()).not())
        .and(requirements_met());
    let blocked = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_company_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    );
    let client = Expr::col(("r", "organisation_id")).in_subquery(
        Query::select()
            .column("organisation_id")
            .from(("private", "reader_lms_clients"))
            .take(),
    );
    Query::select()
        .column(("r", "id"))
        .expr_as(Expr::col(("t", "title")), "label")
        .column(("r", "created_at"))
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(CrossJoin, ("private", "assist_actor"), "a", Expr::val(true))
        .join_as(
            CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "courses")).or(client).or(teaching_role()
                .and(blocked.not())
                .and(assigned().or(unfilled))),
        )
        .take()
}

#[test]
fn course_support_keeps_confirmed_claim_and_candidate_requirement_scopes() {
    let sql = assist_courses().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("academy_course_instructors"));
    assert!(sql.contains("reader_company_blocks"));
    assert!(sql.contains(r#"WITH "required" AS"#));
    assert!(sql.contains("luminovia.support_topics"));
}
