mod capacity;
mod database;
mod exchange;
mod host;
mod ingress;
mod rate;
mod staging;
mod target;

#[path = "../../common/academy_runtime.rs"]
mod identity;
pub(crate) use identity::describe;
use std::{
    ffi::OsString,
    io::{self, Read},
};

pub(crate) fn run(args: &[OsString]) -> Result<(), &'static str> {
    let invalid = "academy_plan_invalid";
    let [cmd] = args else {
        return Err(invalid);
    };
    let limit = if cmd == "--academy-ingress" || cmd == "--academy-host" {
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
    } else if cmd == "--academy-host" {
        host::plan(&serde_json::from_slice(&bytes).map_err(|_| invalid)?)?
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
