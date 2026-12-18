//! Operator-pinned PostgreSQL 17 rehearsal. No live mounts or ports are
//! passed to the candidate. A failed copy must still resume the original ID.
use super::{candidate, catalogue, docker, filesystem, process, workers};
use luminovia_backend::hex::is_lower_hex;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

type Result<T> = std::result::Result<T, &'static str>;
const ROOT: &str = "/opt/luminovia-portal";
const DB: &str = "luminovia-supabase-db-1";
const INVALID: &str = "invalid_postgres_preflight_request";
const SOURCE: &str = "unexpected_postgres_source";
const PRIVATE: &str = "unsafe_postgres_preflight_workspace";
const OWNER: &str = "postgres_preflight_cleanup_ownership_mismatch";
const LABEL: &str = "org.luminovia.postgres-preflight";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    tree: PathBuf,
    backup: PathBuf,
    image: String,
    no_edge: bool,
    settings: candidate::Settings,
}
#[derive(Deserialize)]
struct Source {
    id: String,
    health: String,
    project: String,
    service: String,
    mounts: Vec<Mount>,
}
#[derive(Deserialize)]
struct Mount {
    #[serde(rename = "Source")]
    source: PathBuf,
    #[serde(rename = "Destination")]
    destination: String,
}

impl Source {
    fn path(&self, target: &str) -> Result<&Path> {
        let mut found = self.mounts.iter().filter(|m| m.destination == target);
        let path = &found.next().ok_or(SOURCE)?.source;
        if found.next().is_some() || !path.is_absolute() || path == Path::new("/") {
            return Err(SOURCE);
        }
        Ok(path)
    }
    async fn inspect() -> Result<Self> {
        let fields = r#"{"id":{{json .Id}},"health":{{json .State.Health.Status}},"project":{{json (index .Config.Labels "com.docker.compose.project")}},"service":{{json (index .Config.Labels "com.docker.compose.service")}},"mounts":{{json .Mounts}}}"#;
        let raw = docker(
            &["inspect", "--type=container", "--format", fields, DB],
            None,
            10,
        )
        .await?;
        let source: Self = serde_json::from_str(&raw).map_err(|_| SOURCE)?;
        if !is_lower_hex(&source.id, 64)
            || source.health != "healthy"
            || source.project != "luminovia-supabase"
            || source.service != "db"
        {
            return Err(SOURCE);
        }
        Ok(source)
    }
}

fn workspace(root: &Path) -> Result<tempfile::TempDir> {
    let dir = root.join("private/postgres-preflight");
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        _ => return Err(PRIVATE),
    }
    let metadata = dir.symlink_metadata().map_err(|_| PRIVATE)?;
    if !metadata.is_dir()
        || metadata.uid() != rustix::process::geteuid().as_raw()
        || metadata.permissions().mode() & 0o7777 != 0o700
        || dir.canonicalize().map_err(|_| PRIVATE)? != dir
    {
        return Err(PRIVATE);
    }
    tempfile::Builder::new()
        .prefix("candidate-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(dir)
        .map_err(|_| PRIVATE)
}

async fn clone_stopped(id: &str, data: &Path, config: &Path, dir: &Path) -> Result<()> {
    docker(&["stop", "--time", "120", id], None, 145).await?;
    if docker(&["inspect", "--format", "{{.State.Status}}", id], None, 15).await? != "exited" {
        return Err(SOURCE);
    }
    for (path, name, seconds) in [(data, "data", 600), (config, "config", 120)] {
        filesystem::plain(path)?;
        let dest = dir.join(name);
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&dest)
            .map_err(|_| PRIVATE)?;
        process::copy(path, &dest, seconds).await?;
        filesystem::plain(&dest)?;
    }
    if docker(&["inspect", "--format", "{{.State.Status}}", id], None, 15).await? != "exited" {
        return Err(SOURCE);
    }
    Ok(())
}

async fn resume(id: &str) -> Result<()> {
    if Source::inspect().await.is_ok_and(|s| s.id == id) {
        return Ok(());
    }
    docker(&["start", id], None, 120).await?;
    for _ in 0..120 {
        if Source::inspect().await.is_ok_and(|s| s.id == id) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err("postgres_original_not_ready")
}

async fn fingerprints(
    id: &str,
    names: &[String],
    plan: &catalogue::Plan,
) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    for db in names {
        let hash = process::query(id, db, &plan.fingerprint, true).await?;
        result.insert(db.clone(), hash);
    }
    Ok(result)
}
async fn names(id: &str, plan: &catalogue::Plan) -> Result<Vec<String>> {
    catalogue::names(&process::query(id, "postgres", &plan.databases, false).await?)
}

async fn compare(
    id: &str,
    plan: &catalogue::Plan,
    baseline: &BTreeMap<String, String>,
) -> Result<()> {
    let version = process::query(id, "postgres", &plan.version, false).await?;
    if !version
        .parse::<u32>()
        .is_ok_and(|v| (170000..180000).contains(&v))
    {
        return Err("postgres_candidate_wrong_major");
    }
    let databases = names(id, plan).await?;
    if !databases.iter().eq(baseline.keys()) {
        return Err("postgres_candidate_database_inventory_changed");
    }
    if &fingerprints(id, &databases, plan).await? != baseline {
        return Err("postgres_candidate_data_or_permissions_changed");
    }
    for db in databases {
        catalogue::collations(&process::query(id, &db, &plan.collations, false).await?)?;
    }
    catalogue::collations(&process::query(id, "postgres", &plan.database_collations, false).await?)
}

async fn owned(name: &str) -> Result<String> {
    let fields = format!(r#"{{{{.Id}}}} {{{{index .Config.Labels "{LABEL}"}}}}"#);
    let response = docker(
        &["inspect", "--type=container", "--format", &fields, name],
        None,
        15,
    )
    .await?;
    let (id, owner) = response.split_once(' ').ok_or(OWNER)?;
    if !is_lower_hex(id, 64) || owner != name {
        return Err(OWNER);
    }
    Ok(id.into())
}

async fn rehearse(
    name: &str,
    options: Vec<String>,
    plan: &catalogue::Plan,
    baseline: &BTreeMap<String, String>,
) -> Result<()> {
    let label = format!("{LABEL}={name}");
    let mut args = vec!["create", "--name", name, "--label", &label];
    args.extend(options.iter().map(String::as_str));
    let id = docker(&args, None, 120).await?;
    if owned(name).await? != id {
        return Err(OWNER);
    }
    docker(&["start", &id], None, 120).await?;
    for _ in 0..120 {
        if docker(&["exec", &id, "pg_isready", "-U", "postgres"], None, 5)
            .await
            .is_ok()
        {
            return compare(&id, plan, baseline).await;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err("postgres_candidate_not_ready")
}
async fn cleanup(name: &str) -> Result<()> {
    let filter = format!("name=^/{name}$");
    let id = docker(
        &[
            "ps",
            "--all",
            "--no-trunc",
            "--filter",
            &filter,
            "--format",
            "{{.ID}}",
        ],
        None,
        15,
    )
    .await?;
    if id.is_empty() {
        return Ok(());
    }
    if owned(name).await? != id {
        return Err(OWNER);
    }
    docker(&["rm", "--force", "--volumes", &id], None, 120).await?;
    Ok(())
}

async fn probe(request: Request) -> Result<serde_json::Value> {
    if !candidate::valid_image(&request.image) || !request.tree.is_absolute() {
        return Err(INVALID);
    }
    let plan = catalogue::load(&request.tree)?;
    verify(request, plan, Path::new(ROOT)).await
}

// Bound phases separately so timeout never skips resume or cleanup.
async fn within<T>(seconds: u64, work: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(Duration::from_secs(seconds), work)
        .await
        .unwrap_or(Err("postgres_preflight_phase_timeout"))
}

async fn verify(request: Request, plan: catalogue::Plan, root: &Path) -> Result<serde_json::Value> {
    workers::stopped(request.no_edge).await?;
    let source = Source::inspect().await?;
    let data = source.path("/var/lib/postgresql/data")?;
    let config = source.path("/etc/postgresql-custom")?;
    filesystem::check(root, &request.backup, data, config)?;
    let dir = workspace(root)?;
    let args = candidate::prepare(request.settings, &request.image, dir.path())?;
    let baseline = within(150, async {
        let databases = names(&source.id, &plan).await?;
        fingerprints(&source.id, &databases, &plan).await
    })
    .await?;
    workers::stopped(request.no_edge).await?;
    if Source::inspect().await?.id != source.id {
        return Err(SOURCE);
    }
    let copied = within(300, clone_stopped(&source.id, data, config, dir.path())).await;
    if within(90, resume(&source.id)).await.is_err() {
        within(90, resume(&source.id)).await?;
    }
    copied?;
    let name = format!("luminovia-pg-preflight-{:032x}", rand::random::<u128>());
    let result = within(210, rehearse(&name, args, &plan, &baseline)).await;
    if let Err(error) = cleanup(&name).await {
        // Never unlink files that might still be mounted by a container.
        let _ = dir.keep();
        return Err(error);
    }
    dir.close().map_err(|_| PRIVATE)?;
    result?;
    Ok(catalogue::witness(&request.image, &baseline))
}

pub(crate) fn check_plan(tree: &Path) -> Result<()> {
    catalogue::load(tree)?;
    println!("postgres-preflight-v1");
    Ok(())
}

pub(crate) async fn execute() -> Result<()> {
    if !rustix::process::geteuid().is_root() {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    let max = 1024 * 1024;
    if io::stdin()
        .lock()
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?
        > max as usize
    {
        return Err(INVALID);
    }
    let request = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    drop(bytes);
    let result = probe(request).await?;
    serde_json::to_writer(io::stdout().lock(), &result).map_err(|_| INVALID)
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{STATE, State};
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;
    #[tokio::test]
    async fn private_clone_order_failure_paths_and_verified_cleanup() {
        for fault in [
            "",
            "orphan",
            "copy",
            "create",
            "owner",
            "inventory",
            "data",
            "collation",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            for path in [
                "www",
                "private/update-backups/fresh",
                "data/postgres",
                "config",
            ] {
                fs::create_dir_all(root.join(path)).unwrap();
            }
            fs::write(root.join("www/maintenance.enabled"), b"1").unwrap();
            fs::write(root.join("data/postgres/PG_VERSION"), b"17").unwrap();
            let backup = root.join("private/update-backups/fresh");
            fs::set_permissions(&backup, fs::Permissions::from_mode(0o700)).unwrap();
            crate::maintenance::host_files::save(
                &backup.join("manifest.json"),
                &json!({"status":"complete","createdAt":jiff::Timestamp::now().to_string()}),
            )
            .unwrap();
            let image = format!("supabase/postgres:17.12.0.000@sha256:{}", "a".repeat(64));
            let settings=serde_json::from_value(json!({"image":image,"command":["postgres"],"environment":{"POSTGRES_PASSWORD":"fixture-password"}})).unwrap();
            let request = Request {
                tree: root.into(),
                backup,
                image,
                no_edge: true,
                settings,
            };
            let plan = catalogue::Plan {
                version: "version".into(),
                databases: "databases".into(),
                collations: "collations".into(),
                database_collations: "database_collations".into(),
                fingerprint: "fingerprint".into(),
            };
            let state = RefCell::new(State {
                root: root.into(),
                fault,
                log: vec![],
                stopped: false,
                candidate: String::new(),
            });
            STATE
                .scope(state, async {
                    let result = verify(request, plan, root).await;
                    assert_eq!(result.is_ok(), fault.is_empty(), "{fault} {result:?}");
                    STATE.with(|slot| {
                        let s = slot.borrow();
                        assert!(!s.stopped);
                        assert_eq!(
                            s.log.iter().any(|v| v == "stop"),
                            fault != "orphan",
                            "{fault} {result:?}"
                        );
                        assert_eq!(
                            s.log.iter().any(|v| v == "create"),
                            !matches!(fault, "orphan" | "copy")
                        );
                        assert_eq!(
                            s.log.iter().any(|v| v == "rm"),
                            !matches!(fault, "orphan" | "copy" | "owner")
                        );
                    });
                })
                .await;
        }
    }
}
