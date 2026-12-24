mod academy;
mod academy_compose;
mod academy_dao;
mod academy_operator;
mod academy_release;
mod academy_session;
mod academy_target;
mod artifacts;
mod bootstrap_dao;
mod bounded_command;
mod candidate_dao;
mod capture_dao;
mod compose;
mod database_restore;
mod extension_restore;
mod journal_dao;
mod local_workspace;
mod optional_services;
mod optional_services_dao;
mod package_history;
mod preflight_catalogue;
mod preflight_dao;
mod preflight_digest_dao;
mod preview_delta;
mod preview_policy;
mod private_file;
#[path = "../../../../backend/crates/luminovia-ops/src/maintenance/probe_queries.rs"]
mod probe_queries;
mod readiness_dao;
mod recovered_credentials;
mod release_git;
mod replay;
mod reset_dao;
mod restore_acl;
mod restore_dao;
mod restore_probe;
mod restore_settings;
mod roles_dao;
mod runtime;
mod startup_digest;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod storage_verify;
mod summary;
#[cfg(unix)]
mod unpack;
use migration_history::{History, sha256, write_new};
use std::{env, ffi::OsStr, io, path::Path};

// Paths stay in their native representation. Only the archive digest is text.
fn archive_pin(value: &OsStr) -> io::Result<&str> {
    value
        .to_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected lowercase SHA-256"))
}

/// Use the checkout pin for a repository tree, including when only the
/// archive exists. Standalone migration directories carry no implicit prefix.
fn read_sources(source: &Path) -> io::Result<(History, &Path)> {
    if let Some(parent) = source.parent()
        && let Some(base) = parent.parent()
        && source == base.join("supabase/migrations")
    {
        Ok((History::from_checkout(base)?, parent))
    } else {
        Ok((History::from_directory(source)?, source))
    }
}

fn publish_zip(directory: &Path, output: &Path) -> io::Result<()> {
    use std::{fs, io::Write};
    let source = std::path::absolute(directory)?;
    let (history, protected) = read_sources(&source)?;
    let bytes = history.portable_zip()?;
    let fingerprint = history.fingerprint();
    fs::create_dir_all(output)?;
    let dest = output.canonicalize()?;
    if !output.symlink_metadata()?.is_dir() || dest.starts_with(protected.canonicalize()?) {
        return Err(io::Error::other("invalid archive destination"));
    }
    let filename = format!("migrations-{fingerprint}.zip");
    let mut staged = tempfile::NamedTempFile::new_in(&dest)?;
    staged.write_all(&bytes)?;
    staged.as_file().sync_all()?;
    staged
        .persist(dest.join(&filename))
        .map_err(|err| err.error)?;
    println!(
        "{}",
        serde_json::json!({"count":history.count(), "fingerprint":fingerprint,
        "path":output.join(filename).to_string_lossy()})
    );
    Ok(())
}

fn tracking_state(value: &OsStr) -> io::Result<Option<bool>> {
    match value.to_str() {
        Some("tracked") => Ok(Some(true)),
        Some("absent") => Ok(Some(false)),
        Some("fixture") => Ok(None),
        _ => Err(io::Error::other("invalid archive tracking state")),
    }
}

fn main() -> io::Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.first().is_some_and(|cmd| cmd == "check-sources") {
        let revision = match &args[1..] {
            [] => Some("HEAD"),
            [flag, rev] if flag == "--revision" => rev.to_str(),
            _ => None,
        };
        match revision
            .ok_or_else(|| "usage: check-sources [--revision <commit-ish>]".to_string())
            .and_then(migration_history::sources::check)
        {
            Ok(receipt) => println!("{receipt}"),
            Err(error) => {
                eprintln!("{}", serde_json::json!({"verified":false,"error":error}));
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    let (history, pin) = match args.as_slice() {
        #[cfg(target_os = "linux")]
        [cmd, rest @ ..] if cmd == "recovery-reader" => return unpack::reader::run(rest),
        [cmd] if cmd == "install-restore-extensions" => {
            return extension_restore::isolated::install();
        }
        #[cfg(unix)]
        [cmd] if cmd == "unpack-complete" => return unpack::run(),
        [cmd] if cmd == "restore-isolated-cluster" => {
            return extension_restore::isolated::restore();
        }
        [cmd] if cmd == "restore-fixture-query" => return recovered_credentials::fixture(true),
        [cmd] if cmd == "verify-restore-fixture" => return recovered_credentials::fixture(false),
        [cmd] if cmd == "restore-credential-query" => return recovered_credentials::run(true),
        [cmd] if cmd == "verify-restored-credentials" => return recovered_credentials::run(false),
        [cmd] if cmd == "verify-recovery-image" => return runtime::recovery::check_image(),
        [cmd] if cmd == "verify-recovery-journal" => {
            println!("{}", runtime::recovery::journal(io::stdin().lock())?);
            return Ok(());
        }
        [cmd, mode] if cmd == "restore-query" && mode == "journal" => {
            print!("{}", journal_dao::stream());
            return Ok(());
        }
        [cmd, mode] if cmd == "restore-query" && (mode == "summary" || mode == "upgrade") => {
            print!("{}", restore_probe::render(mode == "upgrade"));
            return Ok(());
        }
        [cmd, root @ ..] if cmd == "restore-summary" && root.len() <= 1 => {
            let evidence =
                restore_probe::summarize(io::stdin().lock(), root.first().map(Path::new))?;
            println!("{evidence}");
            return Ok(());
        }
        [cmd, dir] if cmd == "source-files" => {
            let (history, _) = read_sources(&std::path::absolute(dir)?)?;
            return package_history::write_sources(&history);
        }
        [cmd, dir] if cmd == "source-inventory" => {
            println!(
                "{}",
                History::documentation_inventory(&std::path::absolute(dir)?)?
            );
            return Ok(());
        }
        [cmd] if cmd == "decode-prefix" => return package_history::decode_prefix(),
        [cmd, root] if cmd == "startup-digest" => {
            println!("{}", startup_digest::digest(Path::new(root))?);
            return Ok(());
        }
        [cmd, root, destination] if cmd == "stage-workspace" || cmd == "stage-migrations" => {
            let root = Path::new(root);
            let destination = Path::new(destination);
            let result = if cmd == "stage-workspace" {
                local_workspace::stage(root, destination)
            } else {
                History::from_checkout(root)?.materialize(destination)
            };
            if let Err(error) = result {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    eprintln!("destination-exists");
                    std::process::exit(2);
                }
                return Err(error);
            }
            println!("staged");
            return Ok(());
        }
        [cmd, current, previous @ ..] if cmd == "preview-delta" && previous.len() <= 1 => {
            let history = |id: &std::ffi::OsString| {
                migration_history::sources::release_history(id.to_str().unwrap_or_default())
                    .map_err(|_| io::Error::other("invalid preview migration history"))
            };
            let current_history = history(current)?;
            let previous_history = previous
                .first()
                .filter(|id| *id != current)
                .map(history)
                .transpose()?;
            let old = if previous.first() == Some(current) {
                Some(&current_history)
            } else {
                previous_history.as_ref()
            };
            match preview_delta::compare(old, &current_history) {
                Ok(report) => println!("{report}"),
                Err(reason) => {
                    eprintln!("{reason}");
                    std::process::exit(1);
                }
            }
            return Ok(());
        }
        [cmd, owner, ttl] if cmd == "bootstrap-inventory" => {
            let input = || io::Error::other("expected UTF-8 owner and JWT lifetime");
            return optional_services::bootstrap(
                owner.to_str().ok_or_else(input)?,
                ttl.to_str().ok_or_else(input)?,
            );
        }
        [cmd] if cmd == "optional-service-inventory" => return optional_services::run(),
        [cmd, ..] if cmd == "academy-fixture" || cmd == "academy-upgrade" => {
            return academy::run(&args);
        }
        [cmd, commit] if cmd == "academy-release-inventory" => {
            let commit = commit.to_str().unwrap_or_default();
            academy_release::check(&env::current_dir()?, commit)?;
            let history = migration_history::sources::release_history(commit)
                .map_err(|_| io::Error::other("academy_migration_release_history"))?;
            println!("{}", history.academy_inventory());
            return Ok(());
        }
        [cmd, root] if cmd == "academy-inventory" => {
            println!(
                "{}",
                History::from_checkout(Path::new(root))?.academy_inventory()
            );
            return Ok(());
        }
        [cmd] if cmd == "maintenance-queries" => {
            println!(
                "{}",
                serde_json::json!({
                    "journal":journal_dao::render(), "bootstrap":journal_dao::bootstrap(),
                    "roles":roles_dao::render(), "ready":readiness_dao::ready(), "size":readiness_dao::size()
                })
            );
            return Ok(());
        }
        [cmd, filename, timeout] if cmd == "maintenance-replay" => {
            use io::Read;
            let mut source = String::new();
            io::stdin()
                .lock()
                .take((32 << 20) + 1)
                .read_to_string(&mut source)?;
            let timeout = timeout
                .to_str()
                .and_then(|s| s.parse().ok())
                .unwrap_or_default();
            print!(
                "{}",
                replay::render(filename.to_str().unwrap_or_default(), &source, timeout)?
            );
            return Ok(());
        }
        [cmd, mode] if cmd == "verify-journal" => {
            return runtime::journal::check(mode.to_str().unwrap_or_default());
        }
        [cmd] if cmd == "database-summary" => {
            print!("{}", summary::render());
            return Ok(());
        }
        [cmd, root, dest, tracking] if cmd == "package-history" => {
            let manifest = package_history::stage(
                Path::new(root),
                Path::new(dest),
                tracking_state(tracking)?,
            )?;
            println!("{manifest}");
            return Ok(());
        }
        [cmd, root, dest, revision, toolchain] if cmd == "stage-rust" => {
            return runtime::owners::inputs::stage_rust(
                Path::new(root),
                Path::new(dest),
                revision.to_str().unwrap_or_default(),
                toolchain.to_str().unwrap_or_default(),
            );
        }
        [cmd, profile, rest @ ..] if cmd == "release-inputs" && rest.len() <= 1 => {
            return runtime::owners::inputs::run(
                profile.to_str().unwrap_or_default(),
                rest.first().map(Path::new),
            );
        }
        [cmd, root, profile] if cmd == "release-bootstrap" => {
            return runtime::owners::inputs::bootstrap(
                Path::new(root),
                profile.to_str().unwrap_or_default(),
            );
        }
        [cmd, root, build, tracking, mode] if cmd == "installed-sources" => {
            let tracked = tracking_state(tracking)?;
            let storage_only = match mode.to_str() {
                Some("storage") => true,
                Some("incremental") => false,
                _ => return Err(io::Error::other("invalid installed source mode")),
            };
            let receipt = runtime::installed::inspect(
                Path::new(root),
                build.to_str().unwrap_or_default(),
                tracked,
                storage_only,
            )?;
            println!("{receipt}");
            return Ok(());
        }
        [cmd, root, build] if cmd == "verify-installed-proof" => {
            // Validate both the local source boundary and the proof on the
            // prebuilt verifier, with no second process or SQL replay.
            if runtime::installed::inspect(
                Path::new(root),
                build.to_str().unwrap_or_default(),
                None,
                true,
            )
            .is_err()
            {
                return Err(io::Error::other("Unverified installed migration baseline."));
            }
            return runtime::candidate::check("installed");
        }
        [cmd, scope] if cmd == "verify-pg-proof" => {
            if let Err(error) = runtime::candidate::check(scope.to_str().unwrap_or_default()) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return Ok(());
        }
        [cmd] if cmd == "release-prefix" => return runtime::release_prefix(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        [cmd, archive, inventory, dest @ ..] if cmd == "verify-storage" && dest.len() <= 1 => {
            return storage_verify::run(
                Path::new(archive),
                Path::new(inventory),
                dest.first().map(Path::new),
            );
        }
        [cmd, variant] if cmd == "candidate-query" => {
            let query = match variant.to_str() {
                Some("capabilities") => candidate_dao::capabilities(),
                Some("one") => candidate_dao::financial_snapshot(false, false),
                Some("one-revenue") => candidate_dao::financial_snapshot(false, true),
                Some("two") => candidate_dao::financial_snapshot(true, false),
                Some("two-revenue") => candidate_dao::financial_snapshot(true, true),
                _ => return Err(io::Error::other("invalid candidate query")),
            };
            println!("{query}");
            return Ok(());
        }
        [cmd] if cmd == "reset-plan" => {
            println!("{}", reset_dao::plan());
            return Ok(());
        }
        [cmd] if cmd == "capture-plan" => {
            println!("{}", capture_dao::plan());
            return Ok(());
        }
        [cmd] if cmd == "release-targets" => return artifacts::targets(),
        [cmd] if cmd == "release-services" => return artifacts::service_blobs(),
        [cmd] if cmd == "release-artifacts" => return artifacts::manifest(),
        [cmd, profile] if cmd == "release-runtime" => return runtime::run(profile),
        [cmd, profile] if cmd == "compose" => return compose::run(profile),
        [cmd, directory, output] if cmd == "zip" => {
            return publish_zip(Path::new(directory), Path::new(output));
        }
        [cmd, root, dest @ ..]
            if (cmd == "checkout" || cmd == "maintenance-inventory") && dest.len() <= 1 =>
        {
            let history = History::from_checkout(Path::new(root))?;
            if let Some(path) = dest.first() {
                history.materialize(Path::new(path))?;
            }
            if cmd == "maintenance-inventory" {
                println!("{}", history.maintenance_inventory());
                return Ok(());
            }
            println!(
                "count={} fingerprint={} migration_inventory_sha256={}",
                history.count(),
                history.fingerprint(),
                history.migration_inventory_sha256()
            );
            return Ok(());
        }
        [cmd, src, dest] if cmd == "pack" => {
            let history = History::from_directory(Path::new(src))?;
            let bytes = history.pack()?;
            write_new(Path::new(dest), &bytes)?;
            (history, sha256(&bytes))
        }
        [cmd, archive, pin, rest @ ..] if cmd == "verify" && rest.len() <= 1 => {
            let pin = archive_pin(pin)?;
            let history = History::resolve(Path::new(archive), pin, rest.first().map(Path::new))?;
            (history, pin.to_owned())
        }
        [cmd, archive, pin, dest, rest @ ..] if cmd == "materialize" && rest.len() <= 1 => {
            let pin = archive_pin(pin)?;
            let history = History::resolve(Path::new(archive), pin, rest.first().map(Path::new))?;
            history.materialize(Path::new(dest))?;
            (history, pin.to_owned())
        }
        _ => {
            return Err(io::Error::other(
                "usage: recovery-reader verify --backup DIR --manifest-sha256 SHA256 [--max-age-hours HOURS] | recovery-reader pin --backup DIR | recovery-reader replicate|check-fresh|drill --config PATH | unpack-complete | restore-fixture-query | verify-restore-fixture | restore-credential-query | verify-restored-credentials | install-restore-extensions | restore-isolated-cluster | verify-recovery-image | verify-recovery-journal | restore-query summary|upgrade|journal | restore-summary [ROOT] | source-files DIRECTORY | source-inventory DIRECTORY | startup-digest ROOT | decode-prefix | academy-inventory ROOT | academy-release-inventory COMMIT | academy-upgrade ROOT ID EDITION RUNTIME COMMIT LICENCE PUBLIC_KEY | academy-fixture ROOT ID EDITION CONTAINER DATABASE | preview-delta COMMIT [PREVIOUS] | stage-workspace ROOT DEST | stage-migrations ROOT DEST | bootstrap-inventory OWNER JWT_SECONDS | optional-service-inventory | maintenance-queries | maintenance-replay FILENAME TIMEOUT_MS | verify-journal prefix|complete | package-history ROOT DEST tracked|absent|fixture | stage-rust ROOT NEW_DIRECTORY COMMIT TOOLCHAIN | release-inputs mixed|storage-edge|storage-edge-native-delivery|native [ROOT] | release-bootstrap ROOT mixed|5 | installed-sources ROOT BUILD tracked|absent|fixture storage|incremental | verify-installed-proof ROOT BUILD | verify-pg-proof structure|installed|candidate | database-summary | capture-plan | verify-storage ARCHIVE INVENTORY [DESTINATION] | candidate-query capabilities|one|one-revenue|two|two-revenue | reset-plan | release-prefix | release-targets | release-services | release-artifacts | release-runtime mixed|storage-edge|4|5 | compose 4|5 | zip DIRECTORY OUTPUT_DIRECTORY | check-sources [--revision REV] | checkout ROOT [NEW_DIRECTORY] | maintenance-inventory ROOT [NEW_DIRECTORY] | pack SOURCE ARCHIVE | verify ARCHIVE SHA256 [FORWARD] | materialize ARCHIVE SHA256 NEW_DIRECTORY [FORWARD]",
            ));
        }
    };
    println!(
        "archive_sha256={pin} count={} fingerprint={}",
        history.count(),
        history.fingerprint()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_pin_requires_a_canonical_digest() {
        let valid = "09abcdef".repeat(8);
        assert_eq!(archive_pin(OsStr::new(&valid)).unwrap(), valid);
        for bad in ["a".repeat(63), "A".repeat(64), "z".repeat(64)] {
            assert!(archive_pin(OsStr::new(&bad)).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn non_unicode_pin_returns_an_error() {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        assert!(archive_pin(&OsString::from_wide(&[0xd800])).is_err());
    }
}
