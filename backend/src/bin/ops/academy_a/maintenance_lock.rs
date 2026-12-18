//! Maintenance lock, stopped ingress check, and public browser file writer.

use super::AcademyError;
use super::common::{checkout_root, require_private_directory};
use crate::ops::local_ops::{open_private_new, run_command_capture, set_mode};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct MaintenanceLock {
    pub file: File,
    marker: PathBuf,
}

impl MaintenanceLock {
    /// Release the upgrade marker symlink and underlying lock descriptor.
    pub fn release(self) {
        let _ = fs::remove_file(&self.marker);
        drop(self.file);
    }
}

/// Hold the kernel flock on `.browser-maintenance.owner` and reserve `.browser-upgrade-lock`.
pub fn acquire_academy_browser_maintenance_lock(
    root: &Path,
) -> Result<MaintenanceLock, AcademyError> {
    require_private_directory(root, "academy_install_private_directory")?;
    let owner_name = ".browser-maintenance.owner";
    let owner_path = root.join(owner_name);
    let marker = root.join(".browser-upgrade-lock");
    #[cfg(unix)]
    let file = {
        use crate::ops::local_ops::current_uid;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let f = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .mode(0o600)
            .open(&owner_path)
            .map_err(|_| {
                AcademyError::new(
                    "academy_install_upgrade_lock_file",
                    "academy_install_upgrade_lock_file",
                )
            })?;
        let meta = f.metadata().map_err(|_| {
            AcademyError::new(
                "academy_install_upgrade_lock_file",
                "academy_install_upgrade_lock_file",
            )
        })?;
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.uid() != current_uid()
            || (meta.mode() & 0o077) != 0
        {
            return Err(AcademyError::new(
                "academy_install_upgrade_lock_file",
                "academy_install_upgrade_lock_file",
            ));
        }
        rustix::fs::flock(&f, rustix::fs::FlockOperation::NonBlockingLockExclusive).map_err(
            |err| {
                if err == rustix::io::Errno::AGAIN || err == rustix::io::Errno::WOULDBLOCK {
                    AcademyError::new(
                        "academy_install_upgrade_in_progress",
                        "academy_install_upgrade_in_progress",
                    )
                } else {
                    AcademyError::new(
                        "academy_install_upgrade_lock_file",
                        "academy_install_upgrade_lock_file",
                    )
                }
            },
        )?;
        match std::os::unix::fs::symlink(owner_name, &marker) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let st = fs::symlink_metadata(&marker).map_err(|_| {
                    AcademyError::new(
                        "academy_install_upgrade_in_progress",
                        "academy_install_upgrade_in_progress",
                    )
                })?;
                if !st.file_type().is_symlink()
                    || st.uid() != current_uid()
                    || fs::read_link(&marker).ok().as_deref() != Some(Path::new(owner_name))
                {
                    return Err(AcademyError::new(
                        "academy_install_upgrade_in_progress",
                        "academy_install_upgrade_in_progress",
                    ));
                }
            }
            Err(_) => {
                return Err(AcademyError::new(
                    "academy_install_upgrade_lock_file",
                    "academy_install_upgrade_lock_file",
                ));
            }
        }
        f
    };
    #[cfg(not(unix))]
    let file = {
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&owner_path)
            .map_err(|_| {
                AcademyError::new(
                    "academy_install_upgrade_lock_file",
                    "academy_install_upgrade_lock_file",
                )
            })?
    };
    Ok(MaintenanceLock { file, marker })
}

/// Verify that `web` and `api-ingress` containers are stopped for this Compose project.
pub fn require_stopped_academy_ingress(
    root: &Path,
    project: &str,
    mail_overlay: &[String],
) -> Result<(), AcademyError> {
    let checkout = checkout_root();
    let runtime_env = root.join("runtime.env").to_string_lossy().into_owned();
    let selfhost_compose = checkout
        .join("deploy/hostinger/selfhost/compose.yml")
        .to_string_lossy()
        .into_owned();
    let override_compose = checkout
        .join("deploy/academy/compose.override.yml")
        .to_string_lossy()
        .into_owned();
    let mut args = vec![
        "compose",
        "--env-file",
        &runtime_env,
        "--project-name",
        project,
        "-f",
        &selfhost_compose,
        "-f",
        &override_compose,
    ];
    for item in mail_overlay {
        args.push(item.as_str());
    }
    args.extend([
        "--profile",
        "ingress",
        "ps",
        "--all",
        "--services",
        "--status",
        "running",
        "--status",
        "paused",
        "--status",
        "restarting",
    ]);
    let mut env = Vec::new();
    if let Ok(path) = std::env::var("PATH") {
        env.push(("PATH".to_owned(), path));
    }
    let out =
        run_command_capture(Path::new("docker"), &args, None, Some(&env), None).map_err(|_| {
            AcademyError::new(
                "academy_install_ingress_must_be_stopped",
                "academy_install_ingress_must_be_stopped",
            )
        })?;
    if out
        .split_whitespace()
        .any(|svc| svc == "web" || svc == "api-ingress")
    {
        return Err(AcademyError::new(
            "academy_install_ingress_must_be_stopped",
            "academy_install_ingress_must_be_stopped",
        ));
    }
    Ok(())
}

/// Write a world-readable (`0o644`) public browser asset file without clobbering.
pub fn write_public_browser_file(path: &Path, contents: &[u8]) -> Result<(), AcademyError> {
    let mut file = open_private_new(path, 0o644)
        .map_err(|e| AcademyError::new("academy_install_write", e.to_string()))?;
    file.write_all(contents)
        .map_err(|e| AcademyError::new("academy_install_write", e.to_string()))?;
    set_mode(path, 0o644).map_err(|e| AcademyError::new("academy_install_write", e))?;
    Ok(())
}
