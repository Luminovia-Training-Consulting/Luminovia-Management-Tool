//! Validate the owned, isolated restore container without requesting secret-bearing fields.
use serde::Deserialize;
use serde_json::Value;
use std::io;

pub(super) const FORMAT: &str = r#"{"id":{{json .Id}},"name":{{json .Name}},"owner":{{json (index .Config.Labels "org.luminovia.portal.restore-validation")}},"network":{{json .HostConfig.NetworkMode}},"ports":{{json .HostConfig.PortBindings}},"running":{{json .State.Running}},"privileged":{{json .HostConfig.Privileged}},"mounts":[{{range $i,$m := .Mounts}}{{if $i}},{{end}}[{{json $m.Type}},{{json $m.Name}},{{json $m.Destination}}]{{end}}]}"#;
const NAME_PREFIX: &str = "portal-restore-";
#[cfg(test)]
const OWNER_LABEL: &str = "org.luminovia.portal.restore-validation";
const RESTORE_DESTINATION: &str = "/var/lib/postgresql/restore";

#[derive(Deserialize)]
struct Inspection {
    id: String,
    name: String,
    owner: String,
    network: String,
    ports: Option<Value>,
    running: bool,
    privileged: bool,
    mounts: Vec<(String, String, String)>,
}

fn invalid() -> io::Error {
    io::Error::other("invalid isolated restore container")
}

pub(super) fn owned_name(name: &str) -> Option<&str> {
    let ownership = name.strip_prefix(NAME_PREFIX)?;
    if ownership.len() != 36
        || !ownership.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
            }
        })
    {
        return None;
    }
    Some(ownership)
}

pub(super) fn inspect(name: &str, response: &str) -> io::Result<String> {
    let owner = owned_name(name).ok_or_else(invalid)?;
    let inspection: Inspection = serde_json::from_str(response).map_err(|_| invalid())?;
    let volume = format!("portal_restore_{}", owner.replace('-', ""));
    let mut seen = std::collections::BTreeSet::new();
    for (kind, name, destination) in &inspection.mounts {
        if kind != "volume" || !seen.insert(destination.as_str()) {
            return Err(invalid());
        }
        match destination.as_str() {
            RESTORE_DESTINATION if name == &volume => {}
            "/var/lib/postgresql/data" | "/etc/postgresql-custom"
                if name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()) => {}
            _ => return Err(invalid()),
        }
    }
    if inspection.id.len() != 64
        || !inspection
            .id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        || inspection.name != format!("/{name}")
        || inspection.owner != owner
        || inspection.network != "none"
        || inspection
            .ports
            .as_ref()
            .is_some_and(|ports| !ports.as_object().is_some_and(serde_json::Map::is_empty))
        || !inspection.running
        || inspection.privileged
        || !seen.contains(RESTORE_DESTINATION)
    {
        return Err(invalid());
    }
    Ok(inspection.id)
}

pub(super) fn destination(sharedir: &str) -> io::Result<String> {
    let prefix = ["/usr/", "/nix/"]
        .into_iter()
        .find(|prefix| sharedir.starts_with(prefix))
        .ok_or_else(invalid)?;
    if sharedir.len() <= prefix.len()
        || !sharedir
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'.' | b'-'))
        || sharedir
            .split('/')
            .skip(1)
            .any(|component| component.is_empty() || component == "." || component == "..")
    {
        return Err(invalid());
    }
    Ok(format!("{sharedir}/extension"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "portal-restore-12345678-1234-1234-1234-123456789abc";
    const OWNER: &str = "12345678-1234-1234-1234-123456789abc";
    const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn record() -> String {
        serde_json::json!({
            "id":ID,
            "name":format!("/{NAME}"),
            "owner":OWNER,
            "network":"none",
            "ports":null,
            "running":true,
            "privileged":false,
            "mounts":[["volume",format!("portal_restore_{}",OWNER.replace('-',"")),RESTORE_DESTINATION]]
        })
        .to_string()
    }

    #[test]
    fn accepts_only_the_owned_running_isolated_restore_container() {
        assert_eq!(inspect(NAME, &record()).unwrap(), ID);
        assert_eq!(
            destination("/usr/share/postgresql/17").unwrap(),
            "/usr/share/postgresql/17/extension"
        );
        assert_eq!(
            destination("/nix/store/postgresql/share").unwrap(),
            "/nix/store/postgresql/share/extension"
        );
    }

    #[test]
    fn rejects_wrong_owner_network_ports_mount_and_privilege() {
        for (field, value) in [
            ("owner", serde_json::json!("other")),
            ("network", serde_json::json!("bridge")),
            ("ports", serde_json::json!({"5432/tcp":[]})),
            ("running", serde_json::json!(false)),
            ("privileged", serde_json::json!(true)),
            (
                "mounts",
                serde_json::json!([["bind", "foreign", RESTORE_DESTINATION]]),
            ),
            (
                "mounts",
                serde_json::json!([["volume", "unrelated", RESTORE_DESTINATION]]),
            ),
        ] {
            let mut item: Value = serde_json::from_str(&record()).unwrap();
            item[field] = value;
            assert!(inspect(NAME, &item.to_string()).is_err(), "field {field}");
        }
        assert!(inspect("portal-restore-not-a-uuid", &record()).is_err());
    }

    #[test]
    fn rejects_sharedir_traversal_and_non_postgres_roots() {
        for path in [
            "/etc/postgresql",
            "/usr/share/../etc",
            "/usr/share//postgresql",
            "/nix/store/postgresql/./share",
            "/usr/share/postgresql/",
        ] {
            assert!(destination(path).is_err(), "path {path}");
        }
    }

    #[test]
    fn inspect_template_excludes_environment_and_mount_sources() {
        assert!(FORMAT.contains(".HostConfig.NetworkMode"));
        assert!(FORMAT.contains("$m.Destination"));
        assert!(!FORMAT.contains(".Config.Env"));
        assert!(!FORMAT.contains("$m.Source"));
        assert!(!FORMAT.contains("json .Mounts"));
        assert!(OWNER_LABEL.contains("restore-validation"));
    }
}
