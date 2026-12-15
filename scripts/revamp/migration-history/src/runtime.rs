//! Build the installed-baseline runtime contract from the exact rendered
//! Compose text. Neither the migration archive nor a database is opened.
mod gateway;
mod images;
mod inventory;
mod owners;
mod proof;
mod retirement;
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
    if !input.get("installed").is_some_and(inventory::baseline) {
        return Err(io::Error::other("unverified installed migration baseline"));
    }
    gateway::verify(
        input
            .get("gateway")
            .and_then(Value::as_str)
            .ok_or_else(missing)?,
    )?;
    if profile == "storage-edge" {
        let response = retirement::plan(&Value::Object(input))?;
        serde_json::to_writer(io::stdout().lock(), &response)?;
        return Ok(());
    }
    let fragments: Vec<String> =
        serde_json::from_value(input.remove("fragments").ok_or_else(missing)?)?;
    let backend = super::compose::render(profile, &fragments)?;
    let owners = owners::verified(&input, profile == "5")?;
    let web = input
        .get("web")
        .and_then(Value::as_str)
        .ok_or_else(missing)?;
    let pins = images::collect(&backend, web, profile == "5")?;
    let generated = proof::approved(
        &pins["db"],
        input.get("provenance").ok_or_else(missing)?,
        input.get("proof"),
        input.get("inventoryWire").and_then(Value::as_str),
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
    serde_json::to_writer(
        io::stdout().lock(),
        &json!({"compose":backend,"runtime":runtime,"owners":owners}),
    )?;
    Ok(())
}
