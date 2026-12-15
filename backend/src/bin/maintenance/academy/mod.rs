mod capacity;
mod database;
mod exchange;
mod ingress;
mod rate;
mod staging;
mod target;

use serde::Serialize;
use std::{
    ffi::OsString,
    io::{self, Read},
    path::{Component, Path},
};

#[derive(Serialize)]
pub(crate) struct Runtime<'a> {
    version: u8,
    pub installation_id: &'a str,
    pub edition: &'a str,
    pub portal_origin: String,
    pub api_base_url: String,
    pub compose_project: String,
    pub backend_network: String,
    pub data_directory: String,
    backup_directory: String,
    pub browser_directory: String,
    #[serde(skip)]
    pub host: String,
}

pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    let invalid = "academy_plan_invalid";
    let [cmd] = args else {
        return Err(invalid);
    };
    let limit = if cmd == "--academy-ingress" {
        2 * 1024 * 1024
    } else if cmd == "--academy-rate" {
        32768
    } else {
        16384
    };
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid)?;
    if bytes.len() as u64 > limit {
        return Err(invalid);
    }
    let value = if cmd == "--describe-academy-runtime" {
        let fields: [String; 4] = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
        let args = fields.map(OsString::from);
        serde_json::to_value(describe(&args)?).map_err(|_| invalid)?
    } else if cmd == "--plan-academy-staging" {
        staging::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-target" {
        target::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-ingress" {
        ingress::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-rate" {
        rate::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)
            .ok_or("academy_install_renewal_policy_mismatch")?
    } else if cmd == "--academy-exchange" {
        exchange::plan(serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
    } else if cmd == "--academy-capacity" {
        capacity::plan(&bytes).ok_or(invalid)?
    } else {
        return Err(invalid);
    };
    println!("{value}");
    Ok(())
}

pub(crate) fn describe(args: &[OsString]) -> Result<Runtime<'_>, &'static str> {
    let [path, origin, id, kind] = args else {
        return Err("academy_runtime_arguments");
    };
    let root = path.to_str().ok_or("academy_runtime_path")?;
    let portal = origin.to_str().ok_or("academy_runtime_origin")?;
    let installation = id.to_str().ok_or("academy_runtime_identity")?;
    let edition = kind.to_str().ok_or("academy_runtime_identity")?;
    if root.ends_with('/')
        || !root.starts_with('/')
        || !root
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-'))
        || root.contains("//")
        || Path::new(root)
            .components()
            .any(|c| !matches!(c, Component::RootDir | Component::Normal(_)))
    {
        return Err("academy_runtime_path");
    }
    // Match the source draft UUID schema including its two reserved UUIDs.
    if !luminovia_backend::identifiers::canonical_uuid(installation)
        || (!matches!(
            installation,
            "00000000-0000-0000-0000-000000000000" | "ffffffff-ffff-ffff-ffff-ffffffffffff"
        ) && (!matches!(installation.as_bytes()[14], b'1'..=b'8')
            || !matches!(installation.as_bytes()[19], b'8' | b'9' | b'a' | b'b')))
        || !matches!(edition, "customer-self-hosted" | "customer-managed")
    {
        return Err("academy_runtime_identity");
    }
    let url = reqwest::Url::parse(portal).map_err(|_| "academy_runtime_origin")?;
    let host = url.host_str().ok_or("academy_runtime_origin")?;
    if url.scheme() != "https"
        || url.path() != "/"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || host.len() > 253
        || !domain(host)
    {
        return Err("academy_runtime_origin");
    }
    let origin = url.origin().ascii_serialization();
    let project = format!("academy-{}", installation.replace('-', ""));
    Ok(Runtime {
        version: 1,
        installation_id: installation,
        edition,
        host: host.to_owned(),
        api_base_url: format!("{origin}/backend"),
        portal_origin: origin,
        backend_network: format!("{project}-backend"),
        compose_project: project,
        data_directory: format!("{root}/data"),
        backup_directory: format!("{root}/backups"),
        browser_directory: format!("{root}/browser"),
    })
}

fn domain(host: &str) -> bool {
    let mut labels = host.split('.');
    let all = labels.clone().count() >= 2
        && labels.clone().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    all && labels
        .next_back()
        .is_some_and(|last| last.as_bytes()[0].is_ascii_lowercase())
}
