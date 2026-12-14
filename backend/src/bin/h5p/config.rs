use std::{env, io, path::PathBuf};
use url::Url;

pub(super) struct Config {
    pub(super) portal: String,
    pub(super) suffix: String,
    pub(super) port: u16,
    pub(super) root: PathBuf,
}

impl Config {
    pub(super) fn load() -> io::Result<Self> {
        let test_mode = env::var("PORTAL_TEST_MODE").ok().as_deref() == Some("1");
        let port = env::var("LUMINOVIA_H5P_PORT")
            .unwrap_or_else(|_| "6212".to_owned())
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0 || test_mode)
            .ok_or_else(invalid)?;
        let portal_input = env::var("LUMINOVIA_H5P_PORTAL_ORIGIN").map_err(|_| invalid())?;
        let portal_url = Url::parse(&portal_input).map_err(|_| invalid())?;
        let local_test = test_mode
            && portal_url.scheme() == "http"
            && portal_url.host_str() == Some("127.0.0.1")
            && portal_url.port().is_some();
        if portal_url.origin().ascii_serialization() != portal_input
            || portal_url.username() != ""
            || portal_url.password().is_some()
            || portal_url.query().is_some()
            || portal_url.fragment().is_some()
            || (portal_url.scheme() != "https" && !local_test)
        {
            return Err(invalid());
        }
        let suffix = env::var("LUMINOVIA_H5P_CONTENT_HOST_SUFFIX").unwrap_or_default();
        if !valid_suffix(&suffix) {
            return Err(invalid());
        }
        let hostname = portal_url.host_str().ok_or_else(invalid)?;
        if hostname.ends_with('.')
            || hostname == suffix
            || hostname.ends_with(&format!(".{suffix}"))
        {
            return Err(invalid());
        }
        let root = match env::var_os("LUMINOVIA_H5P_ROOT") {
            Some(path) => PathBuf::from(path),
            None => env::current_dir()?,
        };
        Ok(Self {
            portal: portal_url.origin().ascii_serialization(),
            suffix,
            port,
            root,
        })
    }
}

fn valid_suffix(value: &str) -> bool {
    let labels: Vec<_> = value.split('.').collect();
    value.len() <= 253 - 37
        && labels.len() >= 3
        && labels.iter().all(|label| {
            let bytes = label.as_bytes();
            !bytes.is_empty()
                && bytes.len() <= 63
                && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
                && bytes
                    .last()
                    .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                && bytes
                    .iter()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        })
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid H5P configuration")
}
