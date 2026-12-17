//! Course management and lecturer readiness use different access rules.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn course() -> SelectStatement {
    Query::select()
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .take()
}

fn exists(table: &'static str, filter: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", table))
            .and_where(filter)
            .take(),
    )
}

fn lecturer() -> Expr {
    exists(
        "reader_roles",
        Expr::col("role").is_in(["lecturer", "senior_lecturer"]),
    )
}

fn confirmed() -> Expr {
    Expr::col(("c", "job_id"))
        .equals(("j", "id"))
        .and(Expr::col(("c", "lecturer_id")).eq(Func::cust("auth.uid")))
        .and(Expr::col(("c", "status")).eq("confirmed"))
}

pub(super) fn training_runs() -> SelectStatement {
    let offered = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
        .take();
    course()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("o", "name"),
            ("r", "template_id"),
            ("t", "title"),
            ("r", "time_zone"),
            ("r", "venue"),
            ("r", "delivery_type"),
        ])
        .and_where(exists("training_actor", Expr::col("courses")))
        .and_where(Expr::col(("r", "published")).or(Expr::exists(offered)))
        .take()
}

pub(super) fn training_topics() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([("t", "id"), ("t", "label_de"), ("t", "label_en")])
        .from_as(("private", "training_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_template_topics"),
            "l",
            Expr::col(("l", "template_id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("l", "topic_id")),
        )
        .take()
}

pub(super) fn readiness_runs() -> SelectStatement {
    let operational = Query::select()
        .column("operational")
        .from(("private", "reader_identity"))
        .take();
    let assigned = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            confirmed(),
        )
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .take();
    let customer = exists("reader_customer_runs", Expr::col("id").equals(("r", "id")));
    let manage = exists(
        "reader_grants",
        Expr::col("permission").eq("courses.manage"),
    );
    course()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("t", "title"),
            ("r", "time_zone"),
            ("r", "venue"),
            ("r", "delivery_type"),
        ])
        .expr_as(
            Expr::case(customer, Expr::col(("o", "name"))).finally(Expr::val(None::<String>)),
            "organisation_name",
        )
        .and_where(Expr::SubQuery(None, Box::new(operational.into())))
        .and_where(manage.or(lecturer().and(Expr::exists(assigned))))
        .take()
}

pub(super) fn readiness_next_jobs() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("j", "id")), "job_id")
        .expr_as(Expr::col(("r", "id")), "run_id")
        .column(("s", "ends_at"))
        .from_as(("private", "readiness_runs"), "r")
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
            confirmed(),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("s", "released_at")).is_null()),
        )
        .and_where(lecturer())
        .and_where(exists(
            "reader_visible_jobs",
            Expr::col("id").equals(("j", "id")),
        ))
        .and_where(exists(
            "installation_identity",
            Expr::col("edition").eq("internal"),
        ))
        .take()
}

#[test]
fn readiness_distinguishes_course_access_from_customer_access() {
    let runs = readiness_runs().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "reader_customer_runs",
        "reader_identity",
        "senior_lecturer",
        "auth.uid()",
        "confirmed",
        "courses.manage",
        "CASE WHEN",
    ] {
        assert!(runs.contains(marker), "{marker}");
    }
}
