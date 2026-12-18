//! Only consume the framed, redacted output of the release-bound preflight DAO.
//! No raw rows, names or credential material belong in a diagnostic.
use luminovia_backend::hex::is_lower_hex_bytes;
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Read};

const SECTIONS: &[&[u8]] = &[
    b"roles",
    b"roleSettings",
    b"memberships",
    b"policies",
    b"functions",
    b"tables",
];
const INVALID: &str = "invalid preflight fingerprint stream";

#[cfg(target_os = "linux")]
mod candidate;
#[cfg(target_os = "linux")]
mod catalogue;
#[cfg(target_os = "linux")]
mod engine;
#[cfg(target_os = "linux")]
mod filesystem;
#[cfg(target_os = "linux")]
mod process;
#[cfg(target_os = "linux")]
use super::host_services as workers;
#[cfg(target_os = "linux")]
pub(crate) use engine::{check_plan, execute};
#[cfg(all(target_os = "linux", not(test)))]
pub(super) use process::docker;
#[cfg(all(target_os = "linux", test))]
mod fixture;
#[cfg(all(target_os = "linux", test))]
pub(super) use fixture::docker;
#[cfg(target_os = "linux")]
pub(super) use process::copy;

#[derive(Default)]
struct Fingerprint {
    hash: Sha256,
    section: usize,
    complete: bool,
    table: bool,
}
impl Fingerprint {
    fn record(&mut self, line: &[u8]) -> Result<(), &'static str> {
        if self.complete || line.len() >= 80 {
            return Err(INVALID);
        }
        let record = line.strip_suffix(b"\n").ok_or(INVALID)?;
        if SECTIONS.get(self.section).copied() == Some(record) {
            self.section += 1;
        } else if self.section == SECTIONS.len() && record == b"end" {
            self.complete = true;
        } else if self.section == SECTIONS.len()
            && record
                .strip_prefix(b"table:")
                .is_some_and(|tail| is_lower_hex_bytes(tail, 64))
        {
            self.table = true;
        } else if self.section == 0
            || !is_lower_hex_bytes(record, 64)
            || (self.section == SECTIONS.len() && !self.table)
        {
            return Err(INVALID);
        }
        self.hash.update(line);
        Ok(())
    }
    fn finish(self) -> Result<String, &'static str> {
        if !self.complete {
            return Err(INVALID);
        }
        Ok(format!("{:x}", self.hash.finalize()))
    }
}

fn digest(mut stream: impl BufRead) -> Result<String, &'static str> {
    let mut hash = Fingerprint::default();
    let mut line = Vec::with_capacity(80);
    loop {
        line.clear();
        let size = stream
            .by_ref()
            .take(80)
            .read_until(b'\n', &mut line)
            .map_err(|_| INVALID)?;
        if size == 0 {
            return hash.finish();
        }
        hash.record(&line)?;
    }
}

pub(crate) fn run() -> Result<(), &'static str> {
    println!("{}", digest(io::stdin().lock())?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_bounded_witnesses_are_hashed() {
        let sections = "roles\nroleSettings\nmemberships\npolicies\nfunctions\ntables\n";
        let row = "a".repeat(64);
        let sample = format!("{sections}table:{row}\n{row}\nend\n");
        assert_eq!(
            digest(sample.as_bytes()).unwrap(),
            format!("{:x}", Sha256::digest(sample.as_bytes()))
        );
        for invalid in [
            String::new(),
            sections.into(),
            format!("{sample}extra\n"),
            sample.trim_end().into(),
            format!("{sections}{row}\nend\n"),
            format!("{sections}table:{}\nend\n", "f".repeat(4096)),
            sample.replace("roleSettings", "roles"),
            sample.replace("table:", "secret:"),
        ] {
            assert_eq!(digest(invalid.as_bytes()), Err(INVALID));
        }
    }
}
