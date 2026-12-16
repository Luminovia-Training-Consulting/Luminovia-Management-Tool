//! Fixed projections for the offline export. No operator-provided identifiers or values.
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement, extension::postgres::PgExpr,
};

pub(super) fn metadata() -> SelectStatement {
    let pending = Query::select()
        .expr(Expr::val(1))
        .from(("private", "deletion_operations"))
        .and_where(Expr::col("status").ne("completed"))
        .take();
    Query::select()
        .columns([("identity", "installation_id"), ("identity", "edition")])
        .expr_as(
            Expr::col(("licence", "terms")).cast_json_field("release_commit"),
            "release",
        )
        .expr_as(
            Func::cust("pg_catalog.transaction_timestamp"),
            "captured_at",
        )
        .expr_as(Expr::exists(pending), "pending")
        .from_as(("private", "installation_identity"), "identity")
        .join_as(
            JoinType::InnerJoin,
            ("private", "installation_verified_licence"),
            "licence",
            Expr::col(("licence", "installation_id")).equals(("identity", "installation_id")),
        )
        .and_where(Expr::col(("identity", "singleton")))
        .and_where(
            Expr::col(("identity", "edition")).is_in(["customer-managed", "customer-self-hosted"]),
        )
        .take()
}

pub(super) fn templates() -> SelectStatement {
    let used = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "course_runs"), "course")
        .and_where(Expr::col(("course", "template_id")).equals(("template", "id")))
        .take();
    let source = Expr::col(("template", "building_block_source_id"));
    let mut q = Query::select();
    q.columns([("template", "id"), ("template", "title")]);
    // Never return the licensed text of a bundled template, even if a course references it.
    for field in ["description", "syllabus", "prerequisites"] {
        q.expr_as(
            Expr::case(source.clone().is_null(), Expr::col(("template", field))),
            field,
        );
    }
    q.expr_as(source.clone().is_not_null(), "bundled_template")
        .columns([("template", "created_at"), ("template", "archived_at")])
        .from_as(("public", "course_templates"), "template")
        .and_where(source.is_null().or(Expr::exists(used)))
        .order_by(("template", "id"), Order::Asc);
    q
}

pub(super) fn participants() -> SelectStatement {
    let linked = |table: (&'static str, &'static str), alias: &'static str| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(table, alias)
                .and_where(Expr::col((alias, "user_id")).equals(("profile", "id")))
                .take(),
        )
    };
    Query::select()
        .columns([
            ("profile", "id"),
            ("profile", "display_name"),
            ("account", "email"),
            ("profile", "luminovia_user_id"),
            ("profile", "locale"),
            ("profile", "time_zone"),
            ("profile", "active"),
            ("profile", "created_at"),
        ])
        .from_as(("public", "profiles"), "profile")
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "account",
            Expr::col(("account", "id")).equals(("profile", "id")),
        )
        .and_where(
            linked(("public", "course_enrolments"), "enrolment").or(linked(
                ("private", "company_participant_memberships"),
                "membership",
            )),
        )
        .order_by(("profile", "id"), Order::Asc)
        .take()
}

pub(super) fn instructor_assignments() -> SelectStatement {
    Query::select()
        .columns([
            ("assignment", "course_id"),
            ("assignment", "instructor_id"),
            ("profile", "display_name"),
            ("assignment", "created_at"),
            ("assignment", "released_at"),
        ])
        .from_as(("private", "academy_course_instructors"), "assignment")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "profile",
            Expr::col(("profile", "id")).equals(("assignment", "instructor_id")),
        )
        .order_by(("assignment", "course_id"), Order::Asc)
        .order_by(("assignment", "instructor_id"), Order::Asc)
        .order_by(("assignment", "claim_id"), Order::Asc)
        .take()
}

#[cfg(test)]
mod tests {
    use super::{instructor_assignments, metadata, participants, templates};
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn licensed_content_is_always_masked_before_export() {
        let sql = templates().to_string(PostgresQueryBuilder);
        for field in ["description", "syllabus", "prerequisites"] {
            assert!(
                sql.contains(&format!(
                    r#""building_block_source_id" IS NULL) THEN "template"."{field}""#
                )),
                "{sql}"
            );
        }
        assert!(sql.contains("OR EXISTS"));
        assert!(sql.contains(r#""course"."template_id" = "template"."id""#));
    }

    #[test]
    fn participant_scope_preserves_independent_membership_paths() {
        let sql = participants().to_string(PostgresQueryBuilder);
        assert!(sql.contains("OR EXISTS"));
        for alias in ["membership", "enrolment"] {
            assert!(sql.contains(&format!(r#""{alias}"."user_id" = "profile"."id""#)));
        }
        assert!(
            !instructor_assignments()
                .to_string(PostgresQueryBuilder)
                .contains("email")
        );
    }

    #[test]
    fn metadata_keeps_the_installation_and_deletion_checks() {
        let sql = metadata().to_string(PostgresQueryBuilder);
        for required in [
            "release_commit",
            "customer-managed",
            "customer-self-hosted",
            "singleton",
            "deletion_operations",
            "completed",
            "installation_verified_licence",
        ] {
            assert!(sql.contains(required));
        }
    }
}
