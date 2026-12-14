//! Read-only cutover evidence. Fail closed on missing, mixed, unknown or
//! duplicated rows. This command cannot register a job or advance a cursor.
use super::JOBS;
use luminovia_backend::identifiers::UserId;
use std::{
    collections::BTreeSet,
    io::{self, Read},
};

const BAD: &str = "schedule ownership incomplete";
pub(crate) fn verify(installation: &str) -> Result<(), &'static str> {
    installation.parse::<UserId>().map_err(|_| BAD)?;
    let mut input = String::new();
    io::stdin()
        .take(8193)
        .read_to_string(&mut input)
        .map_err(|_| BAD)?;
    if input.len() > 8192 {
        return Err(BAD);
    }
    let mut expected = JOBS
        .iter()
        .map(|(name, _, _)| format!("maintenance|{name}|t"))
        .collect::<BTreeSet<_>>();
    expected.extend([
        "publication|job|t".into(),
        "publication|course|t".into(),
        "alerts|t|t".into(),
        format!("identity|{installation}|internal"),
        format!("auth-events|{installation}|t"),
        "trigger|capture_auth_account_activity|D".into(),
        // A compiler-compatible scheduler still needs the current facts.
        "contract-facts|user_id|uuid".into(),
        "offer|creation_origin|present".into(),
    ]);
    for line in input.lines() {
        if !expected.remove(line) {
            return Err(BAD);
        }
    }
    if !expected.is_empty() {
        return Err(BAD);
    }
    println!("native-schedules-v1");
    Ok(())
}
