//! Only consume the framed, redacted output of the release-bound preflight DAO.
//! No raw rows, names or credential material belong in a diagnostic.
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

fn hex(value: &[u8]) -> bool {
    value.len() == 64
        && value
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn digest(mut stream: impl BufRead) -> Result<String, &'static str> {
    let mut hash = Sha256::new();
    let mut section = 0;
    let mut complete = false;
    let mut table = false;
    let mut line = Vec::with_capacity(80);
    loop {
        line.clear();
        let size = stream
            .by_ref()
            .take(80)
            .read_until(b'\n', &mut line)
            .map_err(|_| INVALID)?;
        if size == 0 {
            break;
        }
        if complete {
            return Err(INVALID);
        }
        let record = line.strip_suffix(b"\n").ok_or(INVALID)?;
        if SECTIONS.get(section).copied() == Some(record) {
            section += 1;
        } else if section == SECTIONS.len() && record == b"end" {
            complete = true;
        } else if section == SECTIONS.len() && record.strip_prefix(b"table:").is_some_and(hex) {
            table = true;
        } else if section == 0 || !hex(record) || (section == SECTIONS.len() && !table) {
            return Err(INVALID);
        }
        hash.update(&line);
    }
    if !complete {
        return Err(INVALID);
    }
    Ok(format!("{:x}", hash.finalize()))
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
