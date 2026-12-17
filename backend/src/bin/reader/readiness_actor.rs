use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn start_actor() -> SelectStatement {
    let grant = |permission: &'static str| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_grants"))
                .and_where(Expr::col("permission").eq(permission))
                .take(),
        )
    };
    let lecturer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    Query::select()
        .columns([("p", "id"), ("p", "display_name"), ("p", "time_zone")])
        .expr_as(grant("courses.manage"), "manager")
        .expr_as(lecturer, "lecturer")
        .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
        .expr_as(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(
                        Func::cust("pg_catalog.current_setting")
                            .arg("luminovia.start_run")
                            .arg(true),
                    )
                    .arg(""),
            )
            .cast_as("uuid"),
            "target",
        )
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_identity"),
            "a",
            Expr::col(("a", "id"))
                .equals(("p", "id"))
                .and(Expr::col(("a", "operational"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .take()
}

pub(super) fn start_allowed() -> SelectStatement {
    let claim = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "archived_at"),
            ("r", "time_zone"),
            ("r", "delivery_type"),
            ("r", "venue"),
            ("r", "template_id"),
            ("r", "published"),
        ])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::CrossJoin,
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "internal")))
        .and_where(Expr::col(("a", "manager")).or(Expr::col(("a", "lecturer")).and(claim)))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn readiness_actor_queries_match_the_legacy_projection_shapes() {
        let actor = start_actor().to_string(PostgresQueryBuilder);
        assert!(actor.contains(r#""private"."reader_grants""#));
        assert!(actor.contains(r#""private"."reader_roles""#));
        assert!(actor.contains("courses.manage"));
        assert!(actor.contains("senior_lecturer"));
        assert!(actor.contains("luminovia.start_run"));
        let allowed = start_allowed().to_string(PostgresQueryBuilder);
        assert!(allowed.contains(r#""private"."start_actor""#));
        assert!(allowed.contains(r#""public"."job_claims""#));
        assert!(allowed.contains("confirmed"));
        assert!(allowed.contains("internal"));
    }
}
