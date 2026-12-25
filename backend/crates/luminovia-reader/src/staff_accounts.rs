//! The directory exposes only the identity columns used by account management.
//! Membership changes and role reviews use a single transaction-local target.
use super::{Projection, commands::Commands};

mod read {
    //! Account directory facts with route-local role and membership access.
    use crate::commands::{path, scalar_field};
    use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Order, Query, SelectStatement};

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
        // Staff may resend setup for an imported account with a pending password
        // or an unconfirmed invitation (admin/owner for any unconfirmed active
        // account). Only status and timestamps are exposed, never a token.
        let pending = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "account_password_setup"), "pw")
                .and_where(Expr::col(("pw", "user_id")).equals(("p", "id")))
                .take(),
        );
        let invited = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "invitation_requests"), "i")
                .and_where(Expr::col(("i", "auth_user_id")).equals(("p", "id")))
                .and_where(Expr::col(("i", "status")).eq("sent"))
                .take(),
        );
        let invite_match = || {
            Expr::col(("i", "auth_user_id"))
                .equals(("p", "id"))
                .or(
                    Expr::from(Func::cust("pg_catalog.lower").arg(Expr::col(("i", "email")))).eq(
                        Expr::from(Func::cust("pg_catalog.lower").arg(Expr::col(("u", "email")))),
                    ),
                )
        };
        let invite_status = Query::select()
            .column(("i", "status"))
            .from_as(("public", "invitation_requests"), "i")
            .and_where(invite_match())
            .order_by(("i", "created_at"), Order::Desc)
            .order_by(("i", "id"), Order::Desc)
            .limit(1)
            .take();
        let invite_sent_at_subquery = Query::select()
            .expr(Func::coalesce([
                Expr::col(("i", "completed_at")),
                Expr::col(("i", "created_at")),
            ]))
            .from_as(("public", "invitation_requests"), "i")
            .and_where(invite_match())
            .order_by(("i", "created_at"), Order::Desc)
            .order_by(("i", "id"), Order::Desc)
            .limit(1)
            .take();
        let invite_sent_at = Func::coalesce([
            Expr::SubQuery(None, Box::new(invite_sent_at_subquery.into())),
            Expr::col(("u", "invited_at")),
        ]);
        let internal = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_installation"))
                .and_where(Expr::col("edition").eq("internal"))
                .take(),
        );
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
            .expr_as(
                internal
                    .and(actor_field("roles"))
                    .and(
                        actor_field("admin")
                            .or(actor_field("owner"))
                            .or(actor_field("management")),
                    )
                    .and(Expr::col(("p", "id")).ne(actor_field("id")))
                    .and(Expr::col(("p", "active")))
                    .and(
                        pending.or(Expr::col(("u", "email_confirmed_at"))
                            .is_null()
                            .and(invited.or(actor_field("admin")).or(actor_field("owner")))),
                    ),
                "setup_pending",
            )
            .columns([("u", "email_confirmed_at"), ("u", "last_sign_in_at")])
            .expr_as(
                Expr::SubQuery(None, Box::new(invite_status.into())),
                "invite_status",
            )
            .expr_as(invite_sent_at, "invite_sent_at")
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
        for field in [
            "setup_pending",
            "account_password_setup",
            "email_confirmed_at",
            "last_sign_in_at",
            "invite_status",
            "invite_sent_at",
            "invited_at",
            "invitation_requests",
            "sent",
            "reader_installation",
            "internal",
            "roles",
            "management",
            "admin",
            "owner",
            "active",
        ] {
            assert!(people.contains(field), "{people}");
        }
        assert!(roles.contains("staff_accounts_actor"));
        assert!(roles.contains("target"));
        assert!(roles.contains("memberships"));
    }
}
mod write {
    use crate::commands::{Commands, member, path, scalar_field, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    fn actor(field: &'static str) -> Expr {
        Expr::col(("a", field))
    }

    fn target_roles(roles: &[&'static str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "r")
                .and_where(Expr::col(("r", "user_id")).equals(("a", "target")))
                .and_where(Expr::col(("r", "role")).is_in(roles.iter().copied()))
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let own = actor("target")
            .equals(("a", "id"))
            .and(actor("admin").or(actor("owner")));
        let management = actor("management").and(target_roles(&["admin", "management"]).not());
        let ordinary = actor("ordinary").and(
            target_roles(&[
                "admin",
                "management",
                "lecturer",
                "senior_lecturer",
                "client",
                "guest",
                "participant",
            ])
            .not(),
        );
        let delegated = actor("target")
            .ne(actor("id"))
            .and(actor("roles"))
            .and(actor("admin").or(management).or(ordinary));
        let scope = Query::select()
            .expr(1)
            .from_as(("private", "staff_accounts_actor"), "a")
            .and_where(actor("memberships"))
            .and_where(own.or(delegated))
            .take();
        let target = scalar_field("staff_accounts_actor", "target");
        c.install_built(
            "staff_accounts_",
            path()
                .eq("/rpc/manage_client_organisation")
                .and(Expr::exists(scope)),
            &[
                (
                    "target",
                    "id,active",
                    "public.profiles",
                    Expr::col("id").eq(target.clone()),
                    "select,update(id)",
                ),
                (
                    "company",
                    "id,archived_at",
                    "public.organisations",
                    Expr::col("id").eq(setting_uuid("luminovia.staff_company")),
                    "select,update(id)",
                ),
                (
                    "memberships",
                    "user_id,organisation_id,removed_at",
                    "public.client_organisation_memberships",
                    Expr::col("user_id").eq(target.clone()).and(member(
                        "organisation_id",
                        "staff_accounts_company",
                        "id",
                    )),
                    "select,insert,update(removed_at)",
                ),
                (
                    "audit",
                    "actor_id,resource_id,action,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(
                            Expr::col("action")
                                .is_in(["client.membership_added", "client.membership_removed"]),
                        )
                        .and(Expr::col("resource_id").eq(target)),
                    "insert",
                ),
            ],
        )
    }

    #[test]
    fn membership_writes_keep_target_authority_and_narrow_grants() {
        let mut buffer = Vec::new();
        commands(&mut Commands::new(&mut buffer, Some("reader_fixture"))).unwrap();
        let sql = String::from_utf8(buffer).unwrap();
        for marker in [
            "/rpc/manage_client_organisation",
            "luminovia.staff_company",
            r#""a"."target" <> "a"."id""#,
            r#""r"."user_id" = "a"."target""#,
            "grant select,insert,update(removed_at) on private.staff_accounts_memberships",
            "grant insert on private.staff_accounts_audit",
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("staff_accounts_actor", read::staff_accounts_actor()),
    built_view!(
        "staff_accounts_permissions",
        read::staff_accounts_permissions()
    ),
    built_view!("staff_accounts_people", read::staff_accounts_people()),
    built_view!("staff_accounts_roles", read::staff_accounts_roles()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
