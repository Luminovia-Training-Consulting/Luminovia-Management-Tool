//! Supply the offline updater tests without materializing SQL files on disk.
use migration_history::History;
use std::{collections::BTreeMap, io, path::Path};

fn main() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .ok_or_else(|| io::Error::other("missing repository root"))?;
    let base = root.join("supabase");
    if !base.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("invalid Supabase directory"));
    }
    let history = History::checkout_prefix(&base.join("migration-history.gz"))?;
    let sources = history.academy_sources().collect::<BTreeMap<_, _>>();
    serde_json::to_writer(io::stdout().lock(), &sources)?;
    Ok(())
}
