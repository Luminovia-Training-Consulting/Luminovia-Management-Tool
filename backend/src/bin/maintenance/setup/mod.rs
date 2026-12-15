//! Initial provisioning only. Existing installations keep their own keys.
pub(crate) mod academy;
mod files;
mod keys;
mod options;
mod settings;

use std::{collections::BTreeMap, ffi::OsString, fmt::Write};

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
