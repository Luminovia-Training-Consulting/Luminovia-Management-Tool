//! Invoice review cases. Read only the actor's claims or cases within the
//! finance role. Keep submitted evidence separate from corrected schedules.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

#[path = "invoice_cases/claims.rs"]
mod claims;
#[path = "invoice_cases/requests.rs"]
mod requests;
#[path = "invoice_cases/schedule.rs"]
mod schedule;
#[path = "invoice_cases/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("case_actor", claims::case_actor()),
    built_view!("case_claims", claims::case_claims()),
    built_view!("case_sessions", schedule::case_sessions()),
    built_view!("case_schedule", schedule::case_schedule()),
    built_view!("case_requests", requests::case_requests()),
];

pub(super) fn commands(access: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(access)
}

#[test]
fn invoice_cases_keep_distinct_submission_resolution_and_audit_grants() {
    let mut out = Vec::new();
    commands(&mut Commands::new(&mut out, Some("reader_fixture"))).unwrap();
    let sql = String::from_utf8(out).unwrap();
    for grant in [
        "grant select,insert(claim_id,requested_by,request_id,reason) on private.case_submit",
        "grant select,update(status,resolved_by,resolved_at,resolution_note) on private.case_resolve",
        "grant insert on private.case_audit",
    ] {
        assert!(sql.contains(grant), "{sql}");
    }
}
