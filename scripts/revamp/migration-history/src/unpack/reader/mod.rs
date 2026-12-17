//! Independent Linux reader. Replication only needs ciphertext and the
//! separately supplied trust receipt. Only the drill opens an identity.
mod config;
mod replica;
#[cfg(test)]
mod tests;

use config::{Config, configured, pin_fields};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

type Result<T> = std::result::Result<T, &'static str>;
const IO: &str = "reader_io_or_metadata_failure";
const LIMIT: u64 = 1 << 20;
const INSTALL: &str = "/opt/luminovia-recovery/bin/migration-history";

fn read(path: &Path) -> Result<Value> {
    let bytes = crate::private_file::text(path, LIMIT).map_err(|_| IO)?;
    serde_json::from_str::<Value>(&bytes)
        .ok()
        .filter(Value::is_object)
        .ok_or("invalid_reader_metadata")
}

fn write(path: &Path, value: &Value) -> Result<()> {
    let parent = path.parent().ok_or(IO)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|_| IO)?;
    serde_json::to_writer(tmp.as_file_mut(), value).map_err(|_| IO)?;
    if tmp.as_file().metadata().map_err(|_| IO)?.len() > LIMIT {
        return Err("reader_metadata_too_large");
    }
    tmp.as_file().sync_all().map_err(|_| IO)?;
    tmp.persist(path).map_err(|_| IO)?;
    fs::File::open(parent)
        .and_then(|d| d.sync_all())
        .map_err(|_| IO)
}

fn now() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("system UTC clock in RFC3339 range")
}
fn timestamp(value: &Value) -> Result<OffsetDateTime> {
    value
        .as_str()
        .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
        .map(|date| date.to_offset(UtcOffset::UTC))
        .ok_or("invalid_replica_freshness_evidence")
}
fn freshness(manifest: &Value, hours: u64) -> Result<Value> {
    if !(1..=48).contains(&hours) {
        return Err("invalid_backup_freshness_limit");
    }
    let start = timestamp(&manifest["startedAt"])?;
    let end = timestamp(&manifest["completedAt"])?;
    let measured = OffsetDateTime::now_utc();
    if start > end || end > measured {
        return Err("replica_backup_future_dated_or_unordered");
    }
    let age = (measured - end).whole_seconds() as u64;
    if age > hours * 3600 {
        return Err("replica_backup_stale");
    }
    Ok(
        json!({"verifiedAt":measured.format(&Rfc3339).map_err(|_|IO)?,
        "backupCompletedAt":end.format(&Rfc3339).map_err(|_|IO)?,
        "backupAgeSeconds":age,"maxAgeHours":hours}),
    )
}
fn space(path: &Path, bytes: u64) -> Result<()> {
    super::headroom(path, bytes).map_err(|_| "reader_insufficient_disk_replicas_preserved")
}

struct Drill<'a> {
    source: &'a Path,
    identity: &'a Path,
    report: &'a Path,
    age: &'a Path,
    pin: &'a str,
}
fn restore(job: Drill<'_>) -> Result<()> {
    // Fixed reviewed service installation. No executable can be selected
    // by a ciphertext set or pin. The service bounds the complete drill.
    let exe = std::env::current_exe().map_err(|_| IO)?;
    let mut cmd = if exe == Path::new(INSTALL) {
        let checkout = Path::new("/opt/luminovia-recovery/source");
        let mut child = Command::new(checkout.join("deploy/hostinger/rust/luminovia-maintenance"));
        child.env("LUMINOVIA_INSTALLED_READER", "1");
        child
    } else {
        // Source drills only run the launcher adjacent to this reviewed build.
        let root = exe.ancestors().nth(6).ok_or(IO)?;
        if !["debug", "release"].iter().any(|mode| {
            root.join("scripts/revamp/migration-history/target")
                .join(mode)
                .join("migration-history")
                == exe
        }) {
            return Err("unrecognized_recovery_installation");
        }
        let mut child = Command::new("cargo");
        child
            .arg("run")
            .arg("--quiet")
            .arg("--locked")
            .arg("--manifest-path")
            .arg(root.join("backend/Cargo.toml"))
            .arg("--features")
            .arg("finance-db,calendar-api")
            .arg("--bin")
            .arg("luminovia-maintenance")
            .arg("--");
        child.env_remove("LUMINOVIA_INSTALLED_READER");
        child
    };
    let status = cmd
        .arg("--restore-ops")
        .arg("complete")
        .arg("--backup")
        .arg(job.source)
        .arg("--identity")
        .arg(job.identity)
        .arg("--report")
        .arg(job.report)
        .arg("--age")
        .arg(job.age)
        .arg("--manifest-sha256")
        .arg(job.pin)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| IO)?;
    if !status.success() {
        return Err("isolated_native_restore_failed");
    }
    Ok(())
}
fn drill(c: &Config, run: impl FnOnce(Drill<'_>) -> Result<()>) -> Result<Value> {
    let last = read(&c.replicas.join("verified-replica.json"))?;
    let (backup, pin) = pin_fields(&last)?;
    let source = c.replicas.join(backup);
    let manifest = super::manifest::read(&source, Some(pin)).map_err(|_| IO)?;
    freshness(&manifest, c.hours)?;
    let identity = configured(c.identity.as_deref().ok_or("reader_identity_required")?)?;
    if [&c.replicas, &c.source, &c.pin]
        .iter()
        .any(|path| identity.starts_with(path) || path.starts_with(&identity))
    {
        return Err("recovery_key_must_be_kept_separately");
    }
    crate::private_file::open_private(&identity).map_err(|_| IO)?;
    let age = c
        .age
        .as_deref()
        .map(configured)
        .transpose()?
        .unwrap_or_else(|| PathBuf::from("age"));
    let tmp = tempfile::Builder::new()
        .prefix(".drill-")
        .tempdir_in(&c.replicas)
        .map_err(|_| IO)?;
    let report = tmp.path().join("native-report.json");
    run(Drill {
        source: &source,
        identity: &identity,
        report: &report,
        age: &age,
        pin,
    })?;
    let native = read(&report)?;
    if native["status"] != "passed" {
        return Err("isolated_native_restore_evidence_missing");
    }
    let mut receipt = json!({"status":"isolated_restore_verified","backup":backup,
        "manifestSha256":pin,"checkedAt":now(),"native":native});
    write(&c.replicas.join("verified-restore.json"), &receipt)?;
    receipt.as_object_mut().ok_or(IO)?.remove("native");
    Ok(receipt)
}

fn execute(action: &str, path: &Path) -> Result<Value> {
    if action == "pin" {
        return replica::emit_pin(path);
    }
    let c = config::load(path)?;
    match action {
        "replicate" => config::operation(&c, action, replica::replicate),
        "check-fresh" => replica::check(&c),
        "drill" => config::operation(&c, action, |cfg| drill(cfg, restore)),
        _ => Err("invalid_reader_command"),
    }
}
fn command(args: &[OsString]) -> Result<Value> {
    match args {
        [cmd, flag, path, tail @ ..] if cmd == "verify" && flag == "--backup" => {
            let (pin, hours) = match tail {
                [pin_flag, pin] if pin_flag == "--manifest-sha256" => (pin, 26),
                [pin_flag, pin, age_flag, hours]
                    if pin_flag == "--manifest-sha256" && age_flag == "--max-age-hours" =>
                {
                    (
                        pin,
                        hours
                            .to_str()
                            .and_then(|s| s.parse::<u64>().ok())
                            .filter(|h| (1..=48).contains(h))
                            .ok_or("invalid_backup_freshness_limit")?,
                    )
                }
                [] => return Err("replica_manifest_pin_required"),
                _ => return Err("invalid_reader_command"),
            };
            replica::verify(
                &configured(Path::new(path))?,
                pin.to_str().ok_or("invalid_manifest_pin")?,
                hours,
            )
        }
        [action, flag, path]
            if (action == "pin" && flag == "--backup")
                || (action != "pin" && flag == "--config") =>
        {
            execute(action.to_str().unwrap_or_default(), Path::new(path))
        }
        _ => Err("invalid_reader_command"),
    }
}
pub(crate) fn run(args: &[OsString]) -> io::Result<()> {
    match command(args) {
        Ok(value) => println!("{value}"),
        Err(code) => {
            eprintln!("{}", json!({"status":"failed","errorCode":code}));
            std::process::exit(1)
        }
    }
    Ok(())
}
