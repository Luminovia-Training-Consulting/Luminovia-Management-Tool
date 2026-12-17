//! Scope each marketplace operation to the signed-in actor, original
//! assignment and offer. Prices and schedule decisions live in Rust.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

#[path = "replacements/assignments.rs"]
mod assignments;
#[path = "replacements/board.rs"]
mod board;
#[path = "replacements/parties.rs"]
mod parties;
#[path = "replacements/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("swap_assignments_v2", assignments::swap_assignments_v2()),
    built_view!("swap_job_times", assignments::swap_job_times()),
    built_view!("swap_board", board::swap_board()),
    built_view!("swap_times", board::swap_times()),
    built_view!("swap_parties", parties::swap_parties()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn replacement_write_grants_keep_insert_and_update_separate() {
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("reader_fixture"))).unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    for marker in [
        "grant select,update(status,version,replacement_claim_id,completed_at) on private.swap_write_offers",
        "grant insert,select(id) on private.swap_write_new",
        "grant select,insert(user_id,kind,resource_id) on private.swap_write_notices",
        "grant insert on private.swap_write_events",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
