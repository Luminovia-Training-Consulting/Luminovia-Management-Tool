//! Line protocol used by the standalone legacy differential check.
//!
//! The probe only runs pure functions against fixture inputs. Hex-encoded UTF-8
//! fields let the check include whitespace and malformed date strings without
//! losing record boundaries. This example does not serve production requests.

use luminovia_backend::invoice_submission::{parse_invoice_amount_cents, resolve_invoice_due_date};
use std::io::{self, BufRead, Write};

fn decode(field: &str) -> Option<String> {
    let (chunks, remainder) = field.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let bytes = chunks
        .iter()
        .map(|pair| {
            let high = char::from(pair[0]).to_digit(16)?;
            let low = char::from(pair[1]).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        })
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}

fn run(record: &str) -> Option<Option<String>> {
    let mut fields = record.split('\t');
    let kind = fields.next()?;
    let first = decode(fields.next()?)?;
    let result = match kind {
        "amount" => parse_invoice_amount_cents(&first).map(|cents| cents.to_string()),
        "date" => {
            let due = decode(fields.next()?)?;
            resolve_invoice_due_date(&first, &due)
        }
        _ => return None,
    };
    fields.next().is_none().then_some(result)
}

fn main() -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        let line = line?;
        let result = run(&line).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "invalid invoice probe record")
        })?;
        writeln!(stdout, "{}", result.as_deref().unwrap_or("-"))?;
    }
    stdout.flush()
}
