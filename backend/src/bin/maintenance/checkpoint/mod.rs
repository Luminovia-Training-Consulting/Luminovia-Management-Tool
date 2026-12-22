//! Single-use physical checkpoints for the installed, fenced KVM instance.
//! The caller owns the maintenance lock. No command accepts arbitrary mounts.
use super::host_files as files;
mod fingerprint;
#[cfg(test)]
pub(super) mod fixture {
    //! Test only the process boundary with synthetic Docker identities. The actual
    //! controller code performs all filesystem operations in a private directory.
    use super::{mounts::MOUNTS, *};
    use serde_json::json;
    use services::{BACKEND, WEB};
    use std::{cell::RefCell, fs};

    struct Host {
        root: PathBuf,
        paused: bool,
        offline: bool,
        web_off: bool,
        fault: &'static str,
    }
    tokio::task_local! {static HOST:RefCell<Host>;}

    fn source(root: &Path, project: &str, kind: &str, value: &str) -> PathBuf {
        if kind == "bind" {
            root.join(value)
        } else {
            root.join(format!("docker/volumes/{project}_{value}/_data"))
        }
    }

    fn identify(name: &str) -> (&'static str, &'static str, String) {
        for (n, service) in [
            "auth",
            "rest",
            "realtime",
            "storage",
            "api-gw",
            "functions",
            "db",
            "mailpit",
            "web",
        ]
        .into_iter()
        .enumerate()
        {
            let project = if service == "web" { WEB } else { BACKEND };
            let id = format!("{:064x}", n + 1);
            if name == format!("{project}-{service}-1") || id == name {
                return (project, service, id);
            }
        }
        panic!("unexpected service")
    }

    pub(in crate::maintenance) fn reply(args: &[&str]) -> Option<Outcome<String>> {
        HOST.try_with(|cell|{
        let mut host=cell.borrow_mut();
        let mut result=String::new();
        match args{
            ["ps",..]=>if host.fault=="orphan"{result="orphan".into();},
            ["info",..]=>result=host.root.join("docker").to_str().unwrap().into(),
            ["inspect","--type=container","--format",fields,name]=>{
                let (project,service,id)=identify(name);
                if fields.contains(".Mounts"){
                    let mounts:Vec<_>=MOUNTS.iter().filter(|m|m.2==service).map(|&(_,_,_,destination,kind,value)|{
                        json!({"Source":source(&host.root,project,kind,value),"Type":kind,"Destination":destination,"Name":format!("{project}_{value}")})
                    }).collect();
                    result=json!({"project":project,"service":service,"mounts":mounts}).to_string();
                }else{
                    let running=match service{"db"|"mailpit"=>!host.offline,"web"=>!host.web_off,_=>host.fault=="writer"};
                    result=json!({"id":id,"project":project,"service":service,"running":running,"paused":service=="web"&&host.paused,"health":"healthy"}).to_string();
                }
            }
            ["volume","inspect",_,_,volume]=>{
                let (project,value)=volume.split_once('_').unwrap();
                result=json!({"project":if host.fault=="owner"{"foreign"}else{project},"volume":value}).to_string();
            }
            ["pause",web]=>{assert_eq!(identify(web).1,"web");host.paused=true;}
            ["unpause",web]=>{assert_eq!(identify(web).1,"web");host.paused=false;}
            ["stop","--time","120",db,mail]=>{
                assert!(host.paused);
                assert_eq!((identify(db).1,identify(mail).1),("db","mailpit"));
                host.offline=true;
                if host.fault=="stop"{return Err("stop failed");}
            }
            ["start",_]=>host.offline=false,
            _=>panic!("unexpected command")
        }
        Ok(result)
    }).ok()
    }

    #[tokio::test]
    async fn controller_rehearses_both_profiles_and_resumes_after_partial_stop() {
        for (no_edge, fault) in [
            (true, ""),
            (false, ""),
            (true, "release"),
            (false, "release"),
            (true, "owner"),
            (true, "writer"),
            (true, "stop"),
            (true, "orphan"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            for path in [
                "www",
                "private",
                "private/updates",
                "private/update-backups",
                "private/update-backups/current",
            ] {
                files::create(&root.join(path)).unwrap();
            }
            let backup = root.join("private/update-backups/current");
            files::save(
                &backup.join("manifest.json"),
                &json!({"status":"complete","createdAt":jiff::Timestamp::now().to_string()}),
            )
            .unwrap();
            files::save(
                &root.join("private/updates/state.json"),
                &json!({"checkpointOwner":"runtime-checkpoint-v2","lastBackup":backup}),
            )
            .unwrap();
            fs::write(root.join("www/maintenance.enabled"), b"fenced").unwrap();
            for &(_, project, _, _, kind, value) in MOUNTS {
                let path = source(root, project, kind, value);
                fs::create_dir_all(&path).unwrap();
                fs::write(path.join("item"), b"preserve").unwrap();
            }
            let state = Host {
                root: root.into(),
                paused: false,
                offline: false,
                web_off: false,
                fault,
            };
            HOST.scope(RefCell::new(state), async {
                let source = backup_source(root, no_edge).await;
                if matches!(fault, "owner" | "writer" | "orphan") {
                    assert!(source.is_err());
                } else {
                    assert_eq!(source.unwrap().1, identify("luminovia-supabase-db-1").2);
                }
                let request = |action, id| Request {
                    backup: backup.clone(),
                    action,
                    no_edge,
                    public_unblocked: false,
                    id,
                };
                let result = run(root, request(Action::Capture, None)).await;
                HOST.with(|s| assert!(!s.borrow().offline && !s.borrow().paused));
                if !fault.is_empty() && fault != "release" {
                    assert!(result.is_err());
                    return;
                }
                let record = result.unwrap();
                assert_eq!(record.mounts.len(), if no_edge { 6 } else { 7 });
                assert!(released_checkpoint(&backup).is_err());
                if fault == "release" {
                    run(root, request(Action::Release, Some(record.id.clone())))
                        .await
                        .unwrap();
                    released_checkpoint(&backup).unwrap();
                    fs::write(backup.join("rollback-state/unknown"), b"preserve").unwrap();
                    assert!(released_checkpoint(&backup).is_err());
                    return;
                }
                fs::write(root.join("data/postgres/item"), b"candidate").unwrap();
                let restore = || request(Action::Restore, Some(record.id.clone()));
                assert!(run(root, restore()).await.is_err());
                HOST.with(|s| {
                    s.borrow_mut().offline = true;
                    s.borrow_mut().web_off = true;
                });
                let pending = run(root, restore()).await.unwrap();
                assert_eq!(pending.status, Status::DataRestoredPendingHealth);
                assert!(released_checkpoint(&backup).is_err());
                assert_eq!(
                    fs::read(root.join("data/postgres/item")).unwrap(),
                    b"preserve"
                );
                assert!(run(root, restore()).await.is_err());
            })
            .await;
        }
    }
}
mod mounts {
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
                if labels.project.as_deref() != Some(project)
                    || labels.volume.as_deref() != Some(value)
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
}
use super::host_services as services;
mod swap;

use super::preflight::{copy, docker};
use fingerprint::{Fingerprint, fingerprint};
use mounts::Mount;
use serde::{Deserialize, Serialize};
use std::{
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

pub(super) const ROOT: &str = "/opt/luminovia-portal";
const INVALID: &str = "invalid_runtime_checkpoint";
const FORMAT: &str = "luminovia-atomic-runtime-checkpoint-v2";
type Outcome<T> = Result<T, &'static str>;

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Incomplete,
    Complete,
    Restoring,
    RestoreSwapFailed,
    DataRestoredPendingHealth,
    Restored,
    Released,
}

#[derive(Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Fence {
    device: u64,
    inode: u64,
    changed: i64,
    nanos: i64,
}

pub(super) fn fence(root: &Path) -> Outcome<Fence> {
    files::gate(root)?;
    let m = root
        .join("www/maintenance.enabled")
        .symlink_metadata()
        .map_err(|_| INVALID)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o022 != 0
    {
        return Err(INVALID);
    }
    Ok(Fence {
        device: m.dev(),
        inode: m.ino(),
        changed: m.ctime(),
        nanos: m.ctime_nsec(),
    })
}

#[derive(Serialize, Deserialize)]
struct Entry {
    #[serde(flatten)]
    mount: Mount,
    #[serde(skip_serializing_if = "Option::is_none")]
    fingerprint: Option<Fingerprint>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    format: String,
    id: String,
    status: Status,
    root: PathBuf,
    backup: PathBuf,
    created_at: String,
    updated_at: String,
    no_edge: bool,
    fence: Fence,
    mounts: Vec<Entry>,
    failed_data_preserved: bool,
}

impl Record {
    fn dir(&self) -> PathBuf {
        self.backup.join("rollback-state")
    }
    fn save(&mut self, status: Status) -> Outcome<()> {
        self.status = status;
        self.updated_at = jiff::Timestamp::now().to_string();
        files::save(&self.dir().join("manifest.json"), self)
    }
    fn check(&self) -> Outcome<()> {
        if fence(&self.root)? != self.fence {
            return Err("runtime_checkpoint_fence_changed");
        }
        let state: serde_json::Value =
            serde_json::from_slice(&files::read(&self.root.join("private/updates/state.json"))?)
                .map_err(|_| INVALID)?;
        if state.get("checkpointOwner").and_then(|v| v.as_str()) != Some("runtime-checkpoint-v2")
            || state.get("lastBackup").and_then(|v| v.as_str()) != self.backup.to_str()
        {
            return Err("runtime_checkpoint_backup_changed");
        }
        Ok(())
    }
    fn matches(&self, mounts: &[Mount]) -> Outcome<()> {
        if !self.mounts.iter().map(|e| &e.mount).eq(mounts) {
            return Err("runtime_recovery_mount_identity_changed");
        }
        for item in mounts {
            let m = item.source.symlink_metadata().map_err(|_| INVALID)?;
            if !m.is_dir() || m.dev() != self.backup.metadata().map_err(|_| INVALID)?.dev() {
                return Err("recovery_cross_filesystem_mount_requires_review");
            }
        }
        Ok(())
    }
    fn begin(root: &Path, backup: &Path, no_edge: bool, mounts: Vec<Mount>) -> Outcome<Self> {
        let now = jiff::Timestamp::now().to_string();
        let mut record = Self {
            format: FORMAT.into(),
            id: luminovia_backend::hex::random_hex(16).map_err(|_| INVALID)?,
            status: Status::Incomplete,
            root: root.into(),
            backup: backup.into(),
            created_at: now.clone(),
            updated_at: now,
            no_edge,
            fence: fence(root)?,
            mounts: vec![],
            failed_data_preserved: false,
        };
        record.check()?;
        if mounts.is_empty() {
            return Err(INVALID);
        }
        let mut size = 0u64;
        for mount in mounts {
            size = size
                .checked_add(fingerprint::live_size(&mount.source)?)
                .ok_or(INVALID)?;
            record.mounts.push(Entry {
                mount,
                fingerprint: None,
            });
        }
        files::space(backup, size.checked_mul(2).ok_or(INVALID)?)?;
        let dir = record.dir();
        files::create(&dir)?;
        files::create(&dir.join("copies"))?;
        files::save(&dir.join(".owner"), &record.id)?;
        record.save(Status::Incomplete)?;
        Ok(record)
    }
    fn load(root: &Path, request: &Request, status: Status) -> Outcome<Self> {
        let dir = request.backup.join("rollback-state");
        let s: Self = serde_json::from_slice(&files::read(&dir.join("manifest.json"))?)
            .map_err(|_| INVALID)?;
        let owner: String =
            serde_json::from_slice(&files::read(&dir.join(".owner"))?).map_err(|_| INVALID)?;
        if s.format != FORMAT
            || s.id != owner
            || s.status != status
            || s.root != root
            || s.backup != request.backup
            || s.no_edge != request.no_edge
            || s.mounts.is_empty()
            || request.id.as_ref() != Some(&s.id)
        {
            return Err("invalid_or_consumed_runtime_checkpoint");
        }
        s.check()?;
        Ok(s)
    }
    async fn capture(&mut self) -> Outcome<()> {
        self.check()?;
        let mut total = 0u64;
        for item in &mut self.mounts {
            let fp = fingerprint(&item.mount.source)?;
            total = total.checked_add(fp.bytes).ok_or(INVALID)?;
            item.fingerprint = Some(fp);
        }
        files::space(&self.backup, total.checked_mul(2).ok_or(INVALID)?)?;
        let copies = self.dir().join("copies");
        for item in &self.mounts {
            verified_copy(
                &item.mount.source,
                &copies.join(&item.mount.id),
                item.fingerprint.as_ref().ok_or(INVALID)?,
            )
            .await?;
        }
        self.check()?;
        self.save(Status::Complete)
    }
}

async fn verified_copy(source: &Path, target: &Path, expected: &Fingerprint) -> Outcome<()> {
    files::create(target)?;
    copy(source, target, 600).await?;
    if &fingerprint(target)? != expected {
        return Err("recovery_checkpoint_copy_mismatch");
    }
    Ok(())
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Action {
    Capture,
    Restore,
    Confirm,
    Release,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: Action,
    backup: PathBuf,
    no_edge: bool,
    public_unblocked: bool,
    id: Option<String>,
}

async fn run(root: &Path, request: Request) -> Outcome<Record> {
    if request.public_unblocked {
        return Err("automatic_data_restore_forbidden_after_public_unblock");
    }
    files::gate(root)?;
    files::backup(root, &request.backup, request.action == Action::Capture)?;
    match request.action {
        Action::Capture => {
            if request.id.is_some() {
                return Err(INVALID);
            }
            services::stopped(request.no_edge).await?;
            let mounts = mounts::inventory(root, request.no_edge).await?;
            let mut record = Record::begin(root, &request.backup, request.no_edge, mounts)?;
            let token = services::quiesce().await?;
            let result = async {
                services::stopped(request.no_edge).await?;
                record.matches(&mounts::inventory(root, request.no_edge).await?)?;
                record.capture().await
            }
            .await;
            services::resume(token).await?;
            result?;
            Ok(record)
        }
        Action::Restore => {
            let mut record = Record::load(root, &request, Status::Complete)?;
            services::verify_offline(request.no_edge).await?;
            record.matches(&mounts::inventory(root, request.no_edge).await?)?;
            swap::prepare(&record).await?;
            services::verify_offline(request.no_edge).await?;
            record.matches(&mounts::inventory(root, request.no_edge).await?)?;
            swap::replace(&mut record)?;
            Ok(record)
        }
        Action::Confirm | Action::Release => {
            let confirm = request.action == Action::Confirm;
            let mut record = Record::load(
                root,
                &request,
                if confirm {
                    Status::DataRestoredPendingHealth
                } else {
                    Status::Complete
                },
            )?;
            record.save(if confirm {
                Status::Restored
            } else {
                Status::Released
            })?;
            Ok(record)
        }
    }
}

// A failed candidate is retained for operator review even after a successful restore.
pub(super) fn released_checkpoint(backup: &Path) -> Outcome<()> {
    let dir = backup.join("rollback-state");
    let copies = dir.join("copies");
    if !files::private_dir(&dir)
        || !files::private_dir(&copies)
        || std::fs::read_dir(&dir).map_err(|_| INVALID)?.count() != 3
    {
        return Err(INVALID);
    }
    let record: Record =
        serde_json::from_slice(&files::read(&dir.join("manifest.json"))?).map_err(|_| INVALID)?;
    let owner: String =
        serde_json::from_slice(&files::read(&dir.join(".owner"))?).map_err(|_| INVALID)?;
    let expected: Vec<_> = mounts::MOUNTS
        .iter()
        .filter(|m| !record.no_edge || m.2 != "functions")
        .map(|m| m.0)
        .collect();
    if record.format != FORMAT
        || record.status != Status::Released
        || record.failed_data_preserved
        || owner != record.id
        || owner.len() != 32
        || !owner
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || record.backup != backup
        || record.root.join("private/update-backups") != backup.parent().ok_or(INVALID)?
        || record.mounts.len() != expected.len()
        || std::fs::read_dir(&copies).map_err(|_| INVALID)?.count() != expected.len()
    {
        return Err(INVALID);
    }
    for (entry, id) in record.mounts.iter().zip(expected) {
        if entry.mount.id != id
            || entry.fingerprint.is_none()
            || !copies.join(id).symlink_metadata().is_ok_and(|m| m.is_dir())
        {
            return Err(INVALID);
        }
    }
    Ok(())
}

pub(super) async fn backup_source(root: &Path, no_edge: bool) -> Outcome<(Fence, String)> {
    let gate = fence(root)?;
    let id = services::backup_source(no_edge).await?;
    mounts::inventory(root, no_edge).await?;
    Ok((gate, id))
}

pub(crate) async fn execute() -> Outcome<()> {
    let request = files::root_request(INVALID)?;
    let record = run(Path::new(ROOT), request).await?;
    let result = serde_json::json!({"id":record.id,"status":record.status});
    serde_json::to_writer(io::stdout().lock(), &result).map_err(|_| INVALID)
}
