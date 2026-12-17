//! Signed reservations only. Delivery credentials, claims and completion are
//! intentionally absent. All queries are bound to an actor and request path.
use super::{Projection, commands::Commands};
use crate::commands::{setting, setting_uuid};
use sea_query::Expr;

#[path = "invitations_admin/history.rs"]
mod history;
#[path = "invitations_admin/scope.rs"]
mod scope;
#[path = "invitations_admin/write.rs"]
mod write;

fn invite_key() -> Expr {
    setting_uuid("luminovia.invite_key")
}

fn invite_source() -> Expr {
    setting_uuid("luminovia.invite_source")
}

fn invite_org() -> Expr {
    setting_uuid("luminovia.invite_org")
}

fn invite_address() -> Expr {
    setting("luminovia.invite_address")
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("account_invite_actor", scope::account_invite_actor()),
    built_view!("invite_company", scope::invite_company()),
    built_view!("invite_academy", scope::invite_academy()),
    built_view!("invite_retry_scope", history::invite_retry_scope()),
    built_view!("invite_address_taken", history::invite_address_taken()),
    built_view!(
        "invite_academy_activity",
        history::invite_academy_activity()
    ),
    built_view!("invite_previous", history::invite_previous()),
    built_view!("invite_recent", history::invite_recent()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
