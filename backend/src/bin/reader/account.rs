//! Account projections separate the independent guest name editor from staff
//! preferences and exact document-version access.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

#[path = "account/pictures.rs"]
mod pictures;
#[path = "account/read.rs"]
mod read;
#[path = "account/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("account_options", read::account_options()),
    built_view!("account_personal", read::account_personal()),
    built_view!("account_dashboard", read::account_dashboard()),
    built_view!("account_contacts", read::account_contacts()),
    built_view!("account_pictures", pictures::statement()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}
