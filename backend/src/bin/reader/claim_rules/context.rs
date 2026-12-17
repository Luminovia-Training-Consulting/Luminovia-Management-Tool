use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, PostgresQueryBuilder, Query, SelectStatement,
    WithClause,
};

#[path = "context/ancestry.rs"]
mod ancestry;
#[path = "context/authorization.rs"]
mod authorization;
#[path = "context/claim_facts.rs"]
mod claim_facts;
#[path = "context/input.rs"]
mod input;
#[path = "context/training_facts.rs"]
mod training_facts;

fn cte(name: &'static str, select: SelectStatement) -> CommonTableExpression {
    CommonTableExpression::new()
        .table_name(name)
        .query(select)
        .to_owned()
}

pub(super) fn context(login: &str) -> String {
    let mut ancestry = cte("ancestry", ancestry::ancestry());
    ancestry.columns(["job"]);
    let with = WithClause::new()
        .recursive(true)
        .cte(cte("input", input::input(login)))
        .cte(cte("a", authorization::authorization()))
        .cte(ancestry)
        .to_owned();
    let mut query = Query::select();
    claim_facts::project(&mut query);
    training_facts::project(&mut query);
    query
        .from("a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("a", "job")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_publication_plans"),
            "pub",
            Expr::col(("pub", "job_id")).equals(("a", "job")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_block_imports"),
            "b",
            Expr::col(("b", "job_id")).equals(("a", "job")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_module_qualifications"),
            "q",
            Expr::col(("q", "organisation_id"))
                .equals(("b", "organisation_id"))
                .and(Expr::col(("q", "module_key")).equals(("b", "module_key")))
                .and(Expr::col(("q", "lecturer_id")).equals(("a", "person"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "market_actor"),
            "actor",
            Expr::val(true),
        )
        .with_cte(with)
        .to_string(PostgresQueryBuilder)
}

#[test]
fn context_keeps_authorization_gates_and_recursive_deduplication() {
    let sql = context("claim_fixture_login");
    assert!(sql.starts_with("WITH RECURSIVE"));
    assert!(sql.contains("SESSION_USER") && sql.contains("'claim_fixture_login'"));
    assert!(sql.contains(r#""request_id" IS NOT NULL"#));
    assert!(sql.contains(r#""allocation_scope""#));
    assert!(sql.contains("/rpc/platform_json_plan"));
    assert!(sql.contains(" UNION ") && !sql.contains(" UNION ALL "));
    assert!(sql.contains(r#"CROSS JOIN "private"."market_actor" AS "actor""#));
    assert!(!sql.ends_with(';'));
}

#[test]
fn context_preserves_projected_fact_order() {
    let sql = context("claim_fixture_login");
    let mut tail = sql.as_str();
    for field in [
        "rejected",
        "blocked",
        "accepted",
        "internal_course",
        "direct_staffing",
        "roster",
        "status",
        "state",
        "audience",
        "invited",
        "training",
        "qualification",
        "self_teacher",
        "manager",
        "approved",
        "commissioned",
        "occupied",
    ] {
        tail = tail
            .split_once(&format!(" AS \"{field}\""))
            .unwrap_or_else(|| panic!("missing projected field {field}"))
            .1;
    }
}
