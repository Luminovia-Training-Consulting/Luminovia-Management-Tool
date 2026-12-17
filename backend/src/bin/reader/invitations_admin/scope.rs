use crate::commands::path;
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn account_invite_actor() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("i", "edition"), ("i", "enabled")])
        .expr_as(path(), "path")
        .expr_as(super::invite_key(), "request_key")
        .expr_as(super::invite_source(), "source_id")
        .expr_as(super::invite_org(), "org")
        .expr_as(super::invite_address(), "address")
        .expr_as(
            grant("users.manage").and(grant("users.roles.manage")),
            "manage",
        )
        .expr_as(grant("finance.gross.read"), "finance")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("organisations.manage"), "organisations")
        .expr_as(grant("mail.settings.manage"), "mail")
        .expr_as(role("admin"), "admin")
        .expr_as(role("management"), "management")
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_lms_clients"), "client")
                    .and_where(Expr::col(("client", "organisation_id")).eq(super::invite_org()))
                    .take(),
            ),
            "client",
        )
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")))
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .and_where(path().is_in([
            "/rpc/reserve_account_creation",
            "/rpc/reserve_participant_account_creation",
            "/rpc/reserve_account_invitation",
            "/rpc/reserve_company_participant_invitation",
            "/rpc/reserve_class_participant_invitation",
            "/rpc/reserve_invitation_delivery_retry",
        ]))
        .take()
}

pub(super) fn invite_company() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "edition"),
            ("a", "enabled"),
            ("a", "path"),
            ("a", "request_key"),
            ("a", "source_id"),
            ("a", "org"),
            ("a", "address"),
            ("a", "manage"),
            ("a", "finance"),
            ("a", "courses"),
            ("a", "organisations"),
            ("a", "mail"),
            ("a", "admin"),
            ("a", "management"),
            ("a", "client"),
        ])
        .from_as(("private", "account_invite_actor"), "a")
        .and_where(
            Expr::col(("a", "enabled")).and(
                Expr::col(("a", "path"))
                    .eq("/rpc/reserve_participant_account_creation")
                    .and(Expr::col(("a", "manage")))
                    .and(Expr::col(("a", "courses")))
                    .or(Expr::col(("a", "path"))
                        .eq("/rpc/reserve_class_participant_invitation")
                        .and(Expr::col(("a", "courses")).or(Expr::col(("a", "client")))))
                    .or(Expr::col(("a", "path"))
                        .eq("/rpc/reserve_company_participant_invitation")
                        .and(
                            Expr::col(("a", "courses"))
                                .or(Expr::col(("a", "client")))
                                .or(Expr::col(("a", "organisations"))),
                        ))
                    .or(Expr::col(("a", "path"))
                        .eq("/rpc/reserve_invitation_delivery_retry")
                        .and(
                            Expr::col(("a", "manage"))
                                .and(Expr::col(("a", "mail")))
                                .and(Expr::col(("a", "courses")).or(Expr::col(("a", "client")))),
                        )),
            ),
        )
        .take()
}

pub(super) fn invite_academy() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "admin"), ("p", "installation_id")])
        .expr_as(super::invite_key(), "request_key")
        .expr_as(super::invite_source(), "source_id")
        .expr_as(super::invite_org(), "org")
        .expr_as(super::invite_address(), "address")
        .from_as(("private", "academy_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "installation_identity"),
            "p",
            Expr::col(("p", "singleton")),
        )
        .and_where(Expr::col(("a", "administrator")))
        .and_where(
            Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                .lt(Expr::col(("a", "expires_at"))),
        )
        .and_where(
            path().eq("/rpc/reserve_academy_account").or(path()
                .eq("/rpc/academy_reserve_invitation_delivery_retry")
                .and(Expr::col(("a", "admin")))
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "role_permissions"), "rp")
                        .and_where(Expr::col(("rp", "role")).eq("admin"))
                        .and_where(Expr::col(("rp", "permission")).eq("mail.settings.manage"))
                        .take(),
                ))),
        )
        .take()
}

fn role(role: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_roles"), "r")
            .and_where(Expr::col(("r", "role")).eq(role))
            .take(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn invitation_scope_retains_actor_and_path_gates() {
        let actor = account_invite_actor().to_string(PostgresQueryBuilder);
        assert!(actor.contains("reader_identity"));
        assert!(actor.contains("request.path"));
        assert!(actor.contains("reader_lms_clients"));

        let company = invite_company().to_string(PostgresQueryBuilder);
        assert!(company.contains("reserve_class_participant_invitation"));
        assert!(company.contains("reserve_invitation_delivery_retry"));

        let academy = invite_academy().to_string(PostgresQueryBuilder);
        assert!(academy.contains("academy_actor"));
        assert!(academy.contains("mail.settings.manage"));
    }
}
