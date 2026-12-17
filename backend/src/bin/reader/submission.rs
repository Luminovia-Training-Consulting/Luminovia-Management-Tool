//! Lecturer-owned submissions. The current idempotency key limits insert
//! targets, including the subsequent item, credit and audit records.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

#[path = "submission/locks.rs"]
mod locks;
#[path = "submission/reads.rs"]
mod reads;
#[path = "submission/receipt.rs"]
mod receipt;
#[path = "submission/review.rs"]
mod review;
#[path = "submission/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("submission_actor", reads::submission_actor()),
    built_view!("submission_evidence", reads::submission_evidence()),
    built_view!("invoice_review_terms", review::invoice_review_terms()),
    built_view!("submission_previous", reads::submission_previous()),
    built_view!("submission_items", reads::submission_items()),
    built_view!("submission_receipt", receipt::submission_receipt()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    locks::commands(c)?;
    write::commands(c)
}
