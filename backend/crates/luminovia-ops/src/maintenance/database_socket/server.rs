use std::{
    fs::File,
    io::{self, Read},
};

use serde::Deserialize;

use super::system::docker;

pub(super) const DB: &str = "luminovia-supabase-db-1";
pub(super) const INTERNAL: &str = "/var/run/postgresql";
const EXTRA: &str = "/run/luminovia-postgres";
const SOURCE: &str = "/run/luminovia-postgres/socket";
const INTERNAL_SOCKET: &str = "/var/run/postgresql/.s.PGSQL.5432";
const EXTRA_SOCKET: &str = "/run/luminovia-postgres/.s.PGSQL.5432";
const IMAGE: &str = "supabase/postgres:17.12.0.000@sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de";
const COMMAND: &[&str] = &[
    "postgres",
    "-c",
    "config_file=/etc/postgresql/postgresql.conf",
    "-c",
    "log_min_messages=warning",
    "-c",
    "shared_buffers=1536MB",
    "-c",
    "effective_cache_size=4GB",
    "-c",
    "work_mem=12MB",
    "-c",
    "maintenance_work_mem=256MB",
    "-c",
    "max_connections=80",
    "-c",
    "effective_io_concurrency=200",
    "-c",
    "random_page_cost=1.1",
    "-c",
    "jit=off",
    "-c",
    "wal_buffers=16MB",
    "-c",
    "checkpoint_completion_target=0.9",
    "-c",
    "min_wal_size=512MB",
    "-c",
    "max_wal_size=2GB",
    "-c",
    "pg_stat_statements.track=top",
    "-c",
    "lock_timeout=2000ms",
    "-c",
    "idle_in_transaction_session_timeout=15000ms",
];
const LEGACY_COMMAND: &[&str] = &[
    "postgres",
    "-c",
    "config_file=/etc/postgresql/postgresql.conf",
    "-c",
    "log_min_messages=fatal",
    "-c",
    "shared_buffers=128MB",
    "-c",
    "work_mem=4MB",
    "-c",
    "maintenance_work_mem=64MB",
    "-c",
    "max_connections=60",
];
pub(super) fn socket_directories(expanded: bool) -> String {
    if expanded {
        format!("{INTERNAL},{EXTRA}")
    } else {
        INTERNAL.to_owned()
    }
}
const PROJECTION: &str = r#"{"id":{{json .Id}},"image":{{json .Config.Image}},"command":{{json .Config.Cmd}},"health":{{json .State.Health.Status}},"project":{{json (index .Config.Labels "com.docker.compose.project")}},"service":{{json (index .Config.Labels "com.docker.compose.service")}},"pid":{{json .State.Pid}},"mounts":{{json .Mounts}}}"#;
const IDENTITY: &str = r#"{"id":{{json .Id}},"pid":{{json .State.Pid}}}"#;

#[derive(Deserialize)]
struct Identity {
    id: String,
    pid: u32,
}

#[derive(Deserialize)]
struct Metadata {
    #[serde(flatten)]
    identity: Identity,
    image: String,
    command: Vec<String>,
    health: String,
    project: String,
    service: String,
    mounts: Vec<Mount>,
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

pub(super) struct Server {
    pub(super) id: String,
    pub(super) uid: u32,
    pub(super) pid: u32,
}

fn invalid() -> io::Error {
    io::Error::other("Unexpected PostgreSQL container identity, command, or socket mount.")
}

fn project(projection: &str) -> io::Result<String> {
    docker(
        &["inspect", "--type=container", "--format", projection, DB],
        None,
    )
}

fn validate(meta: &Metadata, expanded: bool) -> io::Result<()> {
    let setting = format!("unix_socket_directories={}", socket_directories(expanded));
    let matches_command = [COMMAND, LEGACY_COMMAND].into_iter().any(|base| {
        meta.command
            .iter()
            .map(String::as_str)
            .eq(base.iter().copied().chain(
                expanded
                    .then_some(["-c", setting.as_str()])
                    .into_iter()
                    .flatten(),
            ))
    });
    if meta.identity.pid <= 1
        || meta.identity.id.len() != 64
        || !meta
            .identity
            .id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || meta.image != IMAGE
        || meta.health != "healthy"
        || meta.project != "luminovia-supabase"
        || meta.service != "db"
        || !matches_command
    {
        return Err(invalid());
    }
    let mut socket_mounts = meta
        .mounts
        .iter()
        .filter(|mount| mount.destination == EXTRA || mount.source == SOURCE);
    let matched = socket_mounts.next();
    if expanded {
        if !matched.is_some_and(|mount| {
            mount.kind == "bind"
                && mount.writable
                && mount.destination == EXTRA
                && mount.source == SOURCE
        }) || socket_mounts.next().is_some()
        {
            return Err(invalid());
        }
    } else if matched.is_some() {
        return Err(invalid());
    }
    Ok(())
}

fn identity_mapping(text: &str) -> bool {
    text.split_ascii_whitespace().eq(["0", "0", "4294967295"])
}

fn check_mapping(pid: u32, kind: &str) -> io::Result<()> {
    let path = format!("/proc/{pid}/{kind}");
    let mut text = String::new();
    File::open(path)
        .and_then(|file| file.take(256).read_to_string(&mut text))
        .map_err(|_| invalid())?;
    if text.len() == 256 || !identity_mapping(&text) {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn inspect(expanded: bool) -> io::Result<Server> {
    let metadata: Metadata = serde_json::from_str(&project(PROJECTION)?).map_err(|_| invalid())?;
    validate(&metadata, expanded)?;
    let Identity { id, pid } = metadata.identity;
    check_mapping(pid, "uid_map")?;
    check_mapping(pid, "gid_map")?;
    let uid = docker(&["exec", &id, "id", "-u", "postgres"], None)?
        .trim()
        .parse::<u32>()
        .map_err(|_| invalid())?;
    let actual = docker(&["exec", &id, "stat", "-c", "%u", INTERNAL_SOCKET], None)?
        .trim()
        .parse::<u32>()
        .map_err(|_| invalid())?;
    if uid == 0 || uid >= 65534 || uid != actual {
        return Err(invalid());
    }
    Ok(Server { id, uid, pid })
}

impl Server {
    pub(super) fn verify_pid(&self) -> io::Result<()> {
        let actual: Identity = serde_json::from_str(&project(IDENTITY)?).map_err(|_| invalid())?;
        if actual.pid != self.pid || actual.id != self.id {
            return Err(invalid());
        }
        Ok(())
    }

    pub(super) fn socket_identity(&self) -> io::Result<(u64, u64)> {
        let stat = docker(
            &["exec", &self.id, "stat", "-c", "%d:%i", EXTRA_SOCKET],
            None,
        )?;
        parse_socket_identity(stat.trim())
    }
}

fn parse_socket_identity(stat: &str) -> io::Result<(u64, u64)> {
    let (device, inode) = stat.split_once(':').ok_or_else(invalid)?;
    Ok((
        device.parse().map_err(|_| invalid())?,
        inode.parse().map_err(|_| invalid())?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata_with(command: &[&str], expanded: bool) -> Metadata {
        let setting = format!("unix_socket_directories={}", socket_directories(expanded));
        Metadata {
            identity: Identity {
                id: "a".repeat(64),
                pid: 123,
            },
            image: IMAGE.into(),
            command: command
                .iter()
                .copied()
                .chain(
                    expanded
                        .then_some(["-c", setting.as_str()])
                        .into_iter()
                        .flatten(),
                )
                .map(str::to_owned)
                .collect(),
            health: "healthy".into(),
            project: "luminovia-supabase".into(),
            service: "db".into(),
            mounts: Vec::new(),
        }
    }

    fn metadata(expanded: bool) -> Metadata {
        metadata_with(COMMAND, expanded)
    }

    #[test]
    fn exact_command_and_socket_mount_depend_on_phase() {
        for command in [COMMAND, LEGACY_COMMAND] {
            let mut closed = metadata_with(command, false);
            assert!(validate(&closed, false).is_ok());
            assert!(validate(&closed, true).is_err());
            closed.command.push("-c".into());
            assert!(validate(&closed, false).is_err());

            let mut expanded = metadata_with(command, true);
            assert!(validate(&expanded, true).is_err());
            expanded.mounts.push(Mount {
                kind: "bind".into(),
                source: SOURCE.into(),
                destination: EXTRA.into(),
                writable: true,
            });
            assert!(validate(&expanded, true).is_ok());
            expanded.mounts[0].destination = INTERNAL.into();
            assert!(validate(&expanded, true).is_err());
        }
        let mut mixed = metadata(false);
        mixed.command[6] = "shared_buffers=128MB".into();
        assert!(validate(&mixed, false).is_err());
    }

    #[test]
    fn rejects_remaps_and_malformed_stat() {
        assert!(identity_mapping("         0          0 4294967295\n"));
        assert!(!identity_mapping("0 1000 4294967295"));
        assert!(!identity_mapping("0 0 1000\n1001 1001 999\n"));
        assert_eq!(parse_socket_identity("15:230").unwrap(), (15, 230));
        assert!(parse_socket_identity("15:230:0").is_err());
    }
}
