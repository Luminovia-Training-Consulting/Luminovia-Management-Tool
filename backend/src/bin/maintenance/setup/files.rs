use super::super::relay_env::files::{exclusive, locked_directory};
use std::{fs, path::Path};

const BAD: &str = "could not safely create private configuration files";

pub(super) fn write(
    path: &Path,
    server: &str,
    public: &str,
    notification: &str,
) -> Result<(), &'static str> {
    if !path.is_absolute() {
        return Err(BAD);
    }
    let parent = path.parent().ok_or(BAD)?;
    let (dir, base) = locked_directory(parent)?;
    let name = path.file_name().ok_or(BAD)?;
    let server_path = base.join(name);
    let mut public_name = name.to_owned();
    public_name.push(".public.env");
    let mut notification_name = name.to_owned();
    notification_name.push(".notification.env");
    let paths = [
        server_path,
        base.join(public_name),
        base.join(notification_name),
    ];
    for target in &paths {
        match fs::symlink_metadata(target) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(BAD),
        }
    }
    let mut created = Vec::new();
    let result = (|| {
        for (target, contents) in paths.iter().zip([server, public, notification]) {
            exclusive(target, contents)?;
            created.push(target.clone());
        }
        dir.sync_all().map_err(|_| BAD)
    })();
    if result.is_err() {
        for target in created {
            let _ = fs::remove_file(target);
        }
        if let Err(sync_err) = dir.sync_all() {
            eprintln!("failed to sync setup config directory during rollback: {sync_err}");
        }
    }
    result
}
