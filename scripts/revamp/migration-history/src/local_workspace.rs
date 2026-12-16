//! Stage the Supabase CLI inputs in a caller-owned disposable workspace.
use migration_history::{History, write_staged};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_TEMPLATE_BYTES: usize = 8 * MAX_INPUT_BYTES;
const MAX_TEMPLATES: usize = 128;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn read_input(path: &Path) -> io::Result<Vec<u8>> {
    let bad_input = || invalid("Expected a bounded regular local Supabase input");
    let info = path.symlink_metadata()?;
    if !info.is_file() || info.len() > MAX_INPUT_BYTES as u64 {
        return Err(bad_input());
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(bad_input());
    }
    let mut bytes = Vec::new();
    file.take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_INPUT_BYTES || !path.symlink_metadata()?.is_file() {
        return Err(bad_input());
    }
    Ok(bytes)
}

fn templates(directory: &Path) -> io::Result<Vec<(OsString, Vec<u8>)>> {
    if !directory.symlink_metadata()?.is_dir() {
        return Err(invalid("Expected a local templates directory"));
    }
    let mut templates = Vec::new();
    let mut bytes = 0;
    for entry in fs::read_dir(directory)? {
        if templates.len() >= MAX_TEMPLATES {
            return Err(invalid("Too many local Supabase templates"));
        }
        let entry = entry?;
        let body = read_input(&entry.path())?;
        bytes += body.len();
        if bytes > MAX_TEMPLATE_BYTES {
            return Err(invalid("Local Supabase templates are too large"));
        }
        templates.push((entry.file_name(), body));
    }
    Ok(templates)
}

fn private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

pub(crate) fn stage(root: &Path, destination: &Path) -> io::Result<()> {
    prepare(root, destination, History::from_compact_checkout)
}

fn prepare(
    root: &Path,
    destination: &Path,
    load: fn(&Path) -> io::Result<History>,
) -> io::Result<()> {
    let source = root.join("supabase");
    if !root.symlink_metadata()?.is_dir() || !source.symlink_metadata()?.is_dir() {
        return Err(invalid("Expected a local Supabase source directory"));
    }
    let source = source.canonicalize()?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = destination
        .file_name()
        .ok_or_else(|| invalid("Expected a fresh Supabase destination directory"))?;
    if !parent.symlink_metadata()?.is_dir() {
        return Err(invalid("Expected a local Supabase destination parent"));
    }
    let parent = parent.canonicalize()?;
    if parent.starts_with(&source)
        || (cfg!(windows)
            && parent
                .ancestors()
                .any(|p| p.as_os_str().eq_ignore_ascii_case(source.as_os_str())))
    {
        return Err(invalid(
            "Supabase destination must be outside the source tree",
        ));
    }
    let destination = parent.join(name);

    let history = load(root)?;
    let config = read_input(&source.join("config.toml"))?;
    let templates = templates(&source.join("templates"))?;

    // Only a successful exclusive create gives this invocation cleanup rights.
    private_dir(&destination)?;
    let staged = (|| {
        write_staged(&destination.join("config.toml"), &config)?;
        let target_templates = destination.join("templates");
        private_dir(&target_templates)?;
        for (name, body) in templates {
            write_staged(&target_templates.join(name), &body)?;
        }

        history.materialize(&destination.join("migrations"))
    })();
    if staged.is_err() {
        let _ = fs::remove_dir_all(&destination);
    }
    staged
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    const SQL: &str = "20261213161001_first.sql";

    fn checkout() -> io::Result<tempfile::TempDir> {
        let root = tempdir()?;
        let source = root.path().join("supabase");
        fs::create_dir_all(source.join("templates"))?;
        fs::create_dir_all(source.join("migrations"))?;
        fs::write(source.join("config.toml"), "project_id = 'fixture'\n")?;
        fs::write(source.join("templates/invite.html"), "<p>Einladung</p>")?;
        fs::write(source.join("migrations").join(SQL), "-- fixture\n")?;
        Ok(root)
    }

    #[test]
    fn lost_archive_cannot_silently_stage_only_forward_files() {
        let root = checkout().unwrap();
        let workspace = tempdir().unwrap();
        let destination = workspace.path().join("supabase");
        assert!(stage(root.path(), &destination).is_err());
        assert!(!destination.exists());
    }

    fn stage_fixture(root: &Path, destination: &Path) -> io::Result<()> {
        prepare(root, destination, History::from_checkout)
    }

    #[test]
    fn stages_config_templates_and_migrations_into_fresh_destination() {
        let root = checkout().unwrap();
        let workspace = tempdir().unwrap();
        let destination = workspace.path().join("supabase");
        stage_fixture(root.path(), &destination).unwrap();
        for path in [
            "config.toml",
            "templates/invite.html",
            "migrations/20261213161001_first.sql",
        ] {
            assert_eq!(
                fs::read(destination.join(path)).unwrap(),
                fs::read(root.path().join("supabase").join(path)).unwrap(),
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for directory in ["", "templates", "migrations"] {
                assert_eq!(
                    destination
                        .join(directory)
                        .metadata()
                        .unwrap()
                        .permissions()
                        .mode()
                        & 0o777,
                    0o700
                );
            }
            for file in [
                "config.toml",
                "templates/invite.html",
                "migrations/20261213161001_first.sql",
            ] {
                assert_eq!(
                    destination
                        .join(file)
                        .metadata()
                        .unwrap()
                        .permissions()
                        .mode()
                        & 0o777,
                    0o600
                );
            }
        }
        assert!(stage_fixture(root.path(), &destination).is_err());
        assert_eq!(
            fs::read_to_string(destination.join("config.toml")).unwrap(),
            "project_id = 'fixture'\n"
        );
    }

    #[test]
    fn refuses_oversized_templates_and_source_destinations_before_writing() {
        let root = checkout().unwrap();
        let source = root.path().join("supabase");
        let nested = source.join("migrations/staged");
        assert!(stage_fixture(root.path(), &nested).is_err());
        assert!(!nested.exists());
        let file = File::create(source.join("templates/oversized.html")).unwrap();
        file.set_len(MAX_INPUT_BYTES as u64 + 1).unwrap();
        let workspace = tempdir().unwrap();
        let destination = workspace.path().join("supabase");
        assert!(stage_fixture(root.path(), &destination).is_err());
        assert!(!destination.exists());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_inputs_and_preserves_a_preexisting_destination_link() {
        use std::os::unix::fs::symlink;
        let root = checkout().unwrap();
        let source = root.path().join("supabase");
        let workspace = tempdir().unwrap();
        let destination = workspace.path().join("supabase");
        let source_alias = workspace.path().join("source-alias");
        symlink(&source, &source_alias).unwrap();
        let nested = source_alias.join("migrations/another_stage");
        assert!(stage_fixture(root.path(), &nested).is_err());
        assert!(!nested.exists());
        symlink(&source, &destination).unwrap();
        assert!(stage_fixture(root.path(), &destination).is_err());
        assert_eq!(fs::read_link(&destination).unwrap(), source);
        fs::remove_file(&destination).unwrap();
        symlink(source.join("config.toml"), source.join("templates/link")).unwrap();
        assert!(stage_fixture(root.path(), &destination).is_err());
        assert!(!destination.exists());
    }
}
