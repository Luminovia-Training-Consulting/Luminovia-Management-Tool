//! Caddy / gateway writer fencing & unfencing, gateway state verification,
//! and edge group / Compose handoff verification for the host updater.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{Read, Write},
    net::Ipv4Addr,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};

pub(crate) type GatewayResult<T> = Result<T, &'static str>;

pub(crate) const WRITERS: [&str; 6] =
    ["auth", "rest", "realtime", "storage", "api-gw", "functions"];
pub(crate) const REMOVAL_AUTH_SERVICE: &str = "removal-auth";
#[allow(dead_code)]
pub(crate) const REMOVAL_UNIT: &str = "luminovia-worker@removal.service";
pub(crate) const MAX_GATEWAY_FILE_BYTES: usize = 512 * 1024;
pub(crate) const MAX_EDGE_PLAN_BYTES: usize = 32_768;
pub(crate) const MAX_RELEASE_PATH: usize = 250;
pub(crate) const MAINTENANCE_MARKER_NAME: &str = "maintenance.enabled";
pub(crate) const MAINTENANCE_UPDATE_BODY: &str = "Development update in progress.\n";
pub(crate) const MAINTENANCE_RECOVERY_BODY: &str = "Operator recovery required.\n";

pub(crate) const NATIVE_ONLY_WEB_FLAGS: [&str; 9] = [
    "NATIVE_ONLY",
    "FINANCE",
    "PRICING",
    "CHAT",
    "XAPI",
    "MAIL",
    "DELETION",
    "PLANS",
    "CALENDAR",
];

#[allow(dead_code)]
pub(crate) const NATIVE_ONLY_INGRESS_FLAGS: [&str; 15] = [
    "PORTAL_RUST_NO_EDGE",
    "PORTAL_RUST_WEBSITE_INGRESS",
    "PORTAL_RUST_PORTAL_INGRESS",
    "PORTAL_RUST_LOGIN_INGRESS",
    "PORTAL_RUST_INVITE_INGRESS",
    "PORTAL_RUST_ACCOUNT_INVITES_INGRESS",
    "PORTAL_RUST_ACCOUNT_CREATE_INGRESS",
    "PORTAL_RUST_DELETIONS_INGRESS",
    "PORTAL_RUST_INTEGRATION_INGRESS",
    "PORTAL_RUST_LTI_INGRESS",
    "PORTAL_RUST_LTI_FULL_INGRESS",
    "PORTAL_RUST_DOCUMENTS_INGRESS",
    "PORTAL_RUST_UPLOADS_INGRESS",
    "PORTAL_RUST_BRANDING_INGRESS",
    "PORTAL_RUST_MAIL_ADMIN_INGRESS",
];

/// SHA-256 of sorted ASCII paths, LF-separated without a trailing newline.
/// Binds sandbox output to the controller's reviewed handoffs before use.
pub(crate) const EDGE_GROUP_DIGESTS: [(&str, &str); 13] = [
    (
        "all_edge_handlers_native",
        "62b6f72b36af4d7fc1173c8c56d1dc1a05b239df5470c041a198893ef1706b9a",
    ),
    (
        "branding",
        "abfde9427edf364db0e5b14ae44d3cd855ff4ea5717fe57e8be198bc12348e57",
    ),
    (
        "direct_accounts",
        "d56398fa3d7c43cc989c56609ce56eb938d34a0707a1fe34538a95790425fb3b",
    ),
    (
        "documents",
        "ac1a23301b20aecdc2c71aee8e9b23d2c8ada6190cfb607b52e1f75334a06554",
    ),
    (
        "integration",
        "6c0c11c6b7db0ade3e287a4520a9e26da1101b7deab001d4abff95c0a9cdb4bd",
    ),
    (
        "invite",
        "1a3b74e6cb6270aaa10d9fefb2d6d0bccf7689ac09c528fa4a6684663c7f38a7",
    ),
    (
        "login",
        "7d0d2ac1e4b529a0a49ae479bc05365796e9438d42aae4a5f3896a1f8b7d6c8d",
    ),
    (
        "lti",
        "2fd6aac6f417d94a12b79a255e014bd1a88593aea3876dbed09c344f458d6cf7",
    ),
    (
        "lti_full",
        "bba9fe5334bb671e3cffb9fb64b6737bdb825f154ced758f7ccf85ee27052bf8",
    ),
    (
        "mail_admin",
        "f5db10fe9457ea057170b719c9a45b01b0355989683d492802a0c1392b53015d",
    ),
    (
        "no_edge",
        "ca5f423335ffc4e1a5ea0c3d34e476edea2a898bd1646b5ac90ac7fa8b59cc5f",
    ),
    (
        "portal",
        "3f9e4a9f22b585d6b474b4ad1e43ed204e84841927a758be81d7789f59732ae2",
    ),
    (
        "website",
        "d30eefafb50c3dcc80c98887d20be46b75eb05589493cca76447fbc09a26f950",
    ),
];

pub(crate) const PDF_NOTICES_PREFIX: &str = "deploy/hostinger/licenses/DejaVu/";
pub(crate) const PDF_LICENSE_HASH: &str =
    "7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93";

pub(crate) const LEGACY_PDF_ASSETS: [&str; 3] = [
    "supabase/functions/course-documents/assets/DejaVuSans.ttf",
    "supabase/functions/course-documents/assets/LICENSE-DejaVu.txt",
    "supabase/functions/course-documents/assets/README.md",
];

pub(crate) const LEGACY_DELIVERY_FILES: [&str; 10] = [
    "deploy/hostinger/company-course-webhook/worker.mjs",
    "deploy/hostinger/notification-mail/luminovia-notification-mail.service",
    "deploy/hostinger/notification-mail/luminovia-notification-mail.timer",
    "deploy/hostinger/notification-mail/worker.env.example",
    "deploy/hostinger/notification-mail/worker.py",
    "deploy/hostinger/notification-push/luminovia-notification-push.service",
    "deploy/hostinger/notification-push/luminovia-notification-push.timer",
    "deploy/hostinger/notification-push/provenance.json",
    "deploy/hostinger/notification-push/worker.env.example",
    "deploy/hostinger/notification-push/worker.mjs",
];

pub(crate) const LEGACY_RELAY_INPUTS: [&str; 2] = [
    "scripts/mail-relay.py",
    "deploy/hostinger/selfhost/migrate-mail-relay-env.mjs",
];

const NATIVE_EDGE_FAMILIES: [&str; 6] = [
    "entry",
    "files",
    "identity",
    "integration",
    "launch",
    "platform",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FenceReason {
    UpdateInProgress,
    OperatorRecoveryRequired,
}

impl FenceReason {
    fn body(self) -> &'static str {
        match self {
            Self::UpdateInProgress => MAINTENANCE_UPDATE_BODY,
            Self::OperatorRecoveryRequired => MAINTENANCE_RECOVERY_BODY,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FenceState {
    Unfenced,
    FencedUpdate,
    FencedRecovery,
    FencedOther,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComposeKind {
    Backend,
    Web,
}

#[allow(dead_code)]
pub(crate) trait GatewayCommandRunner {
    fn run(&mut self, program: &str, args: &[&str]) -> GatewayResult<Vec<u8>>;
}

#[allow(dead_code)]
pub(crate) struct StdGatewayCommandRunner;

impl GatewayCommandRunner for StdGatewayCommandRunner {
    fn run(&mut self, program: &str, args: &[&str]) -> GatewayResult<Vec<u8>> {
        let output = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|_| command_error(program))?;
        if !output.status.success() {
            return Err(command_error(program));
        }
        Ok(output.stdout)
    }
}

fn command_error(program: &str) -> &'static str {
    let name = Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program);
    match name {
        "docker" => "subprocess_docker_failed",
        "systemctl" => "subprocess_systemctl_failed",
        _ => "subprocess_command_failed",
    }
}

/// Return the path to Caddy's maintenance fence marker under `www_dir`.
pub(crate) fn maintenance_marker_path(www_dir: &Path) -> PathBuf {
    www_dir.join(MAINTENANCE_MARKER_NAME)
}

fn ensure_safe_www_dir(www_dir: &Path) -> GatewayResult<()> {
    match fs::symlink_metadata(www_dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err("unsafe_maintenance_directory");
            }
            #[cfg(unix)]
            {
                let _ = fs::set_permissions(www_dir, fs::Permissions::from_mode(0o755));
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                let mut builder = fs::DirBuilder::new();
                builder.recursive(true).mode(0o755);
                builder
                    .create(www_dir)
                    .map_err(|_| "unsafe_maintenance_directory")?;
            }
            #[cfg(not(unix))]
            {
                fs::create_dir_all(www_dir).map_err(|_| "unsafe_maintenance_directory")?;
            }
            Ok(())
        }
        Err(_) => Err("unsafe_maintenance_directory"),
    }
}

/// Fence public Caddy traffic by writing `www/maintenance.enabled` safely
/// without following symlinks.
pub(crate) fn fence_gateway(www_dir: &Path, reason: FenceReason) -> GatewayResult<()> {
    ensure_safe_www_dir(www_dir)?;
    let marker = maintenance_marker_path(www_dir);
    if let Ok(meta) = fs::symlink_metadata(&marker)
        && (meta.file_type().is_symlink() || !meta.is_file())
    {
        return Err("unsafe_maintenance_marker");
    }

    let tmp_name = format!(".maintenance.enabled.{:016x}.tmp", rand::random::<u64>());
    let tmp_path = www_dir.join(tmp_name);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o644)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = opts
        .open(&tmp_path)
        .map_err(|_| "unsafe_maintenance_marker")?;
    let write_res = (|| -> std::io::Result<()> {
        file.write_all(reason.body().as_bytes())?;
        file.flush()?;
        #[cfg(unix)]
        {
            file.set_permissions(fs::Permissions::from_mode(0o644))?;
        }
        file.sync_all()?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err("unsafe_maintenance_marker");
    }
    if fs::rename(&tmp_path, &marker).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err("unsafe_maintenance_marker");
    }
    #[cfg(unix)]
    if let Ok(dir) = File::open(www_dir) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Remove the Caddy maintenance fence marker if present (`missing_ok`).
pub(crate) fn unfence_gateway(www_dir: &Path) -> GatewayResult<()> {
    let marker = maintenance_marker_path(www_dir);
    match fs::symlink_metadata(&marker) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err("unsafe_maintenance_marker");
            }
            fs::remove_file(&marker).map_err(|_| "unsafe_maintenance_marker")?;
            #[cfg(unix)]
            if let Ok(dir) = File::open(www_dir) {
                let _ = dir.sync_all();
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("unsafe_maintenance_marker"),
    }
}

/// Inspect the current Caddy maintenance fence state without following symlinks.
pub(crate) fn gateway_fence_state(www_dir: &Path) -> GatewayResult<FenceState> {
    let marker = maintenance_marker_path(www_dir);
    let meta = match fs::symlink_metadata(&marker) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(FenceState::Unfenced),
        Err(_) => return Err("unsafe_maintenance_marker"),
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 4096 {
        return Err("unsafe_maintenance_marker");
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = opts
        .open(&marker)
        .map_err(|_| "unsafe_maintenance_marker")?;
    let mut raw = String::new();
    file.take(4097)
        .read_to_string(&mut raw)
        .map_err(|_| "unsafe_maintenance_marker")?;
    if raw == MAINTENANCE_UPDATE_BODY {
        Ok(FenceState::FencedUpdate)
    } else if raw == MAINTENANCE_RECOVERY_BODY {
        Ok(FenceState::FencedRecovery)
    } else {
        Ok(FenceState::FencedOther)
    }
}

/// Return the managed backend writer service names for the current Edge profile.
pub(crate) fn active_writers(no_edge: bool) -> Vec<&'static str> {
    WRITERS
        .iter()
        .copied()
        .filter(|service| !no_edge || *service != "functions")
        .collect()
}

/// Detect the optional `mail-relay` service in `deploy/hostinger/selfhost/compose.yml`.
pub(crate) fn mail_relay_services(tree: &Path) -> GatewayResult<Vec<&'static str>> {
    let path = tree.join("deploy/hostinger/selfhost/compose.yml");
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("invalid_native_compose"),
    };
    if meta.file_type().is_symlink()
        || !meta.is_file()
        || meta.len() > MAX_GATEWAY_FILE_BYTES as u64
    {
        return Err("invalid_native_compose");
    }
    let text = fs::read_to_string(&path).map_err(|_| "invalid_native_compose")?;
    let has_relay = text.lines().any(|line| {
        line.strip_prefix("  mail-relay:")
            .is_some_and(|rest| rest.trim().is_empty())
    });
    Ok(if has_relay {
        vec!["mail-relay"]
    } else {
        Vec::new()
    })
}

pub(crate) fn build_stop_writers_args(writers: &[&str], previous_relay: &[&str]) -> Vec<String> {
    let mut args = vec!["stop".to_owned()];
    args.extend(writers.iter().map(|s| (*s).to_owned()));
    args.extend(previous_relay.iter().map(|s| (*s).to_owned()));
    args
}

pub(crate) fn build_start_writers_args(writers: &[&str], relay: &[&str]) -> Vec<String> {
    let mut args = vec![
        "up".to_owned(),
        "-d".to_owned(),
        "--wait".to_owned(),
        "--force-recreate".to_owned(),
        "--no-deps".to_owned(),
    ];
    args.extend(relay.iter().map(|s| (*s).to_owned()));
    args.extend(writers.iter().map(|s| (*s).to_owned()));
    args
}

pub(crate) fn build_activate_web_args(recreate: bool) -> Vec<String> {
    let mut args = vec![
        "up".to_owned(),
        "-d".to_owned(),
        "--remove-orphans".to_owned(),
        "--wait".to_owned(),
    ];
    if recreate {
        args.push("--force-recreate".to_owned());
        args.push("--no-deps".to_owned());
    }
    args.push("web".to_owned());
    args
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ComposeConfigProfile {
    pub(crate) no_edge: bool,
    pub(crate) all_edge_handlers_native: bool,
    pub(crate) accounts: bool,
    pub(crate) mail_admin: bool,
}

#[allow(dead_code)]
pub(crate) fn build_compose_command_args(
    kind: ComposeKind,
    tree: &Path,
    private_dir: &Path,
    env_map: &BTreeMap<String, String>,
    edge_free: bool,
    base_database: bool,
    profile: &ComposeConfigProfile,
    arguments: &[&str],
) -> GatewayResult<Vec<String>> {
    let directory = match kind {
        ComposeKind::Backend => tree.join("deploy/hostinger/selfhost"),
        ComposeKind::Web => tree.join("deploy/hostinger"),
    };
    let env_file = match kind {
        ComposeKind::Backend => private_dir.join("selfhost.env"),
        ComposeKind::Web => private_dir.join("web.env"),
    };
    let mut args = vec![
        "compose".to_owned(),
        "--project-directory".to_owned(),
        directory.to_string_lossy().into_owned(),
        "--env-file".to_owned(),
        env_file.to_string_lossy().into_owned(),
        "-f".to_owned(),
        directory.join("compose.yml").to_string_lossy().into_owned(),
    ];

    if kind == ComposeKind::Backend && !env_map.is_empty() {
        let finance = tree.join("deploy/hostinger/finance");
        if edge_free && !(profile.no_edge && profile.all_edge_handlers_native) {
            return Err("native_compose_handoff_required");
        }
        let runtime_enabled = env_map.get("PORTAL_RUST_RUNTIME").map(String::as_str) == Some("1");
        let any_edge_worker = env_map.get("PORTAL_RUST_EDGE_USERS").map(String::as_str)
            == Some("1")
            || NATIVE_EDGE_FAMILIES.iter().any(|family| {
                let key = format!("PORTAL_RUST_{}_WORKER", family.to_ascii_uppercase());
                env_map.get(&key).map(String::as_str) == Some("1")
            });
        if !edge_free && runtime_enabled && any_edge_worker {
            args.push("-f".to_owned());
            args.push(
                finance
                    .join("native-compose.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        if profile.accounts {
            args.push("-f".to_owned());
            args.push(
                finance
                    .join("native-removal-auth.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        if env_map.get("PORTAL_RUST_MAIL_WORKER").map(String::as_str) == Some("1") {
            args.push("-f".to_owned());
            args.push(
                finance
                    .join("native-mail.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
            if profile.mail_admin {
                args.push("-f".to_owned());
                args.push(
                    finance
                        .join("native-mail-admin.yml")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        if profile.no_edge {
            args.push("-f".to_owned());
            args.push(
                directory
                    .join("compose.native.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
            if !edge_free && arguments.first().copied() == Some("config") {
                args.push("--profile".to_owned());
                args.push("deno".to_owned());
            }
        }
        if env_map.get("PORTAL_RUST_DB_SOCKET").map(String::as_str) == Some("1") && !base_database {
            args.push("-f".to_owned());
            args.push(
                finance
                    .join("native-database.yml")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }

    args.extend(arguments.iter().map(|s| (*s).to_owned()));
    Ok(args)
}

#[allow(dead_code)]
pub(crate) fn fence_and_stop_writers(
    runner: &mut impl GatewayCommandRunner,
    www_dir: &Path,
    tree: &Path,
    private_dir: &Path,
    env_map: &BTreeMap<String, String>,
    edge_free: bool,
    profile: &ComposeConfigProfile,
) -> GatewayResult<()> {
    fence_gateway(www_dir, FenceReason::UpdateInProgress)?;
    if profile.accounts {
        let detach = build_compose_command_args(
            ComposeKind::Backend,
            tree,
            private_dir,
            env_map,
            edge_free,
            false,
            profile,
            &["rm", "--force", "--stop", REMOVAL_AUTH_SERVICE],
        )?;
        let refs: Vec<&str> = detach.iter().map(String::as_str).collect();
        runner.run("docker", &refs)?;
    }
    let writers = active_writers(profile.no_edge);
    let relay = mail_relay_services(tree)?;
    let stop_args = build_stop_writers_args(&writers, &relay);
    let stop_refs: Vec<&str> = stop_args.iter().map(String::as_str).collect();
    let compose_stop = build_compose_command_args(
        ComposeKind::Backend,
        tree,
        private_dir,
        env_map,
        edge_free,
        false,
        profile,
        &stop_refs,
    )?;
    let refs: Vec<&str> = compose_stop.iter().map(String::as_str).collect();
    runner.run("docker", &refs)?;
    Ok(())
}

#[allow(dead_code)]
pub(crate) fn start_writers_and_unfence(
    runner: &mut impl GatewayCommandRunner,
    www_dir: &Path,
    tree: &Path,
    private_dir: &Path,
    env_map: &BTreeMap<String, String>,
    edge_free: bool,
    profile: &ComposeConfigProfile,
    recreate_web: bool,
    candidate_health_ok: bool,
) -> GatewayResult<()> {
    let writers = active_writers(profile.no_edge);
    let relay = mail_relay_services(tree)?;
    let start_args = build_start_writers_args(&writers, &relay);
    let start_refs: Vec<&str> = start_args.iter().map(String::as_str).collect();
    let compose_start = build_compose_command_args(
        ComposeKind::Backend,
        tree,
        private_dir,
        env_map,
        edge_free,
        false,
        profile,
        &start_refs,
    )?;
    let refs: Vec<&str> = compose_start.iter().map(String::as_str).collect();
    runner.run("docker", &refs)?;

    if profile.accounts {
        let up_bridge = build_compose_command_args(
            ComposeKind::Backend,
            tree,
            private_dir,
            env_map,
            edge_free,
            false,
            profile,
            &[
                "up",
                "-d",
                "--wait",
                "--force-recreate",
                "--no-deps",
                REMOVAL_AUTH_SERVICE,
            ],
        )?;
        let bridge_refs: Vec<&str> = up_bridge.iter().map(String::as_str).collect();
        runner.run("docker", &bridge_refs)?;
    }

    let web_args = build_activate_web_args(recreate_web);
    let web_refs: Vec<&str> = web_args.iter().map(String::as_str).collect();
    let compose_web = build_compose_command_args(
        ComposeKind::Web,
        tree,
        private_dir,
        env_map,
        edge_free,
        false,
        profile,
        &web_refs,
    )?;
    let web_cmd_refs: Vec<&str> = compose_web.iter().map(String::as_str).collect();
    runner.run("docker", &web_cmd_refs)?;

    if !candidate_health_ok {
        return Err("private_health_required_before_unfence");
    }
    unfence_gateway(www_dir)
}

#[derive(Debug, Clone, Default)]
pub(crate) struct NativeGatewayProfile {
    pub(crate) no_edge: bool,
    pub(crate) storage_only: bool,
    pub(crate) mail_admin: bool,
    pub(crate) portal: bool,
    pub(crate) integration: bool,
    pub(crate) uploads: bool,
    pub(crate) documents: bool,
    pub(crate) branding: bool,
    pub(crate) lti_full: bool,
    pub(crate) lti: bool,
    pub(crate) login: bool,
    pub(crate) invite: bool,
    pub(crate) account_invites: bool,
    pub(crate) account_create: bool,
    pub(crate) deletions: bool,
    pub(crate) website: bool,
    pub(crate) accounts: bool,
    pub(crate) removal_unit_active: bool,
    pub(crate) mail_gid: Option<u32>,
    pub(crate) lti_platform_service_url: Option<String>,
    pub(crate) expected_env: BTreeMap<String, BTreeMap<String, String>>,
    pub(crate) expected_removal_auth_env: BTreeMap<String, String>,
    pub(crate) removal_gid: Option<u32>,
}

impl NativeGatewayProfile {
    pub(crate) fn direct_accounts(&self) -> bool {
        self.storage_only
            && self.portal
            && self.invite
            && self.account_invites
            && self.account_create
            && self.deletions
            && self.accounts
    }

    pub(crate) fn all_edge_handlers_native(&self) -> bool {
        self.direct_accounts()
            && self.integration
            && self.website
            && self.documents
            && self.uploads
            && self.branding
            && self.lti_full
            && self.login
            && self.mail_admin
    }
}

fn require_native(ok: bool) -> GatewayResult<()> {
    if ok {
        Ok(())
    } else {
        Err("native_only_configuration_mismatch")
    }
}

/// Verify that the release `Caddyfile` retains all required native ingress
/// gates, sockets, and headers for `profile`.
pub(crate) fn verify_caddyfile_directives(
    caddy: &str,
    profile: &NativeGatewayProfile,
) -> GatewayResult<()> {
    if caddy.is_empty() || caddy.len() > MAX_GATEWAY_FILE_BYTES {
        return Err("invalid_native_gateway");
    }
    if profile.no_edge {
        require_native(
            caddy.contains("{$PORTAL_RUST_NO_EDGE:0}")
                && caddy.contains("respond @noEdgeFunctions 404"),
        )?;
    }
    if profile.mail_admin {
        require_native(
            caddy.contains("{$PORTAL_RUST_MAIL_ADMIN_INGRESS:0}")
                && caddy
                    .contains("reverse_proxy @nativeMailAdmin unix//srv/.platform-finance.sock"),
        )?;
    }
    if profile.portal {
        require_native(
            caddy.contains("{$PORTAL_RUST_PORTAL_INGRESS:0}")
                && caddy.contains("reverse_proxy @nativePortal unix//srv/.platform-finance.sock"),
        )?;
    }
    if profile.integration {
        require_native(
            caddy.contains("{$PORTAL_RUST_INTEGRATION_INGRESS:0}")
                && caddy.contains("unix//srv/.company-integration.sock"),
        )?;
    }
    if profile.uploads {
        require_native(
            caddy.contains("{$PORTAL_RUST_UPLOADS_INGRESS:0}")
                && caddy.contains("reverse_proxy @nativeUploads unix//srv/.documents.sock"),
        )?;
    }
    if profile.documents {
        require_native(
            caddy.contains("{$PORTAL_RUST_DOCUMENTS_INGRESS:0}")
                && caddy.contains("unix//srv/.documents.sock"),
        )?;
    }
    if profile.branding {
        require_native(
            caddy.contains("{$PORTAL_RUST_BRANDING_INGRESS:0}")
                && caddy.contains("unix//srv/.branding.sock"),
        )?;
    }
    if profile.lti_full {
        require_native(
            caddy.contains("{$PORTAL_RUST_LTI_FULL_INGRESS:0}")
                && caddy.contains("reverse_proxy @nativeLtiFull unix//srv/.learning-lti.sock"),
        )?;
    }
    if profile.lti {
        require_native(
            caddy.contains("{$PORTAL_RUST_LTI_INGRESS:0}")
                && caddy.contains("unix//srv/.learning-lti.sock"),
        )?;
    }
    if profile.login {
        require_native(
            caddy.contains("{$PORTAL_RUST_LOGIN_INGRESS:0}")
                && caddy.contains("unix//srv/.human-login.sock"),
        )?;
    }
    if profile.invite {
        require_native(
            caddy.contains("{$PORTAL_RUST_INVITE_INGRESS:0}")
                && caddy.contains("unix//srv/.invite-lecturer.sock"),
        )?;
    }
    if profile.account_invites {
        require_native(
            caddy.contains("{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}")
                && caddy.contains("accounts/v1/invitations")
                && caddy.contains("company-participant-invitations")
                && caddy.contains("unix//srv/.invite-lecturer.sock"),
        )?;
    }
    if profile.account_create {
        require_native(
            caddy.contains("{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}")
                && caddy.contains("accounts/v1/users")
                && caddy.contains("unix//srv/.invite-lecturer.sock"),
        )?;
    }
    if profile.deletions {
        require_native(
            caddy.contains("{$PORTAL_RUST_DELETIONS_INGRESS:0}")
                && caddy.contains("unix//srv/.deletions.sock"),
        )?;
    }
    if profile.website {
        require_native(
            caddy.contains("{$PORTAL_RUST_WEBSITE_INGRESS:0}")
                && caddy.contains("unix//srv/.website-enquiry.sock"),
        )?;
    }
    if profile.storage_only {
        require_native(
            caddy.contains("{$PORTAL_RUST_STORAGE_ONLY:0}")
                && caddy.contains("respond @storageMutation 405"),
        )?;
    }
    for flag in NATIVE_ONLY_WEB_FLAGS {
        let needle = format!("{{$PORTAL_RUST_{flag}:0}}");
        require_native(caddy.contains(&needle))?;
    }
    require_native(
        caddy.contains("header X-Luminovia-Editor course-v1")
            && caddy.contains("header X-Luminovia-Exchange internal-eur-v1"),
    )?;
    Ok(())
}

/// Extract and validate the private IPv4 address for `luminovia-supabase-api-gw-1`
/// on the `luminovia-portal-backend` network.
pub(crate) fn verify_private_gateway_address(networks_json: &str) -> GatewayResult<String> {
    let parsed: Value =
        serde_json::from_str(networks_json).map_err(|_| "unsafe_private_gateway_address")?;
    let address = parsed
        .get("luminovia-portal-backend")
        .and_then(|net| net.get("IPAddress"))
        .and_then(Value::as_str)
        .ok_or("unsafe_private_gateway_address")?;
    let ip: Ipv4Addr = address
        .parse()
        .map_err(|_| "unsafe_private_gateway_address")?;
    if !ip.is_private() {
        return Err("unsafe_private_gateway_address");
    }
    Ok(format!("http://{ip}:8000"))
}

pub(crate) fn verify_storage_routes_verdict(verdict: &[u8]) -> GatewayResult<()> {
    if verdict.trim_ascii() != b"native-ingress-v1" {
        return Err("native_gateway_route_mismatch");
    }
    Ok(())
}

pub(crate) fn verify_native_clusters_output(
    rendered: &[u8],
    expected_cds_native: &[u8],
) -> GatewayResult<()> {
    if rendered.is_empty() || rendered != expected_cds_native {
        return Err("native_cluster_mismatch");
    }
    Ok(())
}

pub(crate) fn verify_native_compose_verdict(
    compose_yml: &str,
    verdict: &[u8],
    native_compose: bool,
    compose_native_sha256: &str,
    mail_admin_sha256: &str,
) -> GatewayResult<()> {
    if compose_yml.len() > MAX_GATEWAY_FILE_BYTES {
        return Err("invalid_native_compose");
    }
    if native_compose {
        let expected = format!("native-compose-v1 {compose_native_sha256} {mail_admin_sha256}");
        if verdict.trim_ascii() != expected.as_bytes() {
            return Err("native_compose_mismatch");
        }
    } else if verdict.trim_ascii() != b"native-relay-v1" {
        return Err("native_relay_mismatch");
    }
    Ok(())
}

pub(crate) fn allowed_release_path(name: &str) -> bool {
    if name.is_empty()
        || name.len() > MAX_RELEASE_PATH
        || name.encode_utf16().count() > MAX_RELEASE_PATH
        || name.contains('\\')
        || name.contains('\0')
    {
        return false;
    }
    if name.starts_with('/') || name.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return false;
    }
    if name.split('/').any(|part| {
        matches!(part, "private" | ".local" | ".git" | "node_modules")
            || (part.starts_with(".env") && part != ".env.example")
    }) {
        return false;
    }
    if name.starts_with("site/") {
        return !name.split('/').any(|part| part.starts_with(".env"));
    }
    name == "scripts/mail-relay.py"
        || name.starts_with("supabase/functions/")
        || name.starts_with("supabase/migrations/")
        || name.starts_with("deploy/hostinger/")
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn edge_group_digest(name: &str) -> Option<&'static str> {
    EDGE_GROUP_DIGESTS
        .iter()
        .find_map(|&(group, digest)| (group == name).then_some(digest))
}

/// Validate the `--edge-retirement` JSON payload from `luminovia-maintenance`
/// against the controller's pinned `EDGE_GROUP_DIGESTS` and delivery path sets.
pub(crate) fn verify_edge_retirement_response(
    response_bytes: &[u8],
    requested_flags: &[&str],
    delivery_groups: &BTreeMap<String, Vec<String>>,
) -> GatewayResult<BTreeSet<String>> {
    if response_bytes.len() > MAX_EDGE_PLAN_BYTES {
        return Err("invalid_native_edge_plan");
    }
    let parsed: BTreeMap<String, Vec<String>> =
        serde_json::from_slice(response_bytes).map_err(|_| "invalid_native_edge_plan")?;
    let expected_keys: BTreeSet<String> = requested_flags.iter().map(|s| (*s).to_owned()).collect();
    let actual_keys: BTreeSet<String> = parsed.keys().cloned().collect();
    if actual_keys != expected_keys {
        return Err("invalid_native_edge_plan");
    }
    let canonical = serde_json::to_vec(&parsed).map_err(|_| "invalid_native_edge_plan")?;
    if canonical != response_bytes {
        return Err("invalid_native_edge_plan");
    }
    let mut modules = BTreeSet::new();
    for (name, paths) in parsed {
        if paths
            .iter()
            .any(|p| !p.is_ascii() || p.contains('\n') || !allowed_release_path(p))
        {
            return Err("invalid_native_edge_group");
        }
        let sorted_unique: Vec<String> = paths
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if paths != sorted_unique {
            return Err("invalid_native_edge_group");
        }
        if let Some(expected_delivery) = delivery_groups.get(&name) {
            let mut sorted_expected = expected_delivery.clone();
            sorted_expected.sort();
            sorted_expected.dedup();
            if paths != sorted_expected {
                return Err("invalid_native_edge_group");
            }
        } else {
            let expected_digest = edge_group_digest(&name).ok_or("invalid_native_edge_group")?;
            let joined = paths.join("\n");
            if sha256_hex(joined.as_bytes()) != expected_digest {
                return Err("invalid_native_edge_group");
            }
        }
        modules.extend(paths);
    }
    Ok(modules)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NativeHandoffFlags {
    pub(crate) native_compose: bool,
    pub(crate) native_relay: bool,
    pub(crate) function_only: bool,
    pub(crate) delivery_only: bool,
    pub(crate) delivery_plan: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct NativeHandoffContext {
    pub(crate) state_compose_owner: Option<String>,
    pub(crate) state_relay_owner: Option<String>,
    pub(crate) state_function_owner: Option<String>,
    pub(crate) no_edge: bool,
    pub(crate) all_edge_handlers_native: bool,
    pub(crate) storage_only: bool,
    pub(crate) deliveries: BTreeSet<String>,
    pub(crate) workers: BTreeSet<String>,
}

/// Parse `deploy/hostinger/rust/build.json` (`native_compose_tree`).
pub(crate) fn verify_native_compose_tree(tree: &Path) -> GatewayResult<bool> {
    let path = tree.join("deploy/hostinger/rust/build.json");
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("invalid_native_compose_identity"),
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 16_384 {
        return Err("invalid_native_compose_identity");
    }
    let bytes = fs::read(&path).map_err(|_| "invalid_native_compose_identity")?;
    verify_native_compose_build_json(&bytes)
}

pub(crate) fn verify_native_compose_build_json(bytes: &[u8]) -> GatewayResult<bool> {
    if bytes.len() > 16_384 {
        return Err("invalid_native_compose_identity");
    }
    let build: Value =
        serde_json::from_slice(bytes).map_err(|_| "invalid_native_compose_identity")?;
    let obj = build.as_object().ok_or("invalid_native_compose_identity")?;
    let schema = obj
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .ok_or("invalid_native_compose_identity")?;
    if (1..=4).contains(&schema) && !obj.contains_key("composeOwner") {
        return Ok(false);
    }
    if schema != 5 || obj.get("composeOwner").and_then(Value::as_str) != Some("native-compose-v1") {
        return Err("invalid_native_compose_identity");
    }
    Ok(true)
}

/// Verify schema version, compose/relay/function/delivery ownership handoffs,
/// and retired file exclusions for a native release `build.json`.
pub(crate) fn verify_native_handoff_profile(
    build: &Value,
    incoming_paths: &BTreeSet<String>,
    runtime_image_services: &BTreeSet<String>,
    notices_files: &BTreeMap<String, (u64, String)>,
    ctx: &NativeHandoffContext,
) -> GatewayResult<NativeHandoffFlags> {
    let obj = build.as_object().ok_or("invalid_native_build")?;
    let schema = obj
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .ok_or("invalid_native_build")?;
    if !(1..=5).contains(&schema) {
        return Err("invalid_native_build");
    }
    let native_compose = schema == 5;
    if ctx.state_compose_owner.as_deref() == Some("native-compose-v1") && !native_compose {
        return Err("native_compose_downgrade");
    }
    let native_relay = native_compose || schema == 4;
    let no_edge = native_relay || schema == 3;
    if ctx.state_relay_owner.as_deref() == Some("native-relay-v1") && !native_relay {
        return Err("native_relay_handoff_required");
    }
    if !no_edge && ctx.state_function_owner.as_deref() == Some("native-functions-v1") {
        return Err("native_function_handoff_required");
    }
    let delivery_only = no_edge || schema == 2;
    let mut delivery_plan = false;
    if let Some(plan) = obj.get("retirementPlan") {
        if !delivery_only || plan.as_str() != Some("native-delivery-v1") {
            return Err("invalid_native_retirement_profile");
        }
        delivery_plan = true;
    }

    if native_compose {
        if obj.get("composeOwner").and_then(Value::as_str) != Some("native-compose-v1")
            || incoming_paths.contains("deploy/hostinger/finance/native-compose.yml")
            || runtime_image_services.contains("functions")
        {
            return Err("native_compose_required");
        }
    } else if obj.contains_key("composeOwner") {
        return Err("invalid_native_compose_profile");
    }

    if native_relay {
        if obj.get("relayOwner").and_then(Value::as_str) != Some("native-relay-v1")
            || LEGACY_RELAY_INPUTS
                .iter()
                .any(|p| incoming_paths.contains(*p))
        {
            return Err("native_relay_handoff_required");
        }
        if !notices_files.is_empty() {
            let license_ok = notices_files
                .get(&format!("{PDF_NOTICES_PREFIX}LICENSE-DejaVu.txt"))
                .is_some_and(|(_, sha)| sha == PDF_LICENSE_HASH);
            let readme_ok = notices_files
                .get(&format!("{PDF_NOTICES_PREFIX}README.md"))
                .is_some_and(|(size, _)| *size > 0);
            let has_supabase = incoming_paths.iter().any(|p| p.starts_with("supabase/"));
            if has_supabase || !license_ok || !readme_ok {
                return Err("invalid_native_pdf_notices");
            }
        } else if !LEGACY_PDF_ASSETS
            .iter()
            .all(|asset| incoming_paths.contains(*asset))
        {
            return Err("missing_native_pdf_notices");
        }
    } else if obj.contains_key("relayOwner") {
        return Err("invalid_native_relay_profile");
    }

    if no_edge {
        let has_legacy_edge_file = incoming_paths.iter().any(|name| {
            name.starts_with("deploy/hostinger/selfhost/runtime/")
                || name == "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc"
                || (name.starts_with("supabase/functions/")
                    && !name.ends_with(".md")
                    && !name.ends_with(".txt")
                    && !name.ends_with(".ttf"))
        });
        if !ctx.no_edge
            || !ctx.all_edge_handlers_native
            || obj.get("functionOwner").and_then(Value::as_str) != Some("native-functions-v1")
            || has_legacy_edge_file
        {
            return Err("native_function_handoff_required");
        }
    } else if obj.contains_key("functionOwner") {
        return Err("invalid_native_function_profile");
    }

    if delivery_only {
        let all_deliveries = ["notices", "webhook", "push"]
            .iter()
            .all(|d| ctx.deliveries.contains(*d));
        let has_workers = ctx.workers.contains("mail") && ctx.workers.contains("webhook");
        let has_legacy_delivery = LEGACY_DELIVERY_FILES
            .iter()
            .any(|p| incoming_paths.contains(*p));
        if obj.get("deliveryOwner").and_then(Value::as_str) != Some("native-delivery-v1")
            || !ctx.storage_only
            || !all_deliveries
            || !has_workers
            || has_legacy_delivery
        {
            return Err("native_delivery_handoff_required");
        }
    } else if obj.contains_key("deliveryOwner") {
        return Err("invalid_native_delivery_profile");
    }

    Ok(NativeHandoffFlags {
        native_compose,
        native_relay,
        function_only: no_edge,
        delivery_only,
        delivery_plan,
    })
}

fn json_str_or_empty(val: Option<&Value>) -> &str {
    val.and_then(Value::as_str).unwrap_or("")
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn canonical_path_match(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => normalize_lexical(left) == normalize_lexical(right),
    }
}

fn is_posix_subpath(child: &str, parent: &str) -> bool {
    if child == parent {
        return true;
    }
    let prefix = parent.trim_end_matches('/');
    child
        .strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    let a = normalize_lexical(a);
    let b = normalize_lexical(b);
    a.starts_with(&b) || b.starts_with(&a)
}

/// Verify rendered Compose configuration (`docker compose config --format json`)
/// against `NativeOnly.rendered` and `RemovalAccounts` / `removal_stack` rules.
pub(crate) fn verify_rendered_backend_compose(
    tree: &Path,
    configuration: &Value,
    profile: &NativeGatewayProfile,
    edge_free: bool,
) -> GatewayResult<()> {
    if edge_free {
        require_native(profile.no_edge && profile.all_edge_handlers_native())?;
    }
    let services = configuration
        .get("services")
        .and_then(Value::as_object)
        .ok_or("native_only_configuration_mismatch")?;

    if profile.no_edge {
        if edge_free {
            require_native(!services.contains_key("functions"))?;
            for (name, spec) in services {
                let lower_name = name.to_ascii_lowercase();
                require_native(!lower_name.contains("deno") && !lower_name.contains("edge"))?;
                let image = json_str_or_empty(spec.get("image")).to_ascii_lowercase();
                require_native(!image.contains("edge") && !image.contains("deno"))?;
                if let Some(volumes) = spec.get("volumes").and_then(Value::as_array) {
                    for mount in volumes {
                        let rendered = mount.to_string();
                        require_native(
                            !rendered.contains("/run/luminovia/edge")
                                && !rendered.contains("/etc/luminovia/edge-keys"),
                        )?;
                    }
                }
                if let Some(env) = spec.get("environment").and_then(Value::as_object) {
                    require_native(!env.keys().any(|key| {
                        let upper = key.to_ascii_uppercase();
                        upper.contains("EDGE") || upper.contains("DENO")
                    }))?;
                }
            }
            if profile.accounts {
                verify_removal_accounts_rendered(tree, services, profile)?;
            } else {
                verify_removal_accounts_disabled(services)?;
            }
            verify_removal_stack_compose(tree, services, profile)?;
        } else {
            let profiles = services
                .get("functions")
                .and_then(|s| s.get("profiles"))
                .and_then(Value::as_array);
            require_native(
                profiles.is_some_and(|list| list.len() == 1 && list[0].as_str() == Some("deno")),
            )?;
        }

        let expected_clusters = tree.join("deploy/hostinger/selfhost/envoy/cds.native.yaml");
        let envoy_mounts: Vec<&Value> = services
            .get("api-gw")
            .and_then(|s| s.get("volumes"))
            .and_then(Value::as_array)
            .map(|vols| {
                vols.iter()
                    .filter(|m| {
                        m.get("target").and_then(Value::as_str) == Some("/etc/envoy/cds.yaml")
                    })
                    .collect()
            })
            .unwrap_or_default();
        require_native(envoy_mounts.len() == 1)?;
        let mount = envoy_mounts[0];
        let source = mount
            .get("source")
            .and_then(Value::as_str)
            .ok_or("native_only_configuration_mismatch")?;
        require_native(
            mount.get("type").and_then(Value::as_str) == Some("bind")
                && mount.get("read_only").and_then(Value::as_bool) == Some(true)
                && canonical_path_match(Path::new(source), &expected_clusters),
        )?;
    }

    if profile.lti {
        if !edge_free {
            let functions_env = services
                .get("functions")
                .and_then(|s| s.get("environment"))
                .and_then(Value::as_object)
                .ok_or("native_only_configuration_mismatch")?;
            let issuer = functions_env
                .get("LTI_PLATFORM_ISSUER")
                .and_then(Value::as_str)
                .unwrap_or("");
            let jwk = functions_env
                .get("LTI_PLATFORM_RSA_PRIVATE_JWK")
                .and_then(Value::as_str);
            let url = functions_env
                .get("LTI_PLATFORM_SERVICE_URL")
                .and_then(Value::as_str);
            let jwk_ok = if profile.lti_full {
                jwk == Some("")
            } else {
                jwk.is_some_and(|s| !s.is_empty())
            };
            require_native(
                !issuer.is_empty()
                    && jwk_ok
                    && url.is_some()
                    && url == profile.lti_platform_service_url.as_deref(),
            )?;
        }
        for (name, spec) in services {
            if name != "functions"
                && let Some(env) = spec.get("environment").and_then(Value::as_object)
            {
                require_native(
                    !env.contains_key("LTI_PLATFORM_ISSUER")
                        && !env.contains_key("LTI_PLATFORM_SERVICE_URL")
                        && !env.contains_key("LTI_PLATFORM_RSA_PRIVATE_JWK"),
                )?;
            }
        }
    }

    for (service, expected) in &profile.expected_env {
        if (edge_free && service == "functions") || service == "web" {
            continue;
        }
        let spec = services
            .get(service)
            .and_then(Value::as_object)
            .ok_or("native_only_configuration_mismatch")?;
        let values = spec
            .get("environment")
            .and_then(Value::as_object)
            .ok_or("native_only_configuration_mismatch")?;
        for (k, v) in expected {
            require_native(values.get(k).and_then(Value::as_str) == Some(v.as_str()))?;
        }
        if matches!(service.as_str(), "functions" | "mail-relay") {
            let actual_storage = values
                .get("PORTAL_RUST_STORAGE_ONLY")
                .and_then(Value::as_str)
                .unwrap_or("0");
            let expected_storage = expected
                .get("PORTAL_RUST_STORAGE_ONLY")
                .map(String::as_str)
                .unwrap_or("0");
            require_native(actual_storage == expected_storage)?;
        }
        if service == "functions" {
            for flag in NATIVE_ONLY_INGRESS_FLAGS {
                let actual = values.get(flag).and_then(Value::as_str).unwrap_or("0");
                let want = expected.get(flag).map(String::as_str).unwrap_or("0");
                require_native(actual == want)?;
            }
        }
        if service == "auth" && profile.mail_admin {
            let ports: Vec<&Value> = spec
                .get("ports")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter(|p| {
                            p.get("target")
                                .and_then(|t| {
                                    t.as_u64()
                                        .map(|n| n == 8080)
                                        .or_else(|| t.as_str().map(|s| s == "8080"))
                                })
                                .unwrap_or(false)
                        })
                        .collect()
                })
                .unwrap_or_default();
            require_native(ports.len() == 1)?;
            let p = ports[0];
            let published_ok = p
                .get("published")
                .and_then(|v| {
                    v.as_u64()
                        .map(|n| n == 18768)
                        .or_else(|| v.as_str().map(|s| s == "18768"))
                })
                .unwrap_or(false);
            let proto_ok = p.get("protocol").and_then(Value::as_str).unwrap_or("tcp") == "tcp";
            require_native(
                p.get("host_ip").and_then(Value::as_str) == Some("127.0.0.1")
                    && published_ok
                    && proto_ok,
            )?;
        }
        if service == "functions" && profile.mail_admin {
            require_native(
                json_str_or_empty(values.get("PORTAL_MAIL_RELAY_CONTROL_TOKEN")).is_empty()
                    && json_str_or_empty(values.get("PORTAL_MAIL_RELAY_URL")).is_empty(),
            )?;
        }
        if service == "functions" && profile.website {
            require_native(
                json_str_or_empty(values.get("PORTAL_WEBSITE_INTEGRATION_TOKEN")).is_empty(),
            )?;
        }
        if matches!(service.as_str(), "auth" | "db") {
            continue;
        }
        let mut mounts = BTreeMap::new();
        if let Some(vols) = spec.get("volumes").and_then(Value::as_array) {
            for v in vols {
                if v.get("type").and_then(Value::as_str) == Some("bind")
                    && v.get("read_only").and_then(Value::as_bool) == Some(true)
                    && let (Some(target), Some(source)) = (
                        v.get("target").and_then(Value::as_str),
                        v.get("source").and_then(Value::as_str),
                    )
                {
                    mounts.insert(target, source);
                }
            }
        }
        if service == "functions" {
            if profile.accounts {
                verify_removal_accounts_rendered(tree, services, profile)?;
            } else {
                verify_removal_accounts_disabled(services)?;
            }
            if profile.removal_unit_active {
                verify_removal_stack_compose(tree, services, profile)?;
            }
            let actual_removal = values
                .get("PORTAL_RUST_REMOVAL_WORKER")
                .and_then(Value::as_str)
                .unwrap_or("0");
            let expected_removal = expected
                .get("PORTAL_RUST_REMOVAL_WORKER")
                .map(String::as_str)
                .unwrap_or("0");
            require_native(
                actual_removal == expected_removal
                    && mounts.get("/run/luminovia/edge").copied() == Some("/run/luminovia-edge")
                    && mounts.get("/run/luminovia/keys").copied()
                        == Some("/etc/luminovia/edge-keys")
                    && !values.contains_key("LUMINOVIA_MAIL_WORKER_KEY_FILE")
                    && !values.contains_key("LUMINOVIA_WEBHOOK_WORKER_KEY_FILE"),
            )?;
        } else {
            let group_add_ok = spec
                .get("group_add")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    profile.mail_gid.is_some_and(|gid| {
                        arr.len() == 1
                            && (arr[0].as_u64() == Some(u64::from(gid))
                                || arr[0].as_str() == Some(&gid.to_string()))
                    })
                });
            require_native(
                spec.get("user").and_then(Value::as_str) == Some("10001:10001")
                    && group_add_ok
                    && mounts.get("/run/luminovia-mail").copied() == Some("/run/luminovia-mail")
                    && mounts.get("/run/luminovia-mail-key/ipc.key").copied()
                        == Some("/etc/luminovia/mail-relay/ipc.key"),
            )?;
        }
    }

    Ok(())
}

fn verify_removal_accounts_disabled(
    services: &serde_json::Map<String, Value>,
) -> GatewayResult<()> {
    let functions_flag = services
        .get("functions")
        .and_then(|s| s.get("environment"))
        .and_then(|e| e.get("PORTAL_RUST_REMOVAL_ACCOUNT"))
        .and_then(Value::as_str)
        .unwrap_or("0");
    let auth_roles = services
        .get("auth")
        .and_then(|s| s.get("environment"))
        .and_then(|e| e.get("GOTRUE_JWT_ADMIN_ROLES"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if services.contains_key(REMOVAL_AUTH_SERVICE)
        || functions_flag != "0"
        || auth_roles.contains("luminovia_removal_auth")
    {
        return Err("native_account_removal_review_required");
    }
    Ok(())
}

fn verify_removal_accounts_rendered(
    tree: &Path,
    services: &serde_json::Map<String, Value>,
    profile: &NativeGatewayProfile,
) -> GatewayResult<()> {
    let require_acc = |ok: bool| -> GatewayResult<()> {
        if ok {
            Ok(())
        } else {
            Err("native_account_removal_review_required")
        }
    };
    let bridge = services
        .get(REMOVAL_AUTH_SERVICE)
        .and_then(Value::as_object)
        .ok_or("native_account_removal_review_required")?;
    let binary = tree.join("deploy/hostinger/finance/luminovia-removal-auth");
    let binary_meta =
        fs::symlink_metadata(&binary).map_err(|_| "native_account_removal_review_required")?;
    require_acc(binary_meta.is_file() && !binary_meta.file_type().is_symlink())?;

    let auth_roles = services
        .get("auth")
        .and_then(|s| s.get("environment"))
        .and_then(|e| e.get("GOTRUE_JWT_ADMIN_ROLES"))
        .and_then(Value::as_str)
        .unwrap_or("");
    require_acc(auth_roles == "service_role,luminovia_removal_auth")?;

    let gid = profile
        .removal_gid
        .ok_or("native_account_removal_review_required")?;
    let api_gw_image = services
        .get("api-gw")
        .and_then(|s| s.get("image"))
        .and_then(Value::as_str);
    require_acc(
        api_gw_image.is_some()
            && bridge.get("image").and_then(Value::as_str) == api_gw_image
            && bridge.get("network_mode").and_then(Value::as_str) == Some("service:auth")
            && bridge.get("user").and_then(Value::as_str) == Some(&format!("10002:{gid}"))
            && bridge.get("read_only").and_then(Value::as_bool) == Some(true)
            && !bridge
                .get("privileged")
                .and_then(Value::as_bool)
                .unwrap_or(false),
    )?;
    if !profile.expected_removal_auth_env.is_empty() {
        let env = bridge
            .get("environment")
            .and_then(Value::as_object)
            .ok_or("native_account_removal_review_required")?;
        require_acc(env.len() == profile.expected_removal_auth_env.len())?;
        for (k, v) in &profile.expected_removal_auth_env {
            require_acc(env.get(k).and_then(Value::as_str) == Some(v.as_str()))?;
        }
    }
    let command_ok = bridge
        .get("entrypoint")
        .and_then(Value::as_array)
        .is_some_and(|a| a.len() == 1 && a[0].as_str() == Some("/app/luminovia-removal-auth"));
    let no_cmd = bridge
        .get("command")
        .is_none_or(|c| c.is_null() || c.as_array().is_some_and(Vec::is_empty));
    let health_ok = bridge
        .get("healthcheck")
        .and_then(|h| h.get("test"))
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.len() == 3
                && a[0].as_str() == Some("CMD")
                && a[1].as_str() == Some("/app/luminovia-removal-auth")
                && a[2].as_str() == Some("--health")
        });
    let cap_drop_ok = bridge
        .get("cap_drop")
        .and_then(Value::as_array)
        .is_some_and(|a| a.len() == 1 && a[0].as_str() == Some("ALL"));
    let sec_opt_ok = bridge
        .get("security_opt")
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.iter()
                .any(|v| v.as_str() == Some("no-new-privileges:true"))
        });
    require_acc(command_ok && no_cmd && health_ok && cap_drop_ok && sec_opt_ok)?;
    for forbidden in [
        "ports",
        "cap_add",
        "devices",
        "group_add",
        "volumes_from",
        "secrets",
        "configs",
    ] {
        if let Some(val) = bridge.get(forbidden) {
            let empty = val.is_null()
                || val.as_array().is_some_and(Vec::is_empty)
                || val.as_object().is_some_and(serde_json::Map::is_empty);
            require_acc(empty)?;
        }
    }
    let mounts = bridge
        .get("volumes")
        .and_then(Value::as_array)
        .ok_or("native_account_removal_review_required")?;
    require_acc(
        mounts.len() == 4
            && mounts
                .iter()
                .all(|m| m.get("type").and_then(Value::as_str) == Some("bind")),
    )?;
    let mut actual_mounts = BTreeMap::new();
    for m in mounts {
        let target = m
            .get("target")
            .and_then(Value::as_str)
            .ok_or("native_account_removal_review_required")?;
        let source = m
            .get("source")
            .and_then(Value::as_str)
            .ok_or("native_account_removal_review_required")?;
        let ro = m.get("read_only").and_then(Value::as_bool).unwrap_or(false);
        actual_mounts.insert(target, (source, ro));
    }
    let bin_str = binary.to_string_lossy().into_owned();
    let expected_mounts = BTreeMap::from([
        ("/app/luminovia-removal-auth", (bin_str.as_str(), true)),
        (
            "/run/credentials/auth.key",
            ("/etc/luminovia/removal-auth/auth.key", true),
        ),
        (
            "/run/credentials/auth.jwt",
            ("/etc/luminovia/removal-auth/auth.jwt", true),
        ),
        (
            "/run/luminovia-removal-auth",
            ("/run/luminovia-removal-auth", false),
        ),
    ]);
    require_acc(actual_mounts == expected_mounts)?;
    if !profile.direct_accounts() {
        let accounts_ts = fs::read_to_string(tree.join("supabase/functions/accounts/index.ts"))
            .map_err(|_| "native_account_removal_review_required")?;
        require_acc(accounts_ts.contains("PORTAL_RUST_REMOVAL_ACCOUNT"))?;
    }
    Ok(())
}

fn verify_removal_stack_compose(
    tree: &Path,
    services: &serde_json::Map<String, Value>,
    profile: &NativeGatewayProfile,
) -> GatewayResult<()> {
    if !profile.direct_accounts() {
        let accounts = fs::read_to_string(tree.join("supabase/functions/accounts/index.ts"))
            .map_err(|_| "native_only_configuration_mismatch")?;
        require_native(accounts.contains("PORTAL_RUST_REMOVAL_WORKER"))?;
    }
    if !profile.all_edge_handlers_native() {
        let ipc = fs::read_to_string(tree.join("supabase/functions/_shared/native.ts"))
            .map_err(|_| "native_only_configuration_mismatch")?;
        require_native(ipc.contains("\"removal\""))?;
    }
    let protected = [
        Path::new("/etc/luminovia/removal"),
        Path::new("/etc/luminovia/workers"),
        Path::new("/run/credentials"),
        Path::new("/etc/luminovia/removal-auth"),
        Path::new("/run/luminovia-removal-auth"),
    ];
    for (service, spec) in services {
        if profile.accounts && service == REMOVAL_AUTH_SERVICE {
            continue;
        }
        if let Some(env) = spec.get("environment").and_then(Value::as_object) {
            require_native(!env.keys().any(|k| k.starts_with("LUMINOVIA_REMOVAL_")))?;
        }
        if let Some(mounts) = spec.get("volumes").and_then(Value::as_array) {
            for mount in mounts {
                if mount.get("type").and_then(Value::as_str) != Some("bind") {
                    continue;
                }
                let source = mount
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or("native_only_configuration_mismatch")?;
                let src_path = Path::new(source);
                require_native(!protected.iter().any(|p| paths_overlap(src_path, p)))?;
                if service == "functions"
                    && let Some(target) = mount.get("target").and_then(Value::as_str)
                {
                    for p in ["/run/luminovia/edge", "/run/luminovia/keys"] {
                        require_native(!(target != p && is_posix_subpath(target, p)))?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verify Docker bind mounts on the `functions` container for the removal IPC
/// socket and edge-keys directories (`NativeOnly.removal_mounts`).
pub(crate) fn verify_removal_mounts(
    mounts_json: &str,
    removal_socket: Option<&Path>,
) -> GatewayResult<()> {
    let mounts: Vec<Value> =
        serde_json::from_str(mounts_json).map_err(|_| "native_only_configuration_mismatch")?;
    for (target, source) in [
        ("/run/luminovia/edge", "/run/luminovia-edge"),
        ("/run/luminovia/keys", "/etc/luminovia/edge-keys"),
    ] {
        let relevant: Vec<&Value> = mounts
            .iter()
            .filter(|m| {
                m.get("Destination")
                    .and_then(Value::as_str)
                    .is_some_and(|dest| is_posix_subpath(dest, target))
            })
            .collect();
        require_native(relevant.len() == 1)?;
        let m = relevant[0];
        require_native(
            m.get("Destination").and_then(Value::as_str) == Some(target)
                && m.get("Type").and_then(Value::as_str) == Some("bind")
                && m.get("Source").and_then(Value::as_str) == Some(source)
                && m.get("RW").and_then(Value::as_bool) == Some(false),
        )?;
    }
    if let Some(socket_path) = removal_socket {
        #[cfg(unix)]
        {
            let meta = fs::symlink_metadata(socket_path)
                .map_err(|_| "native_only_configuration_mismatch")?;
            require_native(!meta.file_type().is_symlink() && meta.file_type().is_socket())?;
        }
        #[cfg(not(unix))]
        {
            let _ = socket_path;
            return Err("native_only_configuration_mismatch");
        }
    }
    Ok(())
}

pub(crate) trait UnixIdentityLookup {
    fn user_uid(&self, name: &str) -> Option<u32>;
    fn group_gid(&self, name: &str) -> Option<u32>;
}

#[allow(dead_code)]
pub(crate) struct EtcPasswdGroupLookup;

impl UnixIdentityLookup for EtcPasswdGroupLookup {
    fn user_uid(&self, name: &str) -> Option<u32> {
        #[cfg(unix)]
        {
            let text = fs::read_to_string("/etc/passwd").ok()?;
            for line in text.lines() {
                let mut fields = line.split(':');
                let user = fields.next()?;
                let _pw = fields.next()?;
                let uid = fields.next()?;
                if user == name {
                    return uid.parse().ok();
                }
            }
            None
        }
        #[cfg(not(unix))]
        {
            let _ = name;
            None
        }
    }

    fn group_gid(&self, name: &str) -> Option<u32> {
        #[cfg(unix)]
        {
            let text = fs::read_to_string("/etc/group").ok()?;
            for line in text.lines() {
                let mut fields = line.split(':');
                let group = fields.next()?;
                let _pw = fields.next()?;
                let gid = fields.next()?;
                if group == name {
                    return gid.parse().ok();
                }
            }
            None
        }
        #[cfg(not(unix))]
        {
            let _ = name;
            None
        }
    }
}

#[cfg(unix)]
#[allow(dead_code)]
pub(crate) fn verify_proxy_sockets(
    www: &Path,
    family: &str,
    filename: &str,
    edge_dir: &Path,
    lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    let proxy = fs::symlink_metadata(www.join(filename)).map_err(|_| "native_proxy_not_ready")?;
    let dir = edge_dir.join(family);
    let http = fs::symlink_metadata(dir.join("http.sock")).map_err(|_| "native_proxy_not_ready")?;
    let ipc = fs::symlink_metadata(dir.join(format!("{family}.sock")))
        .map_err(|_| "native_proxy_not_ready")?;
    let expected_uid = lookup
        .user_uid(&format!("luminovia-{family}"))
        .ok_or("native_proxy_not_ready")?;
    let expected_gid = lookup
        .group_gid(&format!("luminovia-{family}"))
        .ok_or("native_proxy_not_ready")?;
    if !proxy.file_type().is_socket()
        || !http.file_type().is_socket()
        || !ipc.file_type().is_socket()
        || proxy.nlink() != 1
        || http.nlink() != 1
        || ipc.nlink() != 1
        || proxy.uid() != 0
        || (proxy.mode() & 0o777) != 0o600
        || http.uid() != expected_uid
        || http.gid() != expected_gid
        || (http.mode() & 0o777) != 0o660
        || http.uid() != ipc.uid()
    {
        return Err("native_proxy_not_ready");
    }
    Ok(())
}

#[cfg(not(unix))]
#[allow(dead_code)]
pub(crate) fn verify_proxy_sockets(
    _www: &Path,
    _family: &str,
    _filename: &str,
    _edge_dir: &Path,
    _lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    Err("native_proxy_not_ready")
}

#[cfg(unix)]
#[allow(dead_code)]
pub(crate) fn verify_named_http_sockets(
    www: &Path,
    proxy_name: &str,
    ingress_sock: &Path,
    user_name: &str,
    group_name: &str,
    err_code: &'static str,
    lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    let proxy = fs::symlink_metadata(www.join(proxy_name)).map_err(|_| err_code)?;
    let ingress = fs::symlink_metadata(ingress_sock).map_err(|_| err_code)?;
    let uid = lookup.user_uid(user_name).ok_or(err_code)?;
    let gid = lookup.group_gid(group_name).ok_or(err_code)?;
    if !proxy.file_type().is_socket()
        || !ingress.file_type().is_socket()
        || proxy.nlink() != 1
        || ingress.nlink() != 1
        || proxy.uid() != 0
        || (proxy.mode() & 0o777) != 0o600
        || ingress.uid() != uid
        || ingress.gid() != gid
        || (ingress.mode() & 0o777) != 0o660
    {
        return Err(err_code);
    }
    Ok(())
}

#[cfg(unix)]
#[allow(dead_code)]
pub(crate) fn verify_invite_sockets(
    www: &Path,
    lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    verify_named_http_sockets(
        www,
        ".invite-lecturer.sock",
        Path::new("/run/luminovia-invite-http/http.sock"),
        "luminovia-invite-http",
        "luminovia-invite-http",
        "native_invite_proxy_not_ready",
        lookup,
    )
}

#[cfg(not(unix))]
#[allow(dead_code)]
pub(crate) fn verify_invite_sockets(
    _www: &Path,
    _lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    Err("native_invite_proxy_not_ready")
}

#[cfg(unix)]
#[allow(dead_code)]
pub(crate) fn verify_deletions_sockets(
    www: &Path,
    lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    verify_named_http_sockets(
        www,
        ".deletions.sock",
        Path::new("/run/luminovia-deletions-http/http.sock"),
        "luminovia-deletions-http",
        "luminovia-deletions-http",
        "native_deletions_proxy_not_ready",
        lookup,
    )
}

#[cfg(not(unix))]
#[allow(dead_code)]
pub(crate) fn verify_deletions_sockets(
    _www: &Path,
    _lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    Err("native_deletions_proxy_not_ready")
}

#[cfg(unix)]
#[allow(dead_code)]
pub(crate) fn verify_website_sockets(
    www: &Path,
    expected_entry_worker_uid: u32,
    lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    let err_code = "native_website_proxy_not_ready";
    verify_named_http_sockets(
        www,
        ".website-enquiry.sock",
        Path::new("/run/luminovia-website-enquiry/http.sock"),
        "luminovia-website-enquiry",
        "luminovia-website-gateway",
        err_code,
        lookup,
    )?;
    let entry =
        fs::symlink_metadata("/run/luminovia-edge/entry/entry.sock").map_err(|_| err_code)?;
    if !entry.file_type().is_socket() || entry.uid() != expected_entry_worker_uid {
        return Err(err_code);
    }
    Ok(())
}

#[cfg(not(unix))]
#[allow(dead_code)]
pub(crate) fn verify_website_sockets(
    _www: &Path,
    _expected_entry_worker_uid: u32,
    _lookup: &dyn UnixIdentityLookup,
) -> GatewayResult<()> {
    Err("native_website_proxy_not_ready")
}

#[cfg(unix)]
#[allow(dead_code)]
pub(crate) async fn verify_removal_socket_peercred(
    socket_path: &Path,
    expected_pid: i32,
) -> GatewayResult<()> {
    let stream = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        tokio::net::UnixStream::connect(socket_path),
    )
    .await
    .map_err(|_| "native_removal_not_ready")?
    .map_err(|_| "native_removal_not_ready")?;
    let cred = stream.peer_cred().map_err(|_| "native_removal_not_ready")?;
    if cred.pid() != Some(expected_pid) {
        return Err("native_removal_not_ready");
    }
    Ok(())
}

#[cfg(not(unix))]
#[allow(dead_code)]
pub(crate) async fn verify_removal_socket_peercred(
    _socket_path: &Path,
    _expected_pid: i32,
) -> GatewayResult<()> {
    Err("native_removal_not_ready")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct FakeRunner {
        calls: Vec<(String, Vec<String>)>,
        fail_on: Option<&'static str>,
    }

    impl FakeRunner {
        fn new() -> Self {
            Self {
                calls: Vec::new(),
                fail_on: None,
            }
        }
    }

    impl GatewayCommandRunner for FakeRunner {
        fn run(&mut self, program: &str, args: &[&str]) -> GatewayResult<Vec<u8>> {
            self.calls.push((
                program.to_owned(),
                args.iter().map(|s| (*s).to_owned()).collect(),
            ));
            if let Some(code) = self.fail_on {
                return Err(code);
            }
            Ok(Vec::new())
        }
    }

    fn full_caddyfile() -> String {
        let mut s = String::new();
        for flag in NATIVE_ONLY_WEB_FLAGS {
            s.push_str(&format!("{{$PORTAL_RUST_{flag}:0}}\n"));
        }
        s.push_str(concat!(
            "{$PORTAL_RUST_NO_EDGE:0}\nrespond @noEdgeFunctions 404\n",
            "{$PORTAL_RUST_MAIL_ADMIN_INGRESS:0}\nreverse_proxy @nativeMailAdmin unix//srv/.platform-finance.sock\n",
            "{$PORTAL_RUST_PORTAL_INGRESS:0}\nreverse_proxy @nativePortal unix//srv/.platform-finance.sock\n",
            "{$PORTAL_RUST_INTEGRATION_INGRESS:0}\nunix//srv/.company-integration.sock\n",
            "{$PORTAL_RUST_UPLOADS_INGRESS:0}\nreverse_proxy @nativeUploads unix//srv/.documents.sock\n",
            "{$PORTAL_RUST_DOCUMENTS_INGRESS:0}\nunix//srv/.documents.sock\n",
            "{$PORTAL_RUST_BRANDING_INGRESS:0}\nunix//srv/.branding.sock\n",
            "{$PORTAL_RUST_LTI_FULL_INGRESS:0}\nreverse_proxy @nativeLtiFull unix//srv/.learning-lti.sock\n",
            "{$PORTAL_RUST_LTI_INGRESS:0}\nunix//srv/.learning-lti.sock\n",
            "{$PORTAL_RUST_LOGIN_INGRESS:0}\nunix//srv/.human-login.sock\n",
            "{$PORTAL_RUST_INVITE_INGRESS:0}\nunix//srv/.invite-lecturer.sock\n",
            "{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}\naccounts/v1/invitations\ncompany-participant-invitations\nunix//srv/.invite-lecturer.sock\n",
            "{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}\naccounts/v1/users\nunix//srv/.invite-lecturer.sock\n",
            "{$PORTAL_RUST_DELETIONS_INGRESS:0}\nunix//srv/.deletions.sock\n",
            "{$PORTAL_RUST_WEBSITE_INGRESS:0}\nunix//srv/.website-enquiry.sock\n",
            "{$PORTAL_RUST_STORAGE_ONLY:0}\nrespond @storageMutation 405\n",
            "header X-Luminovia-Editor course-v1\n",
            "header X-Luminovia-Exchange internal-eur-v1\n",
        ));
        s
    }

    fn full_profile() -> NativeGatewayProfile {
        NativeGatewayProfile {
            no_edge: true,
            storage_only: true,
            mail_admin: true,
            portal: true,
            integration: true,
            uploads: true,
            documents: true,
            branding: true,
            lti_full: true,
            lti: true,
            login: true,
            invite: true,
            account_invites: true,
            account_create: true,
            deletions: true,
            website: true,
            accounts: true,
            removal_unit_active: true,
            mail_gid: Some(1005),
            lti_platform_service_url: Some("https://cms.luminovia.org/lti".to_owned()),
            expected_env: BTreeMap::new(),
            expected_removal_auth_env: BTreeMap::new(),
            removal_gid: Some(1006),
        }
    }

    #[test]
    fn fence_and_unfence_manage_maintenance_marker_safely() {
        let temp = tempfile::tempdir().unwrap();
        let www = temp.path().join("www");
        assert_eq!(gateway_fence_state(&www), Ok(FenceState::Unfenced));

        fence_gateway(&www, FenceReason::UpdateInProgress).unwrap();
        assert_eq!(gateway_fence_state(&www), Ok(FenceState::FencedUpdate));
        assert_eq!(
            fs::read_to_string(maintenance_marker_path(&www)).unwrap(),
            MAINTENANCE_UPDATE_BODY
        );
        #[cfg(unix)]
        {
            let mode = fs::metadata(maintenance_marker_path(&www))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o644);
        }

        fence_gateway(&www, FenceReason::OperatorRecoveryRequired).unwrap();
        assert_eq!(gateway_fence_state(&www), Ok(FenceState::FencedRecovery));

        unfence_gateway(&www).unwrap();
        assert_eq!(gateway_fence_state(&www), Ok(FenceState::Unfenced));
        // Unfencing when already absent is a no-op.
        unfence_gateway(&www).unwrap();

        #[cfg(unix)]
        {
            let marker = maintenance_marker_path(&www);
            std::os::unix::fs::symlink("/etc/passwd", &marker).unwrap();
            assert_eq!(gateway_fence_state(&www), Err("unsafe_maintenance_marker"));
            assert_eq!(
                fence_gateway(&www, FenceReason::UpdateInProgress),
                Err("unsafe_maintenance_marker")
            );
            assert_eq!(unfence_gateway(&www), Err("unsafe_maintenance_marker"));
        }
    }

    #[test]
    fn writer_fencing_and_unfencing_sequence_preserves_dependency_order() {
        let temp = tempfile::tempdir().unwrap();
        let tree = temp.path().join("tree");
        let www = temp.path().join("www");
        let private_dir = temp.path().join("private");
        fs::create_dir_all(tree.join("deploy/hostinger/selfhost")).unwrap();
        fs::write(
            tree.join("deploy/hostinger/selfhost/compose.yml"),
            "services:\n  mail-relay:\n    image: x\n  db:\n    image: y\n",
        )
        .unwrap();

        let profile = ComposeConfigProfile {
            no_edge: true,
            all_edge_handlers_native: true,
            accounts: true,
            mail_admin: false,
        };
        let env_map = BTreeMap::new();
        let mut runner = FakeRunner::new();

        fence_and_stop_writers(
            &mut runner,
            &www,
            &tree,
            &private_dir,
            &env_map,
            true,
            &profile,
        )
        .unwrap();
        assert_eq!(gateway_fence_state(&www), Ok(FenceState::FencedUpdate));
        assert_eq!(runner.calls.len(), 2);
        assert!(runner.calls[0].1.ends_with(&[
            "rm".to_owned(),
            "--force".to_owned(),
            "--stop".to_owned(),
            "removal-auth".to_owned(),
        ]));
        assert!(runner.calls[1].1.ends_with(&[
            "stop".to_owned(),
            "auth".to_owned(),
            "rest".to_owned(),
            "realtime".to_owned(),
            "storage".to_owned(),
            "api-gw".to_owned(),
            "mail-relay".to_owned(),
        ]));

        // Must stay fenced if candidate private health fails.
        assert_eq!(
            start_writers_and_unfence(
                &mut runner,
                &www,
                &tree,
                &private_dir,
                &env_map,
                true,
                &profile,
                true,
                false,
            ),
            Err("private_health_required_before_unfence")
        );
        assert_eq!(gateway_fence_state(&www), Ok(FenceState::FencedUpdate));

        start_writers_and_unfence(
            &mut runner,
            &www,
            &tree,
            &private_dir,
            &env_map,
            true,
            &profile,
            true,
            true,
        )
        .unwrap();
        assert_eq!(gateway_fence_state(&www), Ok(FenceState::Unfenced));
    }

    #[test]
    fn caddyfile_verification_enforces_all_enabled_native_gates_and_headers() {
        let caddy = full_caddyfile();
        let profile = full_profile();
        assert_eq!(verify_caddyfile_directives(&caddy, &profile), Ok(()));
        assert_eq!(
            verify_caddyfile_directives("", &profile),
            Err("invalid_native_gateway")
        );
        assert_eq!(
            verify_caddyfile_directives(&"x".repeat(MAX_GATEWAY_FILE_BYTES + 1), &profile),
            Err("invalid_native_gateway")
        );
        for missing in [
            "respond @noEdgeFunctions 404",
            "respond @storageMutation 405",
            "unix//srv/.website-enquiry.sock",
            "header X-Luminovia-Editor course-v1",
            "header X-Luminovia-Exchange internal-eur-v1",
            "{$PORTAL_RUST_CALENDAR:0}",
        ] {
            let broken = caddy.replace(missing, "");
            assert_eq!(
                verify_caddyfile_directives(&broken, &profile),
                Err("native_only_configuration_mismatch"),
                "missing={missing}"
            );
        }
    }

    #[test]
    fn private_gateway_address_accepts_rfc1918_ipv4_and_rejects_public_or_malformed() {
        assert_eq!(
            verify_private_gateway_address(
                r#"{"luminovia-portal-backend":{"IPAddress":"172.18.0.5"}}"#
            ),
            Ok("http://172.18.0.5:8000".to_owned())
        );
        for bad in [
            "{}",
            r#"{"luminovia-portal-backend":{"IPAddress":"8.8.8.8"}}"#,
            r#"{"luminovia-portal-backend":{"IPAddress":"127.0.0.1"}}"#,
            r#"{"luminovia-portal-backend":{"IPAddress":"::1"}}"#,
            "not-json",
        ] {
            assert_eq!(
                verify_private_gateway_address(bad),
                Err("unsafe_private_gateway_address"),
                "bad={bad}"
            );
        }
    }

    #[test]
    fn edge_group_verification_pins_digests_canonical_json_and_delivery_paths() {
        let delivery_files = vec![
            "deploy/hostinger/company-course-webhook/worker.mjs".to_owned(),
            "scripts/mail-relay.py".to_owned(),
        ];
        let mut delivery_groups = BTreeMap::new();
        delivery_groups.insert("delivery".to_owned(), delivery_files.clone());

        let website_paths = vec![
            "supabase/functions/website-enquiries/handler.ts",
            "supabase/functions/website-enquiries/index.ts",
            "supabase/functions/website-enquiries/runtime.ts",
        ];
        let resp = json!({
            "delivery": delivery_files,
            "website": website_paths,
        });
        let raw = serde_json::to_vec(&resp).unwrap();
        let verified =
            verify_edge_retirement_response(&raw, &["website", "delivery"], &delivery_groups)
                .unwrap();
        assert_eq!(verified.len(), 5);

        // Non-canonical whitespace is rejected.
        let spaced = serde_json::to_vec_pretty(&resp).unwrap();
        assert_eq!(
            verify_edge_retirement_response(&spaced, &["website", "delivery"], &delivery_groups),
            Err("invalid_native_edge_plan")
        );

        // Extra or missing group keys are rejected.
        assert_eq!(
            verify_edge_retirement_response(&raw, &["website"], &delivery_groups),
            Err("invalid_native_edge_plan")
        );

        // Tampered path breaking digest is rejected.
        let tampered = json!({
            "delivery": delivery_files,
            "website": [
                "supabase/functions/website-enquiries/handler.ts",
                "supabase/functions/website-enquiries/index.ts",
                "supabase/functions/website-enquiries/other.ts",
            ],
        });
        assert_eq!(
            verify_edge_retirement_response(
                &serde_json::to_vec(&tampered).unwrap(),
                &["website", "delivery"],
                &delivery_groups,
            ),
            Err("invalid_native_edge_group")
        );
    }

    #[test]
    fn native_handoff_and_rendered_compose_verification_enforce_isolation() {
        let temp = tempfile::tempdir().unwrap();
        let tree = temp.path();
        fs::create_dir_all(tree.join("deploy/hostinger/selfhost/envoy")).unwrap();
        fs::create_dir_all(tree.join("deploy/hostinger/finance")).unwrap();
        fs::write(
            tree.join("deploy/hostinger/selfhost/envoy/cds.native.yaml"),
            "resources: []\n",
        )
        .unwrap();
        fs::write(
            tree.join("deploy/hostinger/finance/luminovia-removal-auth"),
            b"elf",
        )
        .unwrap();

        let cds_path = tree
            .join("deploy/hostinger/selfhost/envoy/cds.native.yaml")
            .to_string_lossy()
            .into_owned();
        let bridge_bin = tree
            .join("deploy/hostinger/finance/luminovia-removal-auth")
            .to_string_lossy()
            .into_owned();

        let mut profile = full_profile();
        profile.expected_removal_auth_env.insert(
            "LUMINOVIA_INSTALLATION_ID".to_owned(),
            "11111111-1111-4111-8111-111111111111".to_owned(),
        );
        let config = json!({
            "services": {
                "auth": {
                    "image": "supabase/gotrue:v2@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "environment": {
                        "GOTRUE_JWT_ADMIN_ROLES": "service_role,luminovia_removal_auth"
                    }
                },
                "api-gw": {
                    "image": "envoyproxy/envoy:v1@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                    "volumes": [{
                        "type": "bind",
                        "source": cds_path,
                        "target": "/etc/envoy/cds.yaml",
                        "read_only": true
                    }]
                },
                "removal-auth": {
                    "image": "envoyproxy/envoy:v1@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                    "network_mode": "service:auth",
                    "user": "10002:1006",
                    "environment": {
                        "LUMINOVIA_INSTALLATION_ID": "11111111-1111-4111-8111-111111111111"
                    },
                    "entrypoint": ["/app/luminovia-removal-auth"],
                    "healthcheck": {"test": ["CMD", "/app/luminovia-removal-auth", "--health"]},
                    "read_only": true,
                    "cap_drop": ["ALL"],
                    "security_opt": ["no-new-privileges:true"],
                    "volumes": [
                        {"type": "bind", "source": bridge_bin, "target": "/app/luminovia-removal-auth", "read_only": true},
                        {"type": "bind", "source": "/etc/luminovia/removal-auth/auth.key", "target": "/run/credentials/auth.key", "read_only": true},
                        {"type": "bind", "source": "/etc/luminovia/removal-auth/auth.jwt", "target": "/run/credentials/auth.jwt", "read_only": true},
                        {"type": "bind", "source": "/run/luminovia-removal-auth", "target": "/run/luminovia-removal-auth", "read_only": false}
                    ]
                }
            }
        });
        assert_eq!(
            verify_rendered_backend_compose(tree, &config, &profile, true),
            Ok(())
        );

        let mut bad_edge_env = config.clone();
        bad_edge_env["services"]["auth"]["environment"]["DENO_DIR"] = json!("/tmp");
        assert_eq!(
            verify_rendered_backend_compose(tree, &bad_edge_env, &profile, true),
            Err("native_only_configuration_mismatch")
        );

        // Schema 5 handoff validation
        let build = json!({
            "schemaVersion": 5,
            "composeOwner": "native-compose-v1",
            "relayOwner": "native-relay-v1",
            "functionOwner": "native-functions-v1",
            "deliveryOwner": "native-delivery-v1",
            "retirementPlan": "native-delivery-v1"
        });
        let incoming = BTreeSet::from(["site/index.html".to_owned()]);
        let images = BTreeSet::from(["db".to_owned(), "auth".to_owned(), "api-gw".to_owned()]);
        let notices = BTreeMap::from([
            (
                format!("{PDF_NOTICES_PREFIX}LICENSE-DejaVu.txt"),
                (100u64, PDF_LICENSE_HASH.to_owned()),
            ),
            (
                format!("{PDF_NOTICES_PREFIX}README.md"),
                (42u64, "c".repeat(64)),
            ),
        ]);
        let ctx = NativeHandoffContext {
            state_compose_owner: Some("native-compose-v1".to_owned()),
            state_relay_owner: Some("native-relay-v1".to_owned()),
            state_function_owner: Some("native-functions-v1".to_owned()),
            no_edge: true,
            all_edge_handlers_native: true,
            storage_only: true,
            deliveries: BTreeSet::from([
                "notices".to_owned(),
                "webhook".to_owned(),
                "push".to_owned(),
            ]),
            workers: BTreeSet::from(["mail".to_owned(), "webhook".to_owned()]),
        };
        let flags =
            verify_native_handoff_profile(&build, &incoming, &images, &notices, &ctx).unwrap();
        assert!(flags.native_compose && flags.native_relay && flags.function_only);

        // Schema downgrade is rejected.
        let mut downgrade = build.clone();
        downgrade["schemaVersion"] = json!(4);
        assert_eq!(
            verify_native_handoff_profile(&downgrade, &incoming, &images, &notices, &ctx),
            Err("native_compose_downgrade")
        );
    }

    #[test]
    fn removal_mounts_and_compose_verdict_checks_match_contract() {
        let mounts = json!([
            {"Destination": "/run/luminovia/edge", "Type": "bind", "Source": "/run/luminovia-edge", "RW": false},
            {"Destination": "/run/luminovia/keys", "Type": "bind", "Source": "/etc/luminovia/edge-keys", "RW": false}
        ])
        .to_string();
        assert_eq!(verify_removal_mounts(&mounts, None), Ok(()));

        let rw_mounts = mounts.replace("false", "true");
        assert_eq!(
            verify_removal_mounts(&rw_mounts, None),
            Err("native_only_configuration_mismatch")
        );

        assert_eq!(
            verify_storage_routes_verdict(b"native-ingress-v1\n"),
            Ok(())
        );
        assert_eq!(
            verify_storage_routes_verdict(b"wrong"),
            Err("native_gateway_route_mismatch")
        );
        assert_eq!(
            verify_native_compose_verdict(
                "services:\n",
                b"native-compose-v1 aa bb\n",
                true,
                "aa",
                "bb"
            ),
            Ok(())
        );
        assert_eq!(
            verify_native_compose_verdict(
                "services:\n",
                b"native-compose-v1 aa cc\n",
                true,
                "aa",
                "bb"
            ),
            Err("native_compose_mismatch")
        );
    }

    #[cfg(unix)]
    #[test]
    fn proxy_socket_verification_checks_mode_owner_and_socket_type() {
        use std::os::unix::net::UnixListener;

        struct FixedLookup(u32, u32);
        impl UnixIdentityLookup for FixedLookup {
            fn user_uid(&self, _name: &str) -> Option<u32> {
                Some(self.0)
            }
            fn group_gid(&self, _name: &str) -> Option<u32> {
                Some(self.1)
            }
        }

        let temp = tempfile::tempdir().unwrap();
        let www = temp.path().join("www");
        let edge = temp.path().join("edge");
        fs::create_dir_all(&www).unwrap();
        fs::create_dir_all(edge.join("entry")).unwrap();
        let proxy = www.join(".human-login.sock");
        let http = edge.join("entry/http.sock");
        let ipc = edge.join("entry/entry.sock");
        let _l1 = UnixListener::bind(&proxy).unwrap();
        let _l2 = UnixListener::bind(&http).unwrap();
        let _l3 = UnixListener::bind(&ipc).unwrap();
        fs::set_permissions(&proxy, fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(&http, fs::Permissions::from_mode(0o660)).unwrap();

        let uid = rustix::process::geteuid().as_raw();
        let gid = fs::metadata(&http).unwrap().gid();
        let lookup = FixedLookup(uid, gid);
        let res = verify_proxy_sockets(&www, "entry", ".human-login.sock", &edge, &lookup);
        if uid == 0 {
            assert_eq!(res, Ok(()));
        } else {
            // Non-root test user cannot chown proxy socket to root (uid 0).
            assert_eq!(res, Err("native_proxy_not_ready"));
        }
    }
}
