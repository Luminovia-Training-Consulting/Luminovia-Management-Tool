use crate::commands::{Commands, filtered_member, member, path, setting, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

fn exists(table: &'static str, condition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", table))
            .and_where(condition)
            .take(),
    )
}
fn action() -> Expr {
    setting("luminovia.support_action")
}
fn visible(column: &'static str) -> Expr {
    member(column, "academy_support_visible", "id")
}

pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let own = || Expr::col("user_id").eq(uid());
    let active = || Expr::col("id").eq(uid()).and(Expr::col("active"));
    let actor = || Expr::col("actor_id").eq(uid());
    let singleton = || {
        Expr::col("singleton").and(Expr::col("edition").ne("internal").or(path().is_in([
            "/rpc/save_academy_white_label",
            "/rpc/clear_academy_public_logo",
        ])))
    };
    let admin = || exists("academy_support_actor", Expr::col("local_admin"));
    let licensed = || Expr::col("licensed");
    let appearance = "/rpc/academy_save_appearance";
    c.install_built(
        "academy_personal_write_",
        path()
            .is_in(["/rpc/academy_save_display_name", appearance])
            .and(exists("academy_personal_actor", Expr::val(true))),
        &[
            (
                "installation",
                "installation_id",
                "private.installation_identity",
                singleton(),
                "select,update(installation_id)",
            ),
            (
                "account",
                "id,display_name,locale",
                "public.profiles",
                active(),
                "select,update(display_name,locale)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                own(),
                "select,update(role)",
            ),
            (
                "ui",
                "user_id,theme,version,updated_at",
                "private.account_ui_preferences",
                own().and(path().eq(appearance)),
                "select,insert(user_id),update(theme,version,updated_at)",
            ),
        ],
    )?;
    let own_grant = || Expr::col("grantee_id").eq(uid());
    c.install_built(
        "academy_support_lock_",
        exists("academy_support_actor", Expr::val(true)),
        &[
            (
                "installation",
                "installation_id",
                "private.installation_identity",
                filtered_member(
                    "installation_id",
                    "academy_support_actor",
                    "installation_id",
                    licensed(),
                )
                .and(action().is_in(["read", "grant"])),
                "select,update(installation_id)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                active().and(admin()),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                own().and(admin()),
                "select,update(role)",
            ),
            (
                "grant",
                concat!(
                    "id,grantee_id,grantee_email,granted_by,scope,",
                    "course_id,purpose,duration_minutes,granted_at,",
                    "expires_at,revoked_at,revoked_by",
                ),
                "private.academy_support_grants",
                visible("id").and(
                    action()
                        .eq("audit")
                        .or(action().eq("read").and(own_grant())),
                ),
                "select,update(id)",
            ),
        ],
    )?;
    let target = Query::select()
        .columns(["installation_id", "grant_id"])
        .from(("private", "academy_support_actor"))
        .and_where(licensed())
        .take();
    let grantee = Query::select()
        .columns(["id", "email"])
        .from(("private", "academy_support_recipient_lookup"))
        .take();
    let issue = action()
        .eq("grant")
        .and(Expr::col("granted_by").eq(uid()))
        .and(Expr::tuple([Expr::col("installation_id"), Expr::col("id")]).in_subquery(target))
        .and(
            Expr::tuple([Expr::col("grantee_id"), Expr::col("grantee_email")]).in_subquery(grantee),
        )
        .and(
            Expr::col("scope")
                .eq("installation")
                .and(Expr::col("course_id").is_null())
                .or(Expr::col("scope").eq("course").and(member(
                    "course_id",
                    "academy_support_course_facts",
                    "id",
                ))),
        );
    c.install_built(
        "academy_support_mutate_",
        admin(),
        &[
            (
                "issue",
                concat!(
                    "id,installation_id,grantee_id,grantee_email,",
                    "granted_by,scope,course_id,purpose,",
                    "duration_minutes,granted_at,expires_at",
                ),
                "private.academy_support_grants",
                issue,
                "insert",
            ),
            (
                "revoke",
                "id,revoked_at,revoked_by",
                "private.academy_support_grants",
                action().eq("revoke").and(visible("id")),
                "select,update(revoked_at,revoked_by)",
            ),
        ],
    )?;
    let current_grant = own_grant()
        .and(Expr::col("revoked_at").is_null())
        .and(Expr::col("expires_at").gt(sea_query::Func::cust("pg_catalog.statement_timestamp")));
    c.install_built(
        "academy_support_record_",
        action().eq("read").and(exists(
            "academy_support_actor",
            Expr::col("recipient").and(licensed()),
        )),
        &[(
            "read",
            "grant_id,actor_id,accessed_at",
            "private.academy_support_reads",
            actor().and(filtered_member(
                "grant_id",
                "academy_support_visible",
                "id",
                current_grant,
            )),
            "insert",
        )],
    )?;
    let brand = "/rpc/save_academy_white_label";
    let logo = "/rpc/clear_academy_public_logo";
    let icon = "/rpc/clear_academy_pwa_icon";
    let pin = |route| Expr::col("singleton").and(path().eq(route));
    let resource = || Expr::col("resource_id").is_null();
    let label_audit = Expr::col("action")
        .eq("academy.white_label.changed")
        .and(member(
            "resource_id",
            "academy_brand_admin",
            "installation_id",
        ))
        .or(Expr::col("action")
            .is_in(["academy.branding.changed", "academy.brand_links.changed"])
            .and(resource()));
    let audit = actor().and(
        path()
            .eq(brand)
            .and(label_audit)
            .or(path()
                .eq(logo)
                .and(Expr::col("action").eq("academy.logo.changed"))
                .and(resource()))
            .or(path()
                .eq(icon)
                .and(Expr::col("action").eq("academy.pwa_icon.changed"))
                .and(resource())),
    );
    c.install_built(
        "academy_brand_mutate_",
        exists("academy_brand_admin", Expr::val(true)),
        &[
            (
                "installation",
                "installation_id",
                "private.installation_identity",
                singleton(),
                "select,update(installation_id)",
            ),
            (
                "actor",
                "id",
                "public.profiles",
                active(),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                own(),
                "select,update(role)",
            ),
            (
                "name",
                "version,name,short_name,theme_color",
                "private.academy_public_branding",
                pin(brand),
                "select,update(version,name,short_name,theme_color)",
            ),
            (
                "links",
                "version,support_url,privacy_url,legal_url,terms_url",
                "private.academy_public_brand_links",
                pin(brand),
                "select,update(version,support_url,privacy_url,legal_url,terms_url)",
            ),
            (
                "logo",
                "version,png,scanner",
                "private.academy_public_logo",
                pin(logo),
                "select(version),update(version,png,scanner)",
            ),
            (
                "icon",
                "version,icon_192,icon_512,maskable_512,scanners",
                "private.academy_pwa_icon",
                pin(icon),
                "select(version),update(version,icon_192,icon_512,maskable_512,scanners)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )?;
    let subject = |column| member(column, "academy_customer_subject", "id");
    c.install_built(
        "academy_customer_mutate_",
        exists("academy_customer_subject", Expr::val(true)),
        &[
            (
                "organisation",
                "id",
                "public.organisations",
                subject("id"),
                "select,update(id)",
            ),
            (
                "settings",
                "organisation_id,revision,settings",
                "private.academy_customer_settings",
                subject("organisation_id"),
                concat!(
                    "select,insert(organisation_id,revision,settings),",
                    "update(revision,settings)",
                ),
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                actor()
                    .and(Expr::col("action").eq("academy.white_label.changed"))
                    .and(subject("resource_id")),
                "insert",
            ),
        ],
    )
}

#[test]
fn support_writer_keeps_issue_and_revoke_column_privileges() {
    let mut output = Vec::new();
    commands(&mut Commands::new(
        &mut output,
        Some("academy_support_test"),
    ))
    .unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("academy_support_recipient_lookup"));
    assert!(sql.contains("grant insert on private.academy_support_mutate_issue"));
    assert!(sql.contains(
        "grant select,update(revoked_at,revoked_by) on private.academy_support_mutate_revoke"
    ));
}
