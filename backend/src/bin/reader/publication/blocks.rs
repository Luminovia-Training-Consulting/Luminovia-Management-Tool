use sea_query::{Expr, ExprTrait, Query, SelectStatement, UnionType};

pub(super) fn publication_blocks() -> SelectStatement {
    Query::select()
        .columns(["organisation_id", "lecturer_id"])
        .from(("private", "company_lecturer_blocks"))
        .and_where(Expr::col("blocked").and(super::access()))
        .take()
}

pub(super) fn publication_contracts() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "user_id"),
            ("c", "parent_contract_id"),
            ("c", "version"),
            ("c", "effective_from"),
            ("c", "expires_at"),
            ("c", "status"),
            ("c", "revoked_at"),
        ])
        .from_as(("public", "contracts"), "c")
        .and_where(Expr::exists(
            Query::select()
                .column("id")
                .from_as(("private", "publication_people"), "t")
                .and_where(Expr::col(("t", "id")).equals(("c", "user_id")))
                .take(),
        ))
        .take()
}

pub(super) fn publication_busy() -> SelectStatement {
    let branch = |table: &'static str, column: &'static str, unavailable: bool| {
        let mut q = Query::select();
        q.expr_as(Expr::col(column), "lecturer_id")
            .columns(["starts_at", "ends_at"])
            .from(("public", table));
        if table == "assignment_sessions" {
            q.and_where(Expr::col("released_at").is_null());
        }
        if unavailable {
            q.and_where(Expr::col("kind").eq("unavailable"));
        }
        q.and_where(super::access()).take()
    };
    let mut q = branch("assignment_sessions", "lecturer_id", false);
    q.union(UnionType::All, branch("personal_events", "user_id", false));
    q.union(
        UnionType::All,
        branch("lecturer_availability", "user_id", true),
    );
    q
}
