use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};

pub(crate) fn run(args: &[OsString]) -> Result<(), String> {
    let mut directory: Option<PathBuf> = None;
    let mut keygen = "age-keygen".to_string();

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--directory" {
            if let Some(val) = iter.next() {
                directory = Some(PathBuf::from(val));
            } else {
                return error_result("key_setup_failed_private_details_withheld");
            }
        } else if arg == "--age-keygen" {
            if let Some(val) = iter.next() {
                keygen = val.to_string_lossy().into_owned();
            } else {
                return error_result("key_setup_failed_private_details_withheld");
            }
        } else {
            let s = arg.to_string_lossy();
            if let Some(dir_val) = s.strip_prefix("--directory=") {
                directory = Some(PathBuf::from(dir_val));
            } else if let Some(keygen_val) = s.strip_prefix("--age-keygen=") {
                keygen = keygen_val.to_string();
            } else {
                return error_result("key_setup_failed_private_details_withheld");
            }
        }
    }

    let Some(dir) = directory else {
        return error_result("key_setup_failed_private_details_withheld");
    };

    match create(&dir, &keygen) {
        Ok(result_map) => {
            let json_str = serde_json::to_string(&result_map)
                .map_err(|_| "key_setup_failed_private_details_withheld".to_string())?;
            println!("{json_str}");
            Ok(())
        }
        Err(err_code) => {
            let err_json = serde_json::json!({
                "status": "failed",
                "errorCode": err_code
            });
            eprintln!("{}", serde_json::to_string(&err_json).unwrap_or_default());
            Err(err_code)
        }
    }
}

fn error_result(code: &str) -> Result<(), String> {
    let err_json = serde_json::json!({
        "status": "failed",
        "errorCode": code
    });
    eprintln!("{}", serde_json::to_string(&err_json).unwrap_or_default());
    Err(code.to_string())
}

fn classic_keygen_options(keygen: &str) -> Vec<String> {
    if let Ok(output) = Command::new(keygen)
        .arg("--help")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stdout.contains("-pq=false") || stderr.contains("-pq=false") {
            return vec!["-pq=false".to_string()];
        }
    }
    vec![]
}

fn derive_recipient(keygen: &str, identity: &Path) -> Result<String, String> {
    private_file(identity)?;
    let output = Command::new(keygen)
        .arg("-y")
        .arg(identity)
        .output()
        .map_err(|_| "recovery_recipient_derivation_failed".to_string())?;
    if !output.status.success() {
        return Err("recovery_recipient_derivation_failed".into());
    }
    let recipient = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !validate_recipient(&recipient) {
        return Err("unexpected_recovery_recipient".into());
    }
    Ok(recipient)
}

fn validate_recipient(s: &str) -> bool {
    if !s.starts_with("age1") || s.len() != 62 {
        return false;
    }
    s[4..]
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

fn private_file(path: &Path) -> Result<(), String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|_| "unsafe_private_file".to_string())?;
    if !metadata.file_type().is_file() {
        return Err("unsafe_private_file".into());
    }
    #[cfg(unix)]
    {
        if metadata.uid() != rustix::process::geteuid().as_raw() {
            return Err("unsafe_private_file".into());
        }
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("unsafe_private_file".into());
        }
    }
    Ok(())
}

fn private_dir(path: &Path) -> Result<(), String> {
    let abs_path = std::path::absolute(path).map_err(|_| "unsafe_private_directory".to_string())?;
    let mut curr = Some(abs_path.as_path());
    while let Some(p) = curr {
        if p.symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err("unsafe_private_directory".into());
        }
        curr = p.parent();
    }

    #[cfg(unix)]
    {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&abs_path)
            .map_err(|_| "unsafe_private_directory".to_string())?;
    }
    #[cfg(not(unix))]
    {
        std::fs::DirBuilder::new()
            .recursive(true)
            .create(&abs_path)
            .map_err(|_| "unsafe_private_directory".to_string())?;
    }

    let metadata =
        std::fs::symlink_metadata(&abs_path).map_err(|_| "unsafe_private_directory".to_string())?;
    if !metadata.file_type().is_dir() {
        return Err("unsafe_private_directory".into());
    }

    #[cfg(unix)]
    {
        if metadata.uid() != rustix::process::geteuid().as_raw() {
            return Err("unsafe_private_directory".into());
        }
        std::fs::set_permissions(&abs_path, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "unsafe_private_directory".to_string())?;
    }

    Ok(())
}

fn create(
    directory: &Path,
    keygen: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    #[cfg(unix)]
    {
        if rustix::process::geteuid().is_root() {
            return Err("generate_recovery_identity_only_as_desktop_user".into());
        }
    }

    let abs_dir = std::path::absolute(directory)
        .map_err(|_| "key_setup_failed_private_details_withheld".to_string())?;
    let recovery_agekey = abs_dir.join("recovery.agekey");
    let recipient_file = abs_dir.join("recipient.txt");

    let git_status = Command::new("git")
        .args([
            "check-ignore",
            "--quiet",
            &recovery_agekey.to_string_lossy(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match git_status {
        Ok(status) if status.success() => {}
        _ => return Err("recovery_key_destination_must_be_git_ignored".into()),
    }

    private_dir(&abs_dir)?;

    let identity = recovery_agekey;
    if !identity.exists() {
        let staging = tempfile::Builder::new()
            .prefix(".new-identity-")
            .tempdir_in(&abs_dir)
            .map_err(|_| "recovery_identity_generation_failed".to_string())?;
        let candidate = staging.path().join("recovery.agekey");
        let options = classic_keygen_options(keygen);
        let mut cmd = Command::new(keygen);
        cmd.args(&options);
        cmd.arg("--output").arg(&candidate);
        cmd.stdout(std::process::Stdio::null());
        cmd.stderr(std::process::Stdio::piped());
        let gen_result = cmd
            .output()
            .map_err(|_| "recovery_identity_generation_failed".to_string())?;
        if !gen_result.status.success() {
            return Err("recovery_identity_generation_failed".into());
        }
        #[cfg(unix)]
        {
            std::fs::set_permissions(&candidate, std::fs::Permissions::from_mode(0o600))
                .map_err(|_| "recovery_identity_generation_failed".to_string())?;
        }
        derive_recipient(keygen, &candidate)?;
        match std::fs::hard_link(&candidate, &identity) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("recovery_identity_generation_failed".into()),
        }
    }

    let recipient = derive_recipient(keygen, &identity)?;

    if recipient_file.exists() {
        private_file(&recipient_file)?;
        let content = std::fs::read_to_string(&recipient_file)
            .map_err(|_| "unsafe_private_file".to_string())?;
        if content.trim() != recipient {
            return Err("existing_recipient_mismatch".into());
        }
    } else {
        #[cfg(unix)]
        {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&recipient_file)
                .map_err(|_| "unsafe_private_file".to_string())?;
            use std::io::Write;
            writeln!(file, "{}", recipient).map_err(|_| "unsafe_private_file".to_string())?;
        }
        #[cfg(not(unix))]
        {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&recipient_file)
                .map_err(|_| "unsafe_private_file".to_string())?;
            use std::io::Write;
            writeln!(file, "{}", recipient).map_err(|_| "unsafe_private_file".to_string())?;
        }
    }

    let mut map = serde_json::Map::new();
    map.insert(
        "status".to_string(),
        serde_json::Value::String("ready".to_string()),
    );
    map.insert(
        "identitySavedOnlyOnDesktop".to_string(),
        serde_json::Value::Bool(true),
    );
    map.insert(
        "recipientSavedSeparately".to_string(),
        serde_json::Value::Bool(true),
    );
    map.insert(
        "keyMaterialPrinted".to_string(),
        serde_json::Value::Bool(false),
    );
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_recipient() {
        assert!(validate_recipient(
            "age1ql3z7hjy54pw3hyww5vvzd7znyqt4axnrekyd04dhvhjhpaaav7qgsv5ac"
        ));
        assert!(!validate_recipient("invalid"));
        assert!(!validate_recipient(
            "age1ql3z7hjy54pw3hyww5vvzd7znyqt4axnrekyd04dhvhjhpaaav7qgsv5A"
        ));
        assert!(!validate_recipient(
            "age1ql3z7hjy54pw3hyww5vvzd7znyqt4axnrekyd04dhvhjhpaaav7qgsv5a"
        ));
    }

    #[test]
    fn test_cli_parsing_missing_directory() {
        let args = vec![OsString::from("--age-keygen"), OsString::from("age-keygen")];
        let result = run(&args);
        assert!(result.is_err());
    }

    #[test]
    fn test_cli_parsing_unknown_flag() {
        let args = vec![OsString::from("--unknown")];
        let result = run(&args);
        assert_eq!(
            result.unwrap_err(),
            "key_setup_failed_private_details_withheld"
        );
    }

    #[test]
    fn test_private_file_rejects_missing_and_directory() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(private_file(tmp.path()).unwrap_err(), "unsafe_private_file");
        assert_eq!(
            private_file(&tmp.path().join("missing")).unwrap_err(),
            "unsafe_private_file"
        );
        let file_path = tmp.path().join("ok.txt");
        std::fs::write(&file_path, "age1").unwrap();
        #[cfg(not(unix))]
        assert!(private_file(&file_path).is_ok());
    }
}
