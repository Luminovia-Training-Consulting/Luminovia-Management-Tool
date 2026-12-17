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
