//! Validate the already installed, immutable KVM storage baseline. Input is
//! read-only, one JSON record per version. No DDL, SQL interpreter or replica.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Read};

const BASELINE: &str = "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110";
const LAST: &str = "20261213161000";
const COUNT: usize = 784;
const LIMIT: u64 = 64 * 1024 * 1024;
const MAX_ROW: u64 = 4 * 1024 * 1024;
const BAD: &str = "unexpected installed storage baseline";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: String,
    source: String,
}
#[derive(Serialize)]
struct Fingerprint {
    // Same key order as updater canonical_digest and the release builder.
    sha256: String,
    version: String,
}

pub(crate) fn verify() -> Result<(), &'static str> {
    let mut input = io::stdin().lock().take(LIMIT + 1);
    let mut expected: Vec<Fingerprint> = Vec::with_capacity(COUNT);
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = (&mut input)
            .take(MAX_ROW + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| BAD)?;
        if n == 0 {
            break;
        }
        if n as u64 > MAX_ROW || input.limit() == 0 || expected.len() >= COUNT {
            return Err(BAD);
        }
        let row: Stored = serde_json::from_slice(&line).map_err(|_| BAD)?;
        if row.version.len() != 14
            || !row.version.bytes().all(|v| v.is_ascii_digit())
            || expected.last().is_some_and(|f| f.version >= row.version)
        {
            return Err(BAD);
        }
        expected.push(Fingerprint {
            version: row.version,
            sha256: format!("{:x}", Sha256::digest(row.source.as_bytes())),
        });
    }
    let canonical = serde_json::to_vec(&expected).map_err(|_| BAD)?;
    if expected.len() != COUNT
        || expected.last().is_none_or(|f| f.version != LAST)
        || format!("{:x}", Sha256::digest(canonical)) != BASELINE
    {
        return Err(BAD);
    }
    println!("storage-d9d0bed6-v1");
    Ok(())
}
