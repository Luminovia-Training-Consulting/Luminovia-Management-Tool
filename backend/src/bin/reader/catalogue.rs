//! Account, company and course record facts. The target key and actor are
//! derived separately to keep the actor stable across nested writes.
use super::{Projection, commands::Commands};
use sea_query::{Expr, Query};

#[path = "catalogue/directory.rs"]
mod directory;
#[path = "catalogue/facts.rs"]
mod facts;
#[cfg(test)]
#[path = "catalogue/tests.rs"]
mod tests;
#[path = "catalogue/write_company.rs"]
mod write_company;
#[path = "catalogue/write_roles.rs"]
mod write_roles;
#[path = "catalogue/write_topics.rs"]
mod write_topics;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("catalogue_actor", directory::catalogue_actor()),
    built_view!("company_directory", directory::company_directory()),
    built_view!(
        "company_directory_memberships",
        directory::company_directory_memberships()
    ),
    built_view!(
        "company_directory_contacts",
        directory::company_directory_contacts()
    ),
    built_view!(
        "company_directory_notes",
        directory::company_directory_notes()
    ),
    built_view!("catalogue_people", directory::catalogue_people()),
    built_view!("catalogue_roles", directory::catalogue_roles()),
    built_view!("catalogue_topics", facts::catalogue_topics()),
    built_view!("catalogue_company", facts::catalogue_company()),
    built_view!("catalogue_visibility", facts::catalogue_visibility()),
    built_view!("catalogue_licence", facts::catalogue_licence()),
    built_view!("takeover_people", facts::takeover_people()),
    built_view!("takeover_companies", facts::takeover_companies()),
    built_view!("other_active_admin", facts::other_active_admin()),
];
fn actor_check(predicate: Expr) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .expr(predicate)
                .from(("private", "catalogue_actor"))
                .take()
                .into(),
        ),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write_roles::commands(c)?;
    write_company::commands(c)?;
    write_topics::commands(c)
}
