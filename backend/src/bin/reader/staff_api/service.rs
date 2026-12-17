use super::active;
use crate::commands::{Commands, member, path, scalar_field, setting, uid};
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgBinOper};

pub(super) fn mail(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let gate = path()
        .eq("/rpc/queue_mail_connection_test")
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "oversight_actor"))
                .and_where(Expr::col("mail"))
                .and_where(Expr::col("writable"))
                .take(),
        ));
    let internal = scalar_field("oversight_actor", "edition").eq("internal");
    let protocol = Expr::col("protocol")
        .eq("smtp")
        .or(Expr::col("protocol").eq("imap").and(internal));
    let defs = [
        (
            "installation",
            "singleton",
            "private.installation_identity",
            Expr::col("singleton").and(Expr::col("edition").ne("internal")),
            "select,update(singleton)",
        ),
        (
            "profile",
            "id",
            "public.profiles",
            active(),
            "select,update(id)",
        ),
        (
            "roles",
            "role,user_id",
            "public.user_roles",
            Expr::col("user_id").eq(uid()),
            "select,update(user_id)",
        ),
        (
            "tests",
            "id,protocol,settings_version,requested_by",
            "private.mail_connection_tests",
            Expr::col("requested_by").eq(uid()).and(protocol),
            "select(id),insert(protocol,settings_version,requested_by)",
        ),
        (
            "log",
            "actor_id,settings_version,action,details",
            "private.mail_configuration_audit",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("action").is_in(["smtp_tested", "imap_tested"])),
            "insert",
        ),
    ];
    c.install_built("staff_mail_", gate, &defs)
}

fn account() -> Expr {
    let user: Expr = Func::cust("pg_catalog.to_jsonb")
        .arg(Expr::col("users"))
        .into();
    let until = user
        .clone()
        .binary(PgBinOper::CastJsonField, "banned_until")
        .cast_as("timestamptz");
    member("id", "staff_token_profile", "id")
        .and(Expr::col("email_confirmed_at").is_not_null())
        .and(
            user.binary(PgBinOper::CastJsonField, "deleted_at")
                .is_null(),
        )
        .and(Func::coalesce([
            until.lte(Func::cust("pg_catalog.now")),
            Expr::val(true),
        ]))
}

// Match the digest inside the access boundary. Never return it to the caller.
pub(super) fn token(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let gate = path().eq("/rpc/use_account_api_token").and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "installation_identity"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("edition").eq("internal"))
            .take(),
    ));
    let digest = Func::cust("NULLIF")
        .arg(setting("luminovia.service_digest"))
        .arg("");
    let matched = Expr::col("id")
        .cast_as("text")
        .eq(setting("luminovia.service_token"))
        .and(Expr::col("secret_hash").eq(Func::cust("pg_catalog.decode").arg(digest).arg("hex")));
    let profile = || member("user_id", "staff_token_profile", "id");
    let defs = [
        (
            "meter",
            "id,user_id,scopes,expires_at,revoked_at,window_started_at,window_requests,last_used_at",
            "private.account_api_tokens",
            matched,
            "select,update(window_started_at,window_requests,last_used_at)",
        ),
        (
            "profile",
            "id",
            "public.profiles",
            member("id", "staff_token_meter", "user_id").and(Expr::col("active")),
            "select,update(id)",
        ),
        ("account", "id", "auth.users", account(), "select"),
        (
            "grants",
            "user_id,scopes",
            "private.account_api_access",
            profile(),
            "select",
        ),
        (
            "rights",
            "user_id,role",
            "public.user_roles",
            profile().and(Expr::col("role").is_in(["admin", "management"])),
            "select",
        ),
        (
            "permissions",
            "role,permission",
            "public.role_permissions",
            member("role", "staff_token_rights", "role")
                .and(Expr::col("permission").is_in(["courses.manage", "jobs.manage"])),
            "select",
        ),
    ];
    c.install_built("staff_token_", gate, &defs)
}
