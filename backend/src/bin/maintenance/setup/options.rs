use reqwest::Url;
use std::{collections::HashSet, ffi::OsString, path::PathBuf};

pub(super) struct Options {
    pub(super) output: PathBuf,
    pub(super) portal: String,
    pub(super) api: String,
    pub(super) verify_path: String,
    pub(super) data: String,
    pub(super) network: String,
    pub(super) authenticator: bool,
    pub(super) security_notices: bool,
}

fn checked_url(value: &str, root_only: bool) -> Result<Url, &'static str> {
    let url = Url::parse(value).map_err(|_| "Expected an absolute HTTPS URL.")?;
    let path = url.path();
    let path_valid = path.starts_with('/')
        && path
            .bytes()
            .all(|b| b == b'/' || b == b'_' || b == b'-' || b.is_ascii_alphanumeric());
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !path_valid
        || (root_only && path != "/")
    {
        return Err(
            "Use HTTPS URLs without credentials, queries or fragments; frontend must be at its origin root.",
        );
    }
    Ok(url)
}

pub(super) fn parse(args: &[OsString]) -> Result<Options, &'static str> {
    let mut values = std::collections::HashMap::<String, String>::new();
    let mut flags = HashSet::new();
    let mut i = 0;
    while i < args.len() {
        let key = args[i].to_str().ok_or("Invalid command line argument.")?;
        if !flags.insert(key.to_owned()) {
            return Err("Unknown or repeated argument.");
        }
        match key {
            "--enable-authenticator" | "--enable-authenticator-security-notices" => i += 1,
            "--output" | "--portal-origin" | "--api-origin" | "--data-dir" | "--network" => {
                let value = args
                    .get(i + 1)
                    .and_then(|v| v.to_str())
                    .ok_or("Unknown argument or missing value.")?;
                values.insert(key.to_owned(), value.to_owned());
                i += 2;
            }
            _ => return Err("Unknown argument or missing value."),
        }
    }
    let output = PathBuf::from(
        values
            .get("--output")
            .ok_or("A private output filename is required.")?,
    );
    let portal = checked_url(
        values
            .get("--portal-origin")
            .ok_or("Expected an absolute HTTPS URL.")?,
        true,
    )?;
    let api = checked_url(
        values
            .get("--api-origin")
            .ok_or("Expected an absolute HTTPS URL.")?,
        false,
    )?;
    let data = values
        .get("--data-dir")
        .ok_or("Data directory must be an absolute path without shell/control characters.")?
        .clone();
    if !data.starts_with('/')
        || data.len() < 2
        || !data[1..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-'))
    {
        return Err("Data directory must be an absolute path without shell/control characters.");
    }
    let network = values
        .get("--network")
        .cloned()
        .unwrap_or_else(|| "luminovia-portal-backend".into());
    if network.is_empty()
        || network.len() > 63
        || !network.as_bytes()[0].is_ascii_alphanumeric()
        || !network
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        return Err("Invalid Docker network name.");
    }
    let authenticator = flags.contains("--enable-authenticator");
    let security_notices = flags.contains("--enable-authenticator-security-notices");
    if security_notices && !authenticator {
        return Err("Authenticator security notices require authenticator transport.");
    }
    let api = api.as_str().trim_end_matches('/').to_owned();
    let api_url = Url::parse(&api).map_err(|_| "Expected an absolute HTTPS URL.")?;
    let path = api_url.path().trim_end_matches('/');
    let verify_path = format!("{path}/auth/v1/verify");
    Ok(Options {
        output,
        portal: portal.origin().ascii_serialization(),
        api,
        verify_path,
        data,
        network,
        authenticator,
        security_notices,
    })
}
