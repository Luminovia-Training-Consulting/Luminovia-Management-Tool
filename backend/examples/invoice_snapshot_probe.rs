//! Check a disposable database projection against the backend using stdin.
use std::io::{self, Read, Write};
fn main() -> io::Result<()> {
    let mut input = Vec::new();
    io::stdin()
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut input)?;
    let range = std::env::args()
        .nth(1)
        .ok_or_else(|| io::Error::other("exact content range required"))?;
    let owner = std::env::args()
        .nth(2)
        .map(|id| {
            id.parse()
                .map_err(|_| io::Error::other("invalid owner UUID"))
        })
        .transpose()?;
    let report = luminovia_backend::invoice_snapshot::overview(&input, &range, owner)
        .ok_or_else(|| io::Error::other("complete invoice snapshot required"))?;
    io::stdout().write_all(&report)
}
