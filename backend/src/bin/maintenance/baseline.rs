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

// The current updater exports the complete PostgreSQL text[] column. Both
// official writers store the entire migration in exactly one element.
// The previous updater could only supply the first element as a string.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Stored {
    Complete {
        version: String,
        statements: [String; 1],
    },
    PreviousController {
        version: String,
        source: String,
    },
}

impl Stored {
    fn into_parts(self) -> (String, String) {
        match self {
            Self::Complete {
                version,
                statements: [source],
            }
            | Self::PreviousController { version, source } => (version, source),
        }
    }
}

pub(crate) fn emit() -> Result<(), &'static str> {
    use std::io::Write;
    io::stdout()
        .lock()
        .write_all(super::history_dao::render().as_bytes())
        .map_err(|_| BAD)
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
        let (version, source) = serde_json::from_slice::<Stored>(&line)
            .map_err(|_| BAD)?
            .into_parts();
        let sha256 = luminovia_backend::hex::encode_lower(&sha2::Sha256::digest(source.as_bytes()));
        expected.push(&version, &sha256)?;
    }
    if !expected.matches() {
        return Err(BAD);
    }
    println!("storage-d9d0bed6-v1");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_and_preceding_controller_preserve_source_bytes() {
        for row in [
            br#"{"version":"20261213161000","statements":["x\r\ny"]}"#.as_slice(),
            br#"{"version":"20261213161000","source":"x\r\ny"}"#,
        ] {
            let item: Stored = serde_json::from_slice(row).unwrap();
            assert_eq!(item.into_parts().1.as_bytes(), b"x\r\ny");
        }
    }
    #[test]
    fn refuse_extra_or_ambiguous_source_data() {
        for source in [
            r#"["original","additional"]"#,
            r#"["original",null]"#,
            r#"[["original"]]"#,
            r#""original""#,
            "[]",
            "null",
            "[null]",
            r#"["original"],"source":"duplicate""#,
        ] {
            let row = format!(r#"{{"version":"20261213161000","statements":{source}}}"#);
            assert!(serde_json::from_str::<Stored>(&row).is_err());
        }
    }
}
