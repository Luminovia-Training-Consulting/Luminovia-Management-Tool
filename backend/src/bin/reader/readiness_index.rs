use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn start_run_index_v2() -> SelectStatement {
    let visible_job = Query::select()
        .expr_as(Expr::val(1), "visible")
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("r", "published")).not())
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
        .limit(1)
        .take();
    let publication = Expr::col(("publication", "visible")).is_not_null();
    let allowed = Expr::col(("own", "id"))
        .is_not_null()
        .or(Expr::col(("a", "target"))
            .equals(("r", "id"))
            .and(
                Func::cust("pg_catalog.current_setting")
                    .args([Expr::val("request.path"), Expr::val(true)])
                    .eq("/rpc/course_readiness"),
            )
            .and(Expr::col(("vis", "id")).is_not_null())
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_lms_clients"), "x")
                    .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
                    .take(),
            ))
            .and(Expr::col(("r", "published")).or(publication.clone())));
    let organisation_name = Expr::case(
        Expr::col(("vis", "id")).is_not_null(),
        Expr::col(("o", "name")),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "time_zone"),
            ("r", "delivery_type"),
            ("t", "title"),
        ])
        .expr_as(organisation_name, "organisation_name")
        .expr_as(Expr::col(("vis", "id")).is_not_null(), "customer")
        .expr_as(Expr::col(("own", "id")).is_null(), "company_only")
        .expr_as(Expr::col(("r", "published")).or(publication), "offered")
        .column(("s", "preparation_deadline"))
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::CrossJoin,
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "start_allowed"),
            "own",
            Expr::col(("own", "id")).equals(("r", "id")),
        )
        .join_lateral(
            JoinType::LeftJoin,
            visible_job,
            "publication",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reader_customer_runs"),
            "vis",
            Expr::col(("vis", "id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_readiness_settings"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(Expr::col(("a", "internal")))
        .and_where(allowed)
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn readiness_index_keeps_visibility_and_publication_conditions() {
        let sql = start_run_index_v2().to_string(PostgresQueryBuilder);
        for fragment in [
            "reader_customer_runs",
            "reader_lms_clients",
            "course_readiness_settings",
            "start_allowed",
            "course_templates",
            "archived_at",
            "course_readiness",
            "published",
            "filled",
        ] {
            assert!(sql.contains(fragment), "missing {fragment}: {sql}");
        }
        assert!(sql.contains("LEFT JOIN LATERAL"));
    }
}
