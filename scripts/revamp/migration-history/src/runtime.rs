//! Build the release runtime contract from the exact rendered
//! Compose text. Only installed-source inspection reads the archive.
pub(super) mod candidate;
mod gateway;
pub(crate) mod images;
pub(crate) mod installed;
mod inventory;
pub(super) mod journal;
pub(super) use inventory::release_prefix;
pub(crate) mod owners;
mod proof;
pub(crate) mod recovery;
mod retirement;
mod switches;
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    io::{self, Read},
};

pub(super) fn run(profile: &OsStr) -> io::Result<()> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::other("oversized release inputs"));
    }
    let mut input: serde_json::Map<String, Value> = serde_json::from_slice(&bytes)?;
    let missing = || io::Error::other("invalid native release inputs");
    switches::validate(
        profile,
        input.remove("switches").ok_or_else(missing)?,
        input.get("deliveryOnly"),
    )?;
    if profile == "mixed" {
        // This profile still ships forward migrations. Never let a prefix
        // proof substitute for an installed baseline in storage-only mode.
        let backend = input
            .get("backend")
            .and_then(Value::as_str)
            .ok_or_else(missing)?;
        let migrations = input
            .get("migrations")
            .and_then(Value::as_array)
            .ok_or_else(missing)?;
        let staged = match input.get("installed") {
            Some(installed) if inventory::baseline(installed) => None,
            Some(_) => return Err(missing()),
            None if migrations.is_empty() => return Err(missing()),
            None => Some(migrations.as_slice()),
        };
        if !inventory::valid_rows(migrations, staged.is_none()) {
            return Err(missing());
        }
        let runtime = metadata(&input, backend, false, staged)?;
        serde_json::to_writer(
            io::stdout().lock(),
            &json!({"runtime": runtime, "owners":owners::declarations(1)?}),
        )?;
        return Ok(());
    }
    if !input.get("installed").is_some_and(inventory::baseline) {
        return Err(io::Error::other("unverified installed migration baseline"));
    }
    owners::database(&input, profile == "5")?;
    if profile == "5"
        && let Some(controller) = input.get("nativeController")
    {
        retirement::verify_native(controller.as_str().ok_or_else(missing)?)?;
    }
    gateway::verify(
        input
            .get("gateway")
            .and_then(Value::as_str)
            .ok_or_else(missing)?,
    )?;
    let response = if profile == "storage-edge" {
        // The transitional profile keeps the exact checked-in Compose file.
        // It must prove the same database image and installed inventory.
        let backend = input
            .get("backend")
            .and_then(Value::as_str)
            .ok_or_else(missing)?;
        let runtime = metadata(&input, backend, false, None)?;
        let mut plan = retirement::plan(&Value::Object(input))?;
        plan["runtime"] = runtime;
        plan
    } else {
        let (backend, assets) = owners::render(&input, profile)?;
        let web = gateway::native_web(
            input
                .get("web")
                .and_then(Value::as_str)
                .ok_or_else(missing)?,
        )?;
        input.insert("web".into(), Value::String(web));
        let standalone = profile == "5";
        let owners = owners::declarations(if standalone { 5 } else { 4 })?;
        let runtime = metadata(&input, &backend, standalone, None)?;
        json!({"compose":backend,"web":input["web"],"runtime":runtime,"owners":owners,"assets":assets})
    };
    serde_json::to_writer(io::stdout().lock(), &response)?;
    Ok(())
}

fn metadata(
    input: &serde_json::Map<String, Value>,
    backend: &str,
    standalone: bool,
    staged: Option<&[Value]>,
) -> io::Result<Value> {
    let missing = || io::Error::other("invalid native release inputs");
    let web = input
        .get("web")
        .and_then(Value::as_str)
        .ok_or_else(missing)?;
    let pins = images::collect(backend, web, standalone)?;
    let generated = proof::approved(
        &pins["db"],
        input.get("provenance").ok_or_else(missing)?,
        input.get("proof"),
        input.get("inventoryWire").and_then(Value::as_str),
        staged,
    )?;
    let images: Vec<_> = pins
        .into_iter()
        .map(|(service, image)| json!({"service":service,"image":image}))
        .collect();
    let mut runtime = json!({"postgresMajor":17,"reviewed":true,"images":images});
    if generated {
        runtime["requiresLiveDataPreflight"] = Value::Bool(true);
        runtime["postgresCandidateProof"] =
            json!("deploy/hostinger/selfhost/postgres-candidate-proof.json");
    }
    Ok(runtime)
}
