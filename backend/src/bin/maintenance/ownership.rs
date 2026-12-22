//! Read-only cutover evidence. Fail closed on missing, mixed, unknown or
//! duplicated rows. This command cannot register a job or advance a cursor.
#[path = "../storage/auth_fences.rs"]
mod auth_fences;
use super::JOBS;
use luminovia_backend::identifiers::UserId;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{self, Read},
};

const BAD: &str = "schedule ownership incomplete";
const LIMIT: usize = 8192;
const FENCE: &str = "O|private|track_auth_account_password_setup|";
const TRIGGER: &str = "CREATE TRIGGER portal_z_password_setup_after_auth_change AFTER INSERT OR UPDATE ON auth.users FOR EACH ROW EXECUTE FUNCTION private.track_auth_account_password_setup()";

pub(crate) fn emit() -> Result<(), &'static str> {
    use std::io::Write;
    io::stdout()
        .lock()
        .write_all(super::schedule_dao::render().as_bytes())
        .map_err(|_| BAD)
}

#[derive(Clone, Copy)]
enum Evidence {
    InstalledDigest,
    Source,
}

impl Evidence {
    fn accepts(self, line: &str) -> bool {
        let marker = match self {
            Self::InstalledDigest => "password-fence|",
            Self::Source => "password-fence-source|",
        };
        let Some((payload, trigger)) = line
            .strip_prefix(marker)
            .and_then(|row| row.strip_prefix(FENCE))
            .and_then(|rest| rest.split_once('|'))
        else {
            return false;
        };
        if trigger != TRIGGER {
            return false;
        }
        match self {
            Self::InstalledDigest => payload == auth_fences::PASSWORD,
            Self::Source => source_digest(payload).as_deref() == Some(auth_fences::PASSWORD),
        }
    }
}

fn source_digest(hex: &str) -> Option<String> {
    if hex.is_empty()
        || hex.len() > LIMIT
        || !hex.len().is_multiple_of(2)
        || !hex
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some(luminovia_backend::hex::encode_lower(&Sha256::digest(bytes)))
}

// Already installed controllers use v2 while checking their first new release.
// The v3 entry point requires the original bytes and never accepts a digest.
pub(crate) fn verify(installation: &str) -> Result<(), &'static str> {
    read(installation, Evidence::InstalledDigest)?;
    println!("native-schedules-v2");
    Ok(())
}

pub(crate) fn verify_sources(installation: &str) -> Result<(), &'static str> {
    read(installation, Evidence::Source)?;
    println!("native-schedules-v3");
    Ok(())
}

fn read(installation: &str, evidence: Evidence) -> Result<(), &'static str> {
    installation.parse::<UserId>().map_err(|_| BAD)?;
    let mut input = String::new();
    io::stdin()
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut input)
        .map_err(|_| BAD)?;
    check(&input, installation, evidence)
}

fn check(input: &str, installation: &str, evidence: Evidence) -> Result<(), &'static str> {
    if input.len() > LIMIT {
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
        format!("identity-scope|{installation}|internal|t"),
        "profile-writer|t|t|t|t|t|t".into(),
        // A compiler-compatible scheduler still needs the current facts.
        "contract-facts|user_id|uuid".into(),
        "offer|creation_origin|present".into(),
    ]);
    let mut fence = false;
    for line in input.lines() {
        if expected.remove(line) {
            continue;
        }
        if fence || !evidence.accepts(line) {
            return Err(BAD);
        }
        fence = true;
    }
    if !expected.is_empty() || !fence {
        return Err(BAD);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_mode_rejects_replayed_digests_and_malformed_bytes() {
        let old = format!("password-fence|{FENCE}{}|{TRIGGER}", auth_fences::PASSWORD);
        assert!(Evidence::InstalledDigest.accepts(&old));
        assert!(!Evidence::Source.accepts(&old));
        assert!(
            !Evidence::Source.accepts(&old.replace("password-fence|", "password-fence-source|"))
        );
        for bad in ["", "a", "GG", "ffAF", "ä"] {
            assert!(source_digest(bad).is_none());
        }
        assert_eq!(
            source_digest("610a"),
            Some(luminovia_backend::hex::encode_lower(&Sha256::digest(
                b"a\n"
            )))
        );
    }
}
