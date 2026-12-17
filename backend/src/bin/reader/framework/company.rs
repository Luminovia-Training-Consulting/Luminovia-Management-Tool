//! Typed framework evidence visibility by company.
use crate::reader_scope::{grant, operational};
use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

fn roles(roles: &[&'static str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(roles.iter().copied()))
            .take(),
    )
}

pub(super) fn framework_permissions() -> SelectStatement {
    Query::select()
        .expr_as(grant("finance.gross.read"), "gross")
        .expr_as(roles(&["client"]), "client")
        .expr_as(roles(&["admin", "management"]), "staff")
        .expr_as(
            grant("organisations.manage").and(grant("contracts.manage")),
            "manage",
        )
        .from_as(("private", "installation_identity"), "i")
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .and_where(operational())
        .take()
}

pub(super) fn framework_companies() -> SelectStatement {
    let listed = Expr::col(("p", "gross")).or(Expr::col(("m", "organisation_id")).is_not_null());
    let staff_dossier = Expr::col(("p", "client"))
        .not()
        .and(Expr::col(("p", "manage")));
    let dossier = Expr::col(("p", "client"))
        .and(Expr::col(("m", "organisation_id")).is_not_null())
        .or(staff_dossier.clone());
    Query::select()
        .columns([("o", "id"), ("o", "time_zone"), ("o", "name")])
        .expr_as(
            Expr::col(("p", "staff")).and(Expr::col(("p", "manage"))),
            "reviewer",
        )
        .expr_as(listed.clone(), "listed")
        .column(("p", "client"))
        .expr_as(dossier, "dossier")
        .from_as(("public", "organisations"), "o")
        .join_as(
            JoinType::CrossJoin,
            ("private", "framework_permissions"),
            "p",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("o", "id")),
        )
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(listed.or(staff_dossier))
        .take()
}

pub(super) fn framework_status() -> SelectStatement {
    Query::select()
        .columns([
            ("f", "organisation_id"),
            ("f", "shared_with_company"),
            ("f", "scanner_version"),
            ("f", "approved"),
            ("f", "valid_until"),
        ])
        .from_as(("private", "framework_evidence"), "f")
        .join_as(
            JoinType::InnerJoin,
            ("private", "framework_companies"),
            "c",
            Expr::col(("c", "id"))
                .equals(("f", "organisation_id"))
                .and(Expr::col(("c", "listed"))),
        )
        .take()
}

pub(super) fn framework_files() -> SelectStatement {
    Query::select()
        .column(("f", Asterisk))
        .from_as(("private", "framework_evidence"), "f")
        .join_as(
            JoinType::InnerJoin,
            ("private", "framework_companies"),
            "c",
            Expr::col(("f", "organisation_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "dossier")))
        .and_where(
            Expr::col(("c", "client"))
                .eq(false)
                .or(Expr::col(("f", "shared_with_company"))),
        )
        .take()
}

#[test]
fn framework_company_views_keep_reviewer_and_dossier_visibility_separate() {
    use sea_query::PostgresQueryBuilder;
    let permissions = framework_permissions().to_string(PostgresQueryBuilder);
    let companies = framework_companies().to_string(PostgresQueryBuilder);
    let status = framework_status().to_string(PostgresQueryBuilder);
    let files = framework_files().to_string(PostgresQueryBuilder);
    assert!(permissions.contains("finance.gross.read"));
    assert!(
        permissions.contains("organisations.manage") && permissions.contains("contracts.manage")
    );
    assert!(permissions.contains("installation_identity") && permissions.contains("operational"));
    for field in ["reviewer", "listed", "dossier", "dashboard_memberships"] {
        assert!(
            companies.contains(field),
            "missing company access field {field}"
        );
    }
    assert!(status.contains("scanner_version") && status.contains("listed"));
    assert!(files.contains("\"f\".*") && files.contains("shared_with_company"));
}
