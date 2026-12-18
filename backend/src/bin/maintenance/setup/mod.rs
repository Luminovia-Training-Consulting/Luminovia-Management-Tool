//! Initial provisioning only. Existing installations keep their own keys.
#[cfg(target_os = "linux")]
pub(crate) mod academy;
#[cfg(target_os = "linux")]
mod files;
mod keys;
mod options;
mod settings;

use std::collections::BTreeMap;
#[cfg(target_os = "linux")]
use std::{ffi::OsString, fmt::Write};

pub(crate) struct CandidateEnvConfig {
    pub(crate) server: BTreeMap<String, String>,
    pub(crate) notification: BTreeMap<String, String>,
}

/// Generate an isolated in-memory self-host server and notification configuration
/// without spawning an external process.
pub(crate) fn candidate_configuration(
    output: &std::path::Path,
    portal_origin: &str,
    api_origin: &str,
    data_dir: &str,
    network: &str,
) -> Result<CandidateEnvConfig, &'static str> {
    let opts = options::build(options::BuildRequest {
        output: output.to_path_buf(),
        portal_raw: portal_origin,
        api_raw: api_origin,
        data: data_dir.to_owned(),
        network: network.to_owned(),
        authenticator: false,
        security_notices: false,
        allow_platform_absolute: true,
    })?;
    let server = settings::server(&opts)?;
    let notification_raw = super::relay_env::notification(&server)?;
    let notification = super::relay_env::plan::parse(&notification_raw)?;
    Ok(CandidateEnvConfig {
        server,
        notification,
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    if matches!(args,[flag] if flag=="--help") {
        println!(
            "luminovia-maintenance --generate-env --output PRIVATE_FILE --portal-origin HTTPS_ORIGIN --api-origin HTTPS_BASE --data-dir DIRECTORY [--network NETWORK] [--enable-authenticator [--enable-authenticator-security-notices]]"
        );
        return Ok(());
    }
    let o = options::parse(args)?;
    emit(&o, settings::server(&o)?)?;
    println!("Private server, browser and notification settings created.");
    Ok(())
}

#[cfg(target_os = "linux")]
fn render(values: &BTreeMap<String, String>) -> Result<String, &'static str> {
    let mut text = String::new();
    for (key, value) in values {
        if value.contains(['\'', '\r', '\n', '\0']) {
            return Err("invalid environment value");
        }
        writeln!(text, "{key}='{value}'").map_err(|_| "cannot encode environment")?;
    }
    Ok(text)
}

#[cfg(target_os = "linux")]
fn emit(o: &options::Options, server: BTreeMap<String, String>) -> Result<(), &'static str> {
    let notification = super::relay_env::notification(&server)?;
    let public = BTreeMap::from([
        ("VITE_SUPABASE_URL".into(), o.api.clone()),
        (
            "VITE_SUPABASE_PUBLISHABLE_KEY".into(),
            server
                .get("SUPABASE_PUBLISHABLE_KEY")
                .ok_or("publishable key missing")?
                .clone(),
        ),
    ]);
    files::write(
        &o.output,
        &render(&server)?,
        &render(&public)?,
        &notification,
    )
}
