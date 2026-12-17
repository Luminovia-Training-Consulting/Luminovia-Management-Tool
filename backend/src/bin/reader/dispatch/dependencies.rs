use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn dispatch_dependencies() -> SelectStatement {
    let exists = |table: (&'static str, &'static str),
                  alias: &'static str,
                  correlation: Expr,
                  extra: Option<Expr>| {
        let mut query = Query::select();
        query
            .expr(Expr::val(1))
            .from_as(table, alias)
            .and_where(correlation);
        if let Some(predicate) = extra {
            query.and_where(predicate);
        }
        Expr::exists(query.take())
    };
    Query::select()
        .expr(Expr::col(("a", "id")))
        .column(("r", "published"))
        .expr_as(
            Expr::col(("t", "owner_organisation_id")).is_not_null(),
            "owned",
        )
        .expr_as(
            exists(
                ("private", "client_course_requests"),
                "q",
                Expr::col(("q", "job_id")).equals(("a", "id")),
                None,
            ),
            "requested",
        )
        .expr_as(
            exists(
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
                Some(Expr::col(("j", "id")).ne(Expr::col(("a", "id")))),
            ),
            "sibling",
        )
        .expr_as(
            exists(
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id")).equals(("r", "id")),
                None,
            ),
            "enrolled",
        )
        .expr_as(
            exists(
                ("public", "chat_rooms"),
                "x",
                Expr::col(("x", "course_run_id"))
                    .equals(("r", "id"))
                    .or(Expr::col(("x", "job_id")).equals(("a", "id"))),
                None,
            ),
            "rooms",
        )
        .expr_as(
            exists(
                ("private", "course_class_assignments"),
                "x",
                Expr::col(("x", "course_id")).equals(("r", "id")),
                None,
            ),
            "classes",
        )
        .expr_as(
            exists(
                ("private", "course_workspace_settings"),
                "x",
                Expr::col(("x", "run_id")).equals(("r", "id")),
                Some(Expr::col(("x", "contact_id")).is_not_null()),
            ),
            "contact",
        )
        .expr_as(
            exists(
                ("private", "course_resources"),
                "x",
                Expr::col(("x", "run_id")).equals(("r", "id")),
                Some(Expr::col(("x", "removed_at")).is_null()),
            ),
            "resources",
        )
        .expr_as(
            exists(
                ("private", "course_readiness_settings"),
                "x",
                Expr::col(("x", "course_run_id")).equals(("r", "id")),
                Some(Expr::col(("x", "meeting_url")).ne("")),
            ),
            "meeting",
        )
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("a", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(Expr::col(("a", "manager")))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn dependency_projection_keeps_manager_gate_and_aliases() {
        let sql = dispatch_dependencies().to_string(PostgresQueryBuilder);
        for fragment in [
            r#"WHERE "a"."manager""#,
            r#""q"."job_id" = "a"."id""#,
            r#""x"."course_run_id" = "r"."id" OR "x"."job_id" = "a"."id""#,
            r#""x"."removed_at" IS NULL"#,
        ] {
            assert!(sql.contains(fragment), "missing {fragment}: {sql}");
        }
    }
}
