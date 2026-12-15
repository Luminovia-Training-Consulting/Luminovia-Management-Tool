use serde_json::{Value, json};
use std::net::Ipv4Addr;

const INVALID: &str = "academy_ingress_input";

/// Plan the preflight bind-address and listener checks from captured host facts.
pub(super) fn plan(input: &Value) -> Result<Value, &'static str> {
    let address = input
        .get("address")
        .and_then(Value::as_str)
        .ok_or(INVALID)?;
    let local = input
        .get("local")
        .and_then(Value::as_array)
        .ok_or(INVALID)?;
    let listeners = input.get("listeners").ok_or(INVALID)?;
    if local.iter().any(|v| !v.is_string()) || !(listeners.is_null() || listeners.is_string()) {
        return Err(INVALID);
    }
    let bindable = address.parse::<Ipv4Addr>().is_ok()
        && (address == "0.0.0.0" || local.iter().any(|item| item.as_str() == Some(address)));

    let mut busy = Vec::new();
    if let Some(output) = listeners.as_str() {
        for line in output.trim().lines() {
            let Some(endpoint) = line.split_whitespace().nth(3) else {
                continue;
            };
            let Some((raw_host, raw_port)) = endpoint.rsplit_once(':') else {
                continue;
            };
            let Ok(port) = raw_port.parse::<u16>() else {
                continue;
            };
            if port != 80 && port != 443 {
                continue;
            }
            let host = raw_host
                .strip_prefix('[')
                .and_then(|h| h.strip_suffix(']'))
                .unwrap_or(raw_host);
            let host = host.strip_prefix("::ffff:").unwrap_or(host);
            let matches = host == address
                || matches!(host, "*" | "::" | "0.0.0.0")
                || (address == "0.0.0.0" && host.parse::<Ipv4Addr>().is_ok());
            if matches && !busy.contains(&port) {
                busy.push(port);
            }
        }
    }
    busy.sort_unstable();
    Ok(json!({"bindable":bindable,"ports":[80,443],"busy":busy}))
}
