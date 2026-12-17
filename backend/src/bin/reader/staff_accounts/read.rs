//! Account directory facts with route-local role and membership access.
use crate::commands::{path, scalar_field};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};

fn actor_field(field: &'static str) -> Expr {
    scalar_field("staff_accounts_actor", field)
}

pub(super) fn staff_accounts_actor() -> SelectStatement {
    let ordinary = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in([
                "lecturer",
                "senior_lecturer",
                "client",
                "guest",
                "participant",
            ]))
            .take(),
    );
    let memberships = Expr::col(("c", "roles"))
        .and(Expr::col(("c", "companies")))
        .or(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_grants"))
                .and_where(Expr::col("permission").eq("finance.gross.read"))
                .take(),
        ));
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "target"),
            ("c", "users"),
            ("c", "roles"),
            ("c", "admin"),
            ("c", "management"),
            ("c", "owner"),
            ("c", "courses"),
        ])
        .expr_as(ordinary, "ordinary")
        .expr_as(memberships, "memberships")
        .from_as(("private", "catalogue_actor"), "c")
        .and_where(path().is_in([
            "/rpc/account_users",
            "/rpc/account_role_catalog",
            "/rpc/set_account_roles",
            "/rpc/set_account_roles_with_organisation",
            "/rpc/set_roles_with_participant_company",
            "/rpc/manage_client_organisation",
        ]))
        .take()
}

pub(super) fn staff_accounts_permissions() -> SelectStatement {
    Query::select()
        .columns(["role", "permission"])
        .from(("public", "role_permissions"))
        .and_where(path().eq("/rpc/account_role_catalog"))
        .and_where(actor_field("users"))
        .and_where(Expr::col("role").is_in([
            "admin",
            "client",
            "guest",
            "lecturer",
            "management",
            "participant",
            "senior_lecturer",
        ]))
        .take()
}

pub(super) fn staff_accounts_people() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "luminovia_user_id"),
            ("p", "display_name"),
            ("p", "active"),
            ("p", "locale"),
            ("p", "time_zone"),
            ("p", "created_at"),
            ("u", "email"),
        ])
        .from_as(("public", "profiles"), "p")
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("p", "id")),
        )
        .and_where(path().eq("/rpc/account_users"))
        .and_where(actor_field("users"))
        .take()
}

pub(super) fn staff_accounts_roles() -> SelectStatement {
    let all_roles = path()
        .eq("/rpc/account_users")
        .and(Expr::col(("a", "users")));
    let target_roles = Expr::col(("r", "user_id")).equals(("a", "target")).and(
        Expr::col(("a", "roles")).or(Expr::col(("a", "memberships"))
            .and(Expr::col(("a", "id")).equals(("a", "target")))
            .and(Expr::col(("a", "admin")).or(Expr::col(("a", "owner"))))),
    );
    Query::select()
        .columns([("r", "user_id"), ("r", "role")])
        .from_as(("public", "user_roles"), "r")
        .join_as(
            InnerJoin,
            ("private", "staff_accounts_actor"),
            "a",
            all_roles.or(target_roles),
        )
        .take()
}

#[test]
fn staff_account_reads_keep_route_and_target_scopes() {
    use sea_query::PostgresQueryBuilder;
    let actor = staff_accounts_actor().to_string(PostgresQueryBuilder);
    let permissions = staff_accounts_permissions().to_string(PostgresQueryBuilder);
    let people = staff_accounts_people().to_string(PostgresQueryBuilder);
    let roles = staff_accounts_roles().to_string(PostgresQueryBuilder);
    assert!(actor.contains("finance.gross.read"));
    assert!(actor.contains("set_roles_with_participant_company"));
    assert!(permissions.contains("account_role_catalog"));
    assert!(permissions.contains("senior_lecturer"));
    assert!(people.contains("account_users"));
    assert!(people.contains("auth"));
    assert!(roles.contains("staff_accounts_actor"));
    assert!(roles.contains("target"));
    assert!(roles.contains("memberships"));
}
