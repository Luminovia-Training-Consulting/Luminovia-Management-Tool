//! Check a disposable database projection against the backend using stdin.
use std::io::{self, Read, Write};
fn main() -> io::Result<()> {
    let mut input = Vec::new();
    io::stdin()
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut input)?;
    let range = std::env::args().nth(1).expect("exact content range");
    let report = luminovia_backend::invoice_snapshot::overview(&input, &range)
        .expect("complete invoice snapshot required");
    io::stdout().write_all(&report)
}
