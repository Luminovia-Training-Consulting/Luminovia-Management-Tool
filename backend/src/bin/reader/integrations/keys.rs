use crate::commands::{Commands, member, path, scalar_field, uid};
use sea_query::{Expr, ExprTrait};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let allowed_key = super::selected_key().and(Expr::col("purpose").ne("academy-webhook"));
    let audit = Expr::col("action")
        .is_in([
            "integration.created",
            "integration.rotated",
            "integration.revoked",
        ])
        .and(member("resource_id", "integration_keys", "id"))
        .or(Expr::col("action")
            .is_in(["integration.webhook_created", "integration.webhook_revoked"])
            .and(member("resource_id", "integration_hooks", "id")));
    c.install_built(
        "integration_lock_",
        super::company(Expr::val(true)),
        &[
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(role)",
            ),
            (
                "academy",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton")
                    .and(Expr::col("edition").ne("internal"))
                    .and(scalar_field("integration_company", "administrator")),
                "select,update(singleton)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id").eq(scalar_field("integration_company", "company")),
                "select,update(id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id").eq(uid()).and(audit),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "integration_manage_",
        super::company(Expr::col("archived_at").is_null()).and(path().is_in(["/rpc/issue_company_integration_key", "/rpc/issue_scoped_company_integration_key"])),
        &[
            ("create","id,organisation_id,label,secret_hash,issued_by,expires_at,purpose,version","private.company_integration_keys",
            Expr::col("organisation_id").eq(scalar_field("integration_company","company")).and(Expr::col("issued_by").eq(uid())).and(Expr::col("purpose").is_in(["course-index","course-enrolment","course-report"])),
            "select(id,version),insert(organisation_id,label,secret_hash,issued_by,expires_at,purpose)"),
            ("rotate","id,version,revoked_at,purpose,label,secret_hash,issued_by,expires_at,window_requests,window_started_at","private.company_integration_keys",allowed_key.clone(),"select(id,version,revoked_at,purpose),update(label,secret_hash,issued_by,expires_at,version,window_requests,window_started_at)"),
        ],
    )?;
    c.install_built(
        "integration_revoke_",
        path().eq("/rpc/revoke_company_integration_key"),
        &[(
            "key",
            "id,version,revoked_at",
            "private.company_integration_keys",
            allowed_key,
            "select,update(version,revoked_at)",
        )],
    )
}
