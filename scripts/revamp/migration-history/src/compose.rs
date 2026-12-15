//! Render only reviewed service boundaries. No YAML evaluation or variable
//! expansion. The caller supplies verified fragments through bounded stdin.
use std::{
    ffi::OsStr,
    io::{self, Read, Write},
};

mod edge;
mod health;
mod relay;

pub(super) fn run(profile: &OsStr) -> io::Result<()> {
    const MAX: u64 = 1024 * 1024;
    let mut raw = Vec::new();
    io::stdin().lock().take(MAX + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 > MAX {
        return Err(io::Error::other("oversized compose input"));
    }
    let input: Vec<String> = serde_json::from_slice(&raw)?;
    io::stdout()
        .lock()
        .write_all(render(profile, &input)?.as_bytes())
}

pub(super) fn render(profile: &OsStr, input: &[String]) -> io::Result<String> {
    if input
        .iter()
        .any(|item| item.contains(['\0', '\r']) || !item.ends_with('\n'))
    {
        return Err(io::Error::other("invalid compose text"));
    }
    let plan = match (profile.to_str(), input) {
        (Some("4"), [source, service]) => relay::render(source, service)?,
        (Some("5"), [source, service, check]) => {
            let rendered = relay::render(source, service)?;
            health::render(&edge::remove(&rendered)?, check)?
        }
        _ => return Err(io::Error::other("unexpected compose profile or inputs")),
    };
    Ok(plan)
}
