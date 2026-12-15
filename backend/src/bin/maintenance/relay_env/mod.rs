//! Standalone relay setup. Never print private environment contents.
pub(crate) mod files;
mod plan;
pub(crate) use plan::notification;

pub(crate) fn run(path: &std::path::Path, apply: bool) -> Result<(), &'static str> {
    let changed = files::migrate(path, apply)?;
    println!(
        "{}",
        match (changed, apply) {
            (false, _) => "Relay settings already configured.",
            (true, false) => "Relay setup required. No changes made.",
            (true, true) => "Relay settings updated. Mail delivery settings preserved.",
        }
    );
    Ok(())
}
