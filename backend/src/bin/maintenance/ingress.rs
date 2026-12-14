//! Verify the fixed gateway template supplied in the reviewed release. This
//! deliberately does not evaluate arbitrary Caddy syntax or environment input.
use luminovia_backend::invoice_repository::routes;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
};

const BAD: &str = "native route inventory mismatch";
const LIMIT: u64 = 512 * 1024;
const BOOTSTRAP: &[&str] = &[
    "/rest/v1/rpc/installation_capabilities",
    "/rest/v1/rpc/portal_access",
    "/rest/v1/rpc/get_my_permissions",
    "/rest/v1/rpc/academy_public_branding",
    "/rest/v1/rpc/academy_public_logo",
    "/rest/v1/rpc/academy_pwa_icon",
    "/rest/v1/rpc/academy_public_brand_links",
];
const MAIL: &str = "/rest/v1/rpc/mail_delivery_failures";
fn expected() -> Result<BTreeMap<&'static str, BTreeSet<&'static str>>, &'static str> {
    let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
    for &path in routes::all() {
        groups
            .entry(routes::gateway(path).ok_or(BAD)?)
            .or_default()
            .insert(path);
    }
    for &path in BOOTSTRAP.iter().chain([&MAIL]) {
        if routes::all().binary_search(&path).is_err() {
            return Err(BAD);
        }
    }
    groups
        .entry("rustBootstrap")
        .or_default()
        .extend(BOOTSTRAP.iter().copied());
    groups.entry("rustMailFailures").or_default().insert(MAIL);
    groups
        .entry("rustCalendar")
        .or_default()
        .insert("/functions/v1/calendar-feed");
    Ok(groups)
}

fn prefix(group: &str) -> Result<Vec<String>, &'static str> {
    let flags: &[&str] = match group {
        "rustCalendar" => &["CALENDAR"],
        "rustBootstrap" | "rustMailFailures" | "rustFinance" => &["FINANCE"],
        "rustXapi" => &["XAPI", "FINANCE"],
        "rustChatRead" => &["CHAT", "FINANCE"],
        "rustChatWrite" => &["CHAT", "FINANCE", "PRICING"],
        "rustPlans" => &["PLANS", "FINANCE", "PRICING"],
        "rustDeletion" => &["DELETION", "FINANCE", "PRICING"],
        "rustMailWriter" => &["MAIL", "FINANCE", "PRICING"],
        "rustPricing" | "rustCourseEditor" | "rustInternalImport" => &["FINANCE", "PRICING"],
        _ => return Err(BAD),
    };
    let expression = flags
        .iter()
        .map(|name| format!(r#""{{$PORTAL_RUST_{name}:0}}" == "1""#))
        .collect::<Vec<_>>()
        .join(" && ");
    let mut lines = vec![format!("expression `{expression}`")];
    match group {
        "rustCalendar" => {}
        "rustBootstrap" => lines.push("method GET HEAD POST".into()),
        "rustMailFailures" => lines.push("method GET".into()),
        _ => lines.push("method POST".into()),
    }
    match group {
        "rustInternalImport" => lines.push("header X-Luminovia-Exchange internal-eur-v1".into()),
        "rustCourseEditor" => lines.push("header X-Luminovia-Editor course-v1".into()),
        _ => {}
    }
    Ok(lines)
}

fn input() -> Result<String, &'static str> {
    let mut raw = String::new();
    io::stdin()
        .take(LIMIT + 1)
        .read_to_string(&mut raw)
        .map_err(|_| BAD)?;
    if raw.len() as u64 > LIMIT {
        return Err(BAD);
    }
    Ok(raw)
}

pub(crate) fn verify() -> Result<(), &'static str> {
    validate(&input()?)?;
    println!("native-ingress-v1");
    Ok(())
}

/// Development code generation. Rewrite path lists only. Keep reviewed
/// methods, feature switches, headers, transport and ordering byte-for-byte.
/// Produce no output at all if another part of a managed matcher changed.
pub(crate) fn render() -> Result<(), &'static str> {
    let raw = input()?;
    let mut pending = expected()?;
    let mut generated = String::with_capacity(raw.len());
    let mut group = None;
    for line in raw.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with("@rust") {
            if group.is_some() {
                return Err(BAD);
            }
            group = Some(
                trimmed
                    .strip_prefix('@')
                    .and_then(|name| name.strip_suffix(" {"))
                    .ok_or(BAD)?,
            );
        }
        if trimmed.starts_with("path ")
            && let Some(name) = group.take()
        {
            let entries = pending.remove(name).ok_or(BAD)?;
            generated.push_str(&line[..line.len() - line.trim_start().len()]);
            generated.push_str("path");
            for entry in entries {
                generated.push(' ');
                generated.push_str(entry);
            }
            generated.push_str(if line.ends_with("\r\n") { "\r\n" } else { "\n" });
        } else {
            generated.push_str(line);
        }
    }
    if group.is_some() || !pending.is_empty() || generated.len() as u64 > LIMIT {
        return Err(BAD);
    }
    validate(&generated)?;
    use std::io::Write;
    io::stdout()
        .lock()
        .write_all(generated.as_bytes())
        .map_err(|_| BAD)
}

fn validate(raw: &str) -> Result<(), &'static str> {
    let mut pending = expected()?;
    let mut lines = raw.lines().map(str::trim);
    let mut closed = false;
    while let Some(line) = lines.next() {
        if line == "@strictUnavailable {" {
            if !pending.is_empty() || closed {
                return Err(BAD);
            }
            closed = true;
        }
        if !line.starts_with("@rust") {
            continue;
        }
        let group = line
            .strip_prefix('@')
            .and_then(|v| v.strip_suffix(" {"))
            .ok_or(BAD)?;
        let mut paths = pending.remove(group).ok_or(BAD)?;
        for part in prefix(group)? {
            if lines.next() != Some(part.as_str()) {
                return Err(BAD);
            }
        }
        let entries = lines
            .next()
            .and_then(|v| v.strip_prefix("path "))
            .ok_or(BAD)?;
        for endpoint in entries.split_whitespace() {
            if !paths.remove(endpoint) {
                return Err(BAD);
            }
        }
        let proxy = format!("reverse_proxy @{group} unix//srv/.platform-finance.sock {{");
        if !paths.is_empty() || lines.next() != Some("}") || lines.next() != Some(proxy.as_str()) {
            return Err(BAD);
        }
    }
    if !closed || !pending.is_empty() {
        return Err(BAD);
    }
    Ok(())
}
