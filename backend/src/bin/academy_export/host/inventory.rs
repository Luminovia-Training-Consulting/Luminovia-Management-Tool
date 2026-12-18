//! Inspect ownership facts only. Full Docker configs contain credentials.
use super::{Containers, STORAGE_BINARY, capture, invalid};
use luminovia_backend::hex::is_lower_hex;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};

const FACTS: &str = concat!(
    r#"{"Id":{{json .Id}},"Config":{"Image":{{json .Config.Image}},"Labels":{ "#,
    r#"{{with .Config.Labels}}"com.docker.compose.project":{{json (index . "com.docker.compose.project")}},"#,
    r#""com.docker.compose.service":{{json (index . "com.docker.compose.service")}}{{end}}}},"#,
    r#""State":{"Status":{{json .State.Status}}},"Mounts":{{json .Mounts}},"#,
    r#""NetworkSettings":{"Ports":{{json .NetworkSettings.Ports}},"Networks":{{json .NetworkSettings.Networks}}}}"#
);

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Record {
    id: String,
    config: Config,
    state: State,
    mounts: Vec<Mount>,
    network_settings: Network,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Config {
    image: String,
    labels: Option<BTreeMap<String, Option<String>>>,
}

#[derive(Deserialize)]
struct State {
    #[serde(rename = "Status")]
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Network {
    networks: BTreeMap<String, serde::de::IgnoredAny>,
    ports: Option<BTreeMap<String, Option<Vec<serde::de::IgnoredAny>>>>,
}

#[derive(Deserialize)]
struct Mount {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "Source")]
    source: String,
    #[serde(rename = "Destination")]
    destination: String,
    #[serde(rename = "RW")]
    writable: bool,
}

fn pinned(image: &str) -> bool {
    image.split_once("@sha256:").is_some_and(|(name, digest)| {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"./:_-".contains(&b))
            && is_lower_hex(digest, 64)
    })
}

fn absolute(path: &Path) -> bool {
    path.is_absolute() && !path.components().any(|c| c == Component::ParentDir)
}

pub(super) fn protected_binary(path: &Path) -> io::Result<()> {
    if !absolute(path) {
        return Err(invalid());
    }
    let mut entry = std::path::PathBuf::new();
    for component in path.components() {
        entry.push(component);
        let info = entry.symlink_metadata()?;
        if info.uid() != 0
            || info.mode() & 0o022 != 0
            || if entry == path {
                !info.is_file() || info.mode() & 0o111 == 0
            } else {
                !info.is_dir()
            }
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn bind(mounts: &[Mount], target: &str, source: &Path, executable: bool) -> io::Result<()> {
    let mut matches = mounts
        .iter()
        .filter(|m| overlaps(Path::new(&m.destination), Path::new(target)));
    let m = matches.next().ok_or_else(invalid)?;
    if matches.next().is_some()
        || m.destination != target
        || m.kind != "bind"
        || source.as_os_str() != std::ffi::OsStr::new(&m.source)
        || (executable && m.writable)
    {
        return Err(invalid());
    }
    Ok(())
}

fn verify(
    root: &Path,
    project: &str,
    rows: &[Record],
    resolve: impl Fn(&Path) -> io::Result<std::path::PathBuf>,
    validate_binary: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<Containers> {
    let network = format!("{project}-backend");
    let binary = Path::new(STORAGE_BINARY);
    let mut db = None;
    let mut storage = None;
    for row in rows {
        let label = |key: &str| row.config.labels.as_ref()?.get(key)?.as_deref();
        let dedicated = label("com.docker.compose.project") == Some(project);
        let net = &row.network_settings;
        for mount in &row.mounts {
            if dedicated && !absolute(Path::new(&mount.destination)) {
                return Err(invalid());
            }
            if mount.writable && !mount.source.is_empty() {
                let source = Path::new(&mount.source);
                let forbidden =
                    |path: &Path| binary.starts_with(path) || (!dedicated && overlaps(path, root));
                if !absolute(source) || forbidden(source) || forbidden(&resolve(source)?) {
                    return Err(invalid());
                }
            }
        }
        if !dedicated {
            if net.networks.contains_key(&network) {
                return Err(invalid());
            }
            continue;
        }
        if row.state.status != "running"
            || !pinned(&row.config.image)
            || net.networks.len() != 1
            || !net.networks.contains_key(&network)
            || net
                .ports
                .iter()
                .flat_map(|ports| ports.values())
                .flatten()
                .any(|bindings| !bindings.is_empty())
            || !is_lower_hex(&row.id, 64)
        {
            return Err(invalid());
        }
        match label("com.docker.compose.service") {
            Some("db") if db.is_none() => {
                bind(
                    &row.mounts,
                    "/var/lib/postgresql/data",
                    &root.join("data/postgres"),
                    false,
                )?;
                db = Some(row.id.clone());
            }
            Some("storage") if storage.is_none() => {
                bind(
                    &row.mounts,
                    "/var/lib/storage",
                    &root.join("data/storage"),
                    false,
                )?;
                bind(&row.mounts, STORAGE_BINARY, binary, true)?;
                storage = Some(row.id.clone());
            }
            _ => return Err(invalid()),
        }
    }
    let containers = Containers {
        db: db.ok_or_else(invalid)?,
        storage: storage.ok_or_else(invalid)?,
    };
    validate_binary(binary)?;
    Ok(containers)
}

pub(super) fn check(root: &Path, id: &str) -> io::Result<Containers> {
    let output = capture(&["ps", "--quiet", "--no-trunc"])?;
    let mut pending = BTreeSet::new();
    for token in std::str::from_utf8(&output)
        .map_err(|_| invalid())?
        .split_ascii_whitespace()
    {
        if !is_lower_hex(token, 64) || !pending.insert(token) {
            return Err(invalid());
        }
    }
    if pending.len() < 2 {
        return Err(invalid());
    }
    let mut args = vec!["inspect", "--type", "container", "--format", FACTS];
    args.extend(pending.iter().copied());
    let bytes = capture(&args)?;
    let mut records = Vec::new();
    for row in serde_json::Deserializer::from_slice(&bytes).into_iter::<Record>() {
        let row = row.map_err(|_| invalid())?;
        if !pending.remove(row.id.as_str()) {
            return Err(invalid());
        }
        records.push(row);
    }
    if !pending.is_empty() {
        return Err(invalid());
    }
    verify(
        root,
        &format!("academy-{}", id.replace('-', "")),
        &records,
        Path::canonicalize,
        protected_binary,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn fixture() -> Vec<Value> {
        let mut rows = Vec::new();
        for (service, name, target, key) in [
            ("db", "postgres", "/var/lib/postgresql/data", "a"),
            ("storage", "storage", "/var/lib/storage", "b"),
        ] {
            rows.push(json!({
                "Id":key.repeat(64), "State":{"Status":"running"},
                "Config":{"Image":format!("service@sha256:{}", "c".repeat(64)),
                    "Labels":{"com.docker.compose.project":"academy-example","com.docker.compose.service":service}},
                "Mounts":[{"Destination":target,"Source":format!("/owned/private/data/{name}"),"Type":"bind","RW":true}],
                "NetworkSettings":{"Networks":{"academy-example-backend":{}},"Ports":{"5000/tcp":null}}
            }));
        }
        rows[1]["Mounts"].as_array_mut().unwrap().push(json!({
            "Destination":STORAGE_BINARY,"Source":STORAGE_BINARY,"Type":"bind","RW":false
        }));
        rows
    }

    fn evaluate(rows: Vec<Value>, trusted: bool) -> io::Result<Containers> {
        let records: Vec<Record> = serde_json::from_value(Value::Array(rows))?;
        verify(
            Path::new("/owned/private"),
            "academy-example",
            &records,
            |p| Ok(p.to_owned()),
            |path| {
                assert_eq!(path, Path::new(STORAGE_BINARY));
                trusted.then_some(()).ok_or_else(invalid)
            },
        )
    }

    #[test]
    fn only_a_protected_exclusive_read_only_exporter_is_accepted() {
        let ok = evaluate(fixture(), true).unwrap();
        assert_eq!(ok.db, "a".repeat(64));
        assert_eq!(ok.storage, "b".repeat(64));
        assert!(evaluate(fixture(), false).is_err());
        let original = fixture()[1]["Mounts"][1].clone();
        let mut unspecified = original.clone();
        unspecified.as_object_mut().unwrap().remove("RW");
        let mut replacements = vec![vec![], vec![unspecified]];
        for (key, value) in [
            ("Source", json!("/foreign")),
            ("Destination", json!("/foreign")),
            ("Type", json!("volume")),
            ("RW", json!(true)),
        ] {
            let mut altered = original.clone();
            altered[key] = value;
            replacements.push(vec![altered]);
        }
        for destination in [
            STORAGE_BINARY.to_string(),
            format!("{STORAGE_BINARY}/child"),
            "/usr/local/libexec/luminovia".into(),
            "/other/../alias".into(),
            "relative".into(),
        ] {
            let mut shadow = original.clone();
            shadow["Destination"] = json!(destination);
            replacements.push(vec![original.clone(), shadow]);
        }
        for replacement in replacements {
            let mut rows = fixture();
            let mounts = rows[1]["Mounts"].as_array_mut().unwrap();
            mounts.truncate(1);
            mounts.extend(replacement);
            assert!(evaluate(rows, true).is_err());
        }
    }

    #[test]
    fn rejects_foreign_writers_and_backend_members() {
        for source in [
            STORAGE_BINARY,
            "/usr/local/libexec/luminovia",
            "/owned",
            "/owned/private/data/storage",
        ] {
            let mut rows = fixture();
            let mut foreign = rows[0].clone();
            foreign["Config"]["Labels"] = Value::Null;
            foreign["NetworkSettings"]["Networks"] = json!({});
            foreign["Mounts"][0]["Source"] = json!(source);
            rows.push(foreign);
            assert!(evaluate(rows, true).is_err(), "{source}");
        }
        let mut rows = fixture();
        let mut foreign = rows[0].clone();
        foreign["Config"]["Labels"] = Value::Null;
        foreign["Mounts"] = json!([]);
        rows.push(foreign);
        assert!(evaluate(rows, true).is_err());
    }

    #[test]
    fn requires_dedicated_running_services_and_unpublished_ports() {
        for (pointer, value) in [
            ("/Mounts/0/Source", json!("/foreign")),
            (
                "/NetworkSettings/Ports/5000~1tcp",
                json!([{"HostPort":"4000"}]),
            ),
            (
                "/NetworkSettings/Networks",
                json!({"academy-example-backend":{}, "other":{}}),
            ),
            ("/State/Status", json!("paused")),
            ("/Config/Image", json!("service:latest")),
            ("/Config/Labels/com.docker.compose.service", json!("db")),
            ("/Config/Labels/com.docker.compose.service", json!("web")),
            ("/Id", json!("short")),
        ] {
            let mut rows = fixture();
            *rows[1].pointer_mut(pointer).unwrap() = value;
            assert!(evaluate(rows, true).is_err(), "{pointer}");
        }
    }
}
