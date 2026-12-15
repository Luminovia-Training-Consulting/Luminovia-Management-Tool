use serde::Serialize;
use std::{
    env,
    fs::OpenOptions,
    io::{self, Write},
};

#[derive(Serialize)]
pub struct Check {
    pub name: &'static str,
    pub outcome: &'static str,
    pub status: Option<u16>,
    #[serde(rename = "durationMs")]
    pub duration_ms: u64,
}

#[derive(Serialize)]
struct Report<'a> {
    outcome: &'a str,
    checks: &'a [Check],
}

pub fn write(outcome: &str, checks: &[Check]) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, &Report { outcome, checks })
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    stdout.write_all(b"\n")?;
    if let Some(path) = env::var_os("GITHUB_OUTPUT") {
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        writeln!(file, "outcome={outcome}")?;
    }
    if let Some(path) = env::var_os("GITHUB_STEP_SUMMARY") {
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        writeln!(
            file,
            "## CMS development uptime\n\nResult: **{outcome}**\n\n| Check | Result | HTTP | Milliseconds |\n| --- | --- | ---: | ---: |"
        )?;
        for check in checks {
            let status = check
                .status
                .map(|v| v.to_string())
                .unwrap_or_else(|| "–".to_owned());
            writeln!(
                file,
                "| {} | {} | {} | {} |",
                check.name, check.outcome, status, check.duration_ms
            )?;
        }
        writeln!(file)?;
    }
    Ok(())
}
