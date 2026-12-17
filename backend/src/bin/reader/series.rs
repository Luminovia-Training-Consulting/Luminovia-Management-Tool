//! Scope financial evidence by claim before resolving payments or approvals.
use super::{
    Projection,
    commands::{Commands, scalar_field},
};
use sea_query::Expr;
use std::io::{self, Write};

#[path = "series/read.rs"]
mod read;
#[path = "series/write.rs"]
mod write;

fn finance() -> Expr {
    scalar_field("case_actor", "finance")
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("series_versions", read::versions()),
    built_view!("series_terms", read::terms()),
    built_view!("series_contracts", read::contracts()),
    built_view!("series_exceptions", read::exceptions()),
    built_view!("series_approvals", read::approvals()),
    built_view!("series_corrections", read::corrections()),
    built_view!("series_repayments", read::repayments()),
    built_view!("series_items", read::items()),
    built_view!("series_payments", read::payments()),
];

pub(super) fn commands(access: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(access)
}
