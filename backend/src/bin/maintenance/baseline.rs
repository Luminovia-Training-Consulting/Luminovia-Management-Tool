//! Validate the already installed, immutable KVM storage baseline. Input is
//! read-only, one JSON record per version. No DDL, SQL interpreter or replica.
use serde::Deserialize;
use sha2::Digest;
use std::io::{self, BufRead, Read};
#[path = "../common/storage_baseline.rs"]
mod storage_baseline;

const LIMIT: u64 = 64 * 1024 * 1024;
const MAX_ROW: u64 = 4 * 1024 * 1024;
const BAD: &str = "unexpected installed storage baseline";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: String,
    source: String,
}
pub(crate) fn verify() -> Result<(), &'static str> {
    let mut input = io::stdin().lock().take(LIMIT + 1);
    let mut expected = storage_baseline::Baseline::default();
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
        if n as u64 > MAX_ROW || input.limit() == 0 {
            return Err(BAD);
        }
        let row: Stored = serde_json::from_slice(&line).map_err(|_| BAD)?;
        let sha256 = format!("{:x}", sha2::Sha256::digest(row.source.as_bytes()));
        expected.push(&row.version, &sha256)?;
    }
    if !expected.matches() {
        return Err(BAD);
    }
    println!("storage-d9d0bed6-v1");
    Ok(())
}
