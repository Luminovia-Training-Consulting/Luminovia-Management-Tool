//! The directory exposes only the identity columns used by account management.
//! Membership changes and role reviews use a single transaction-local target.
use super::{Projection, commands::Commands};

#[path = "staff_accounts/read.rs"]
mod read;
#[path = "staff_accounts/write.rs"]
mod write;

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
