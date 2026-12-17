use crate::commands::{Commands, filtered_member, member, path, scalar_field, setting, uid};
use sea_query::{Expr, ExprTrait, Func, Query};
use std::io::{self, Write};

const ACADEMY_SUBSCRIBE: &str = "/rpc/academy_subscribe_course_webhook";
const ACADEMY_REVOKE: &str = "/rpc/academy_revoke_course_webhook";
const ACCOUNTING_SUBSCRIBE: &str = "/rpc/company_accounting_webhook_subscribe";
const COMPANY: &str = "integration_company";

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let admin = || Expr::col("administrator");
    let internal = || Expr::col("internal");
    let active = || Expr::col("archived_at").is_null();

    let active_company = Expr::from(
        Query::select()
            .column("company")
            .from(("private", COMPANY))
            .and_where(active())
            .take(),
    );
    c.install_built(
        "integration_academy_",
        super::company(admin().and(internal().not())),
        &[
            (
                "create",
                "id,organisation_id,label,secret_hash,issued_by,expires_at,purpose",
                "private.company_integration_keys",
                path()
                    .eq(ACADEMY_SUBSCRIBE)
                    .and(Expr::col("organisation_id").eq(active_company))
                    .and(Expr::col("issued_by").eq(uid()))
                    .and(Expr::col("purpose").eq("academy-webhook")),
                "select(id),insert(organisation_id,label,secret_hash,issued_by,expires_at,purpose)",
            ),
            (
                "revoke",
                "id,version,revoked_at",
                "private.company_integration_keys",
                path()
                    .eq(ACADEMY_REVOKE)
                    .and(Expr::col("purpose").eq("academy-webhook"))
                    .and(super::selected_key()),
                "select,update(version,revoked_at)",
            ),
        ],
    )?;

    let subscribe_path = internal()
        .not()
        .and(path().eq(ACADEMY_SUBSCRIBE))
        .or(internal().and(path().eq("/rpc/company_course_webhook_subscribe")))
        .or(Expr::col("accounting").and(path().eq(ACCOUNTING_SUBSCRIBE)));
    let purpose =
        Expr::case(scalar_field(COMPANY, "internal"), "course-index").finally("academy-webhook");
    let eligible = Query::select()
        .columns(["id", "version"])
        .from(("private", "integration_candidates"))
        .and_where(Expr::col("issuer_authorized"))
        .and_where(Expr::col("revoked").not())
        .and_where(Expr::col("expires_at").gt(Func::cust("pg_catalog.statement_timestamp")))
        .and_where(Expr::col("purpose").eq(purpose))
        .take();
    let premium = Expr::from(
        Query::select()
            .expr(
                internal().not().or(Expr::col("premium_admin")
                    .and(Expr::col("platform"))
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation"))),
            )
            .from(("private", COMPANY))
            .take(),
    );
    let issuer = Expr::col("accounting_issuer")
        .is_null()
        .and(path().ne(ACCOUNTING_SUBSCRIBE))
        .or(Expr::col("accounting_issuer")
            .eq(uid())
            .and(path().eq(ACCOUNTING_SUBSCRIBE))
            .and(scalar_field(COMPANY, "accounting")));
    let hook = Expr::tuple([
        Expr::col("integration_id"),
        Expr::col("integration_version"),
    ])
    .in_subquery(eligible)
    .and(Expr::col("premium_events").not().or(premium))
    .and(Expr::col("destination").eq(setting("luminovia.integration_alias")))
    .and(issuer);
    c.install_built("integration_subscribe_",super::company(admin().and(active()).and(subscribe_path)),&[
        ("key","id","private.company_integration_keys",super::selected_key(),"select,update(id)"),
        ("hook","id,integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer","private.company_course_webhooks",hook,"select(id),insert(integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer)"),
    ])?;
    let cancel_path = internal()
        .and(path().eq("/rpc/company_course_webhook_revoke"))
        .or(internal().not().and(path().eq(ACADEMY_REVOKE)));
    c.install_built(
        "integration_cancel_",
        super::company(admin().and(cancel_path)),
        &[
            (
                "hook",
                "id,revoked_at",
                "private.company_course_webhooks",
                Expr::col("id")
                    .eq(scalar_field(COMPANY, "subscription"))
                    .and(member("id", "integration_hooks", "id")),
                "select,update(revoked_at)",
            ),
            (
                "deliveries",
                "subscription_id,state,lease_token",
                "private.company_course_webhook_deliveries",
                filtered_member(
                    "subscription_id",
                    "integration_cancel_hook",
                    "id",
                    Expr::col("revoked_at").is_not_null(),
                ),
                "select(subscription_id,state),update(state,lease_token)",
            ),
        ],
    )
}
