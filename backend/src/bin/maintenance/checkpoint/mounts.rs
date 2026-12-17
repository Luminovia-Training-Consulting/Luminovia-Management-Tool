//! Inventory the fixed Compose bind mounts and named volumes for a checkpoint.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use super::services::{BACKEND, WEB};
pub(super) const MOUNTS: &[(&str, &str, &str, &str, &str, &str)] = &[
    (
        "postgres",
        BACKEND,
        "db",
        "/var/lib/postgresql/data",
        "bind",
        "data/postgres",
    ),
    (
        "postgres-keys",
        BACKEND,
        "db",
        "/etc/postgresql-custom",
        "volume",
        "db-config",
    ),
    (
        "storage",
        BACKEND,
        "storage",
        "/var/lib/storage",
        "bind",
        "data/storage",
    ),
    (
        "mailpit",
        BACKEND,
        "mailpit",
        "/data",
        "bind",
        "data/mailpit",
    ),
    (
        "deno-cache",
        BACKEND,
        "functions",
        "/root/.cache/deno",
        "volume",
        "deno-cache",
    ),
    ("caddy-data", WEB, "web", "/data", "volume", "caddy_data"),
    (
        "caddy-config",
        WEB,
        "web",
        "/config",
        "volume",
        "caddy_config",
    ),
];

#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq)]
pub(super) struct Mount {
    pub(super) id: String,
    pub(super) project: String,
    pub(super) service: String,
    pub(super) destination: String,
    pub(super) kind: String,
    pub(super) source: PathBuf,
}

#[derive(Deserialize)]
struct DockerMount {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "Source")]
    source: PathBuf,
    #[serde(rename = "Destination")]
    destination: String,
    #[serde(rename = "Name")]
    name: Option<String>,
}

#[derive(Deserialize)]
struct ContainerMountInventory {
    project: String,
    service: String,
    mounts: Vec<DockerMount>,
}

#[derive(Deserialize)]
struct VolumeLabels {
    project: Option<String>,
    volume: Option<String>,
}

const MOUNTS_FORMAT: &str = r#"{"project":{{json (index .Config.Labels "com.docker.compose.project")}},"service":{{json (index .Config.Labels "com.docker.compose.service")}},"mounts":{{json .Mounts}}}"#;
const VOLUME_LABELS_FORMAT: &str = r#"{"project":{{json (index .Labels "com.docker.compose.project")}},"volume":{{json (index .Labels "com.docker.compose.volume")}}}"#;

fn plain_directory(path: &Path) -> bool {
    if fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink() || !metadata.is_dir())
        .unwrap_or(true)
    {
        return false;
    }
    !path.ancestors().skip(1).any(|parent| {
        fs::symlink_metadata(parent)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(true)
    }) && path.is_absolute()
        && path.canonicalize().is_ok_and(|canonical| canonical == path)
}

fn overlaps(mounts: &[Mount]) -> bool {
    for (index, left) in mounts.iter().enumerate() {
        for (other_index, right) in mounts.iter().enumerate() {
            if index != other_index && left.source.starts_with(&right.source) {
                return true;
            }
        }
    }
    false
}

pub(super) async fn inventory(root: &Path, no_edge: bool) -> Result<Vec<Mount>, &'static str> {
    if !root.is_absolute() || !plain_directory(root) {
        return Err("unsafe_recovery_directory");
    }
    let docker_root_raw =
        super::docker(&["info", "--format", "{{.DockerRootDir}}"], None, 30).await?;
    let docker_root = PathBuf::from(docker_root_raw.trim());
    if !docker_root.is_absolute() || !plain_directory(&docker_root) {
        return Err("unsafe_recovery_directory");
    }

    let mut service_mounts = BTreeMap::new();
    for &(_, project, service, _, _, _) in MOUNTS {
        if no_edge && service == "functions" {
            continue;
        }
        if service_mounts.contains_key(&(project, service)) {
            continue;
        }
        let name = format!("{project}-{service}-1");
        let raw = super::docker(
            &[
                "inspect",
                "--type=container",
                "--format",
                MOUNTS_FORMAT,
                &name,
            ],
            None,
            30,
        )
        .await?;
        let inventory: ContainerMountInventory = serde_json::from_str(raw.trim())
            .map_err(|_| "recovery_container_ownership_mismatch")?;
        if inventory.project != project || inventory.service != service {
            return Err("recovery_container_ownership_mismatch");
        }
        service_mounts.insert((project, service), inventory.mounts);
    }

    let mut result = Vec::new();
    for &(id, project, service, destination, kind, value) in MOUNTS {
        if no_edge && service == "functions" {
            continue;
        }
        let rows = service_mounts
            .get(&(project, service))
            .ok_or("unexpected_recovery_service_mount")?;
        let matches: Vec<_> = rows
            .iter()
            .filter(|row| row.destination == destination)
            .collect();
        if matches.len() != 1 || matches[0].kind != kind {
            return Err("unexpected_recovery_service_mount");
        }
        let row = matches[0];
        let source = &row.source;
        if !plain_directory(source) {
            return Err("unsafe_recovery_directory");
        }
        if kind == "bind" {
            if source != &root.join(value) {
                return Err("unexpected_recovery_bind_path");
            }
        } else {
            let volume = format!("{project}_{value}");
            let expected_source = docker_root.join("volumes").join(&volume).join("_data");
            if row.name.as_deref() != Some(volume.as_str()) || source != &expected_source {
                return Err("unexpected_recovery_volume_path");
            }
            let labels_raw = super::docker(
                &[
                    "volume",
                    "inspect",
                    "--format",
                    VOLUME_LABELS_FORMAT,
                    &volume,
                ],
                None,
                30,
            )
            .await?;
            let labels: VolumeLabels = serde_json::from_str(labels_raw.trim())
                .map_err(|_| "recovery_volume_ownership_mismatch")?;
            if labels.project.as_deref() != Some(project) || labels.volume.as_deref() != Some(value)
            {
                return Err("recovery_volume_ownership_mismatch");
            }
        }
        result.push(Mount {
            id: id.into(),
            project: project.into(),
            service: service.into(),
            destination: destination.into(),
            kind: kind.into(),
            source: source.clone(),
        });
    }
    if overlaps(&result) {
        return Err("overlapping_recovery_mounts");
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mount(source: &str) -> Mount {
        Mount {
            id: "fixture".into(),
            project: BACKEND.into(),
            service: "db".into(),
            destination: "/data".into(),
            kind: "bind".into(),
            source: PathBuf::from(source),
        }
    }

    #[test]
    fn mount_wire_is_stable_and_round_trips() {
        let mount = mount("/srv/luminovia/data");
        let wire = serde_json::to_value(&mount).unwrap();
        assert_eq!(wire["id"], "fixture");
        assert_eq!(wire["source"], "/srv/luminovia/data");
        assert_eq!(serde_json::from_value::<Mount>(wire).unwrap(), mount);
    }

    #[test]
    fn rejects_duplicate_and_nested_sources() {
        assert!(overlaps(&[mount("/srv/data"), mount("/srv/data")]));
        assert!(overlaps(&[mount("/srv/data"), mount("/srv/data/child")]));
        assert!(!overlaps(&[mount("/srv/data"), mount("/srv/database")]));
    }

    #[test]
    fn only_canonical_absolute_directories_are_accepted() {
        let directory = tempfile::tempdir().unwrap();
        assert!(plain_directory(directory.path()));
        assert!(!plain_directory(Path::new(".")));
        let linked = directory.path().with_extension("link");
        std::os::unix::fs::symlink(directory.path(), &linked).unwrap();
        assert!(!plain_directory(&linked));
        std::fs::remove_file(linked).unwrap();
    }

    #[test]
    fn reviewed_mounts_have_unique_identities_and_fixed_writers() {
        let ids: std::collections::BTreeSet<_> = MOUNTS.iter().map(|row| row.0).collect();
        assert_eq!(ids.len(), MOUNTS.len());
        assert_eq!(MOUNTS.len(), 7);
        assert!(MOUNTS.iter().any(|row| row.2 == "functions"));
    }
}
