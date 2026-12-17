use super::*;
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const BACKUP_NAME: &str = "20260604T120000Z-000000000001";
const PARTS: [&str; 5] = [
    "catalog.json.age",
    "globals.sql.age",
    "files.tar.gz.age",
    "database-000.dump.age",
    "database-001.dump.age",
];

struct Fixture {
    _root: tempfile::TempDir,
    source: PathBuf,
    replicas: PathBuf,
    pin: PathBuf,
    backup: PathBuf,
    config: PathBuf,
}

fn private_write(path: &Path, bytes: &[u8]) {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
    file.sync_all().unwrap();
}

fn private_json(path: &Path, value: &Value) {
    private_write(path, &serde_json::to_vec(value).unwrap());
}

fn synthetic_backup(path: &Path) {
    fs::create_dir(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    let ciphertext = b"age-encryption.org/v1\nsynthetic-reader-fixture";
    let mut parts = serde_json::Map::new();
    for name in PARTS {
        private_write(&path.join(name), ciphertext);
        parts.insert(
            name.to_owned(),
            json!({
                "bytes": ciphertext.len(),
                "sha256": migration_history::sha256(ciphertext),
            }),
        );
    }
    let now = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("UTC clock formats as RFC3339");
    private_json(
        &path.join("manifest.json"),
        &json!({
            "format": "luminovia-complete-backup-v1",
            "status": "complete",
            "startedAt": now,
            "completedAt": now,
            "databaseCount": 2,
            "parts": parts,
        }),
    );
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::Builder::new()
            .prefix("reader-fixture-")
            .tempdir()
            .unwrap();
        let source = root.path().join("source");
        let replicas = root.path().join("replicas");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&replicas).unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&replicas, fs::Permissions::from_mode(0o700)).unwrap();
        let pin = root.path().join("pin.json");
        let config = root.path().join("reader.json");
        let backup = source.join(BACKUP_NAME);
        synthetic_backup(&backup);
        let fixture = Self {
            _root: root,
            source,
            replicas,
            pin,
            backup,
            config,
        };
        fixture.set_pin();
        fixture.write_config();
        fixture
    }

    fn set_pin(&self) {
        let receipt = execute("pin", &self.backup).unwrap();
        private_json(&self.pin, &receipt);
    }

    fn write_config(&self) {
        private_json(
            &self.config,
            &json!({
                "source": self.source.to_string_lossy(),
                "replicas": self.replicas.to_string_lossy(),
                "pin": self.pin.to_string_lossy(),
                "maxAgeHours": 26,
            }),
        );
    }
}

#[test]
fn pins_and_replicates_only_verified_ciphertext_then_checks_freshness_offline() {
    let fixture = Fixture::new();
    let receipt = execute("replicate", &fixture.config).unwrap();
    assert_eq!(receipt["backup"], BACKUP_NAME);
    assert_eq!(receipt["manifestSha256"].as_str().unwrap().len(), 64);
    assert_eq!(receipt["decryptionPerformed"], false);

    let replica = fixture.replicas.join(BACKUP_NAME);
    assert_eq!(
        replica.metadata().unwrap().permissions().mode() & 0o777,
        0o700
    );
    let copied: Vec<_> = fs::read_dir(&replica)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(copied.len(), PARTS.len() + 1);
    for name in PARTS {
        let part = replica.join(name);
        assert_eq!(part.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(
            fs::read(part).unwrap(),
            fs::read(fixture.backup.join(name)).unwrap()
        );
    }

    let fresh = execute("check-fresh", &fixture.config).unwrap();
    assert_eq!(fresh["backup"], BACKUP_NAME);
    assert_eq!(fresh["manifestSha256"], receipt["manifestSha256"]);

    fs::remove_dir_all(&fixture.source).unwrap();
    let idempotent = execute("replicate", &fixture.config).unwrap();
    assert_eq!(idempotent["manifestSha256"], receipt["manifestSha256"]);
    assert_eq!(
        fs::read_dir(&fixture.replicas.join(BACKUP_NAME))
            .unwrap()
            .count(),
        PARTS.len() + 1
    );
}

#[test]
fn damaged_candidate_never_replaces_the_last_verified_replica() {
    let fixture = Fixture::new();
    execute("replicate", &fixture.config).unwrap();
    let previous = fs::read(fixture.replicas.join("verified-replica.json")).unwrap();

    let candidate = fixture.source.join("20260604T120001Z-000000000002");
    synthetic_backup(&candidate);
    let receipt = execute("pin", &candidate).unwrap();
    private_json(&fixture.pin, &receipt);
    let damaged = candidate.join("globals.sql.age");
    let mut file = OpenOptions::new().append(true).open(&damaged).unwrap();
    file.write_all(b"tamper").unwrap();
    file.sync_all().unwrap();
    let result = execute("replicate", &fixture.config);
    assert!(result.is_err());
    assert_eq!(
        fs::read(fixture.replicas.join("verified-replica.json")).unwrap(),
        previous
    );
    let attempt: Value = serde_json::from_slice(
        &fs::read(fixture.replicas.join("last-replicate-attempt.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(attempt["status"], "failed");
    assert!(attempt["errorCode"].is_string());
    assert!(!fs::read_dir(&fixture.replicas).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".incoming-")
    }));
}

#[test]
fn receipt_pin_mismatch_is_rejected_without_touching_existing_replica() {
    let fixture = Fixture::new();
    execute("replicate", &fixture.config).unwrap();
    let previous = fs::read(fixture.replicas.join("verified-replica.json")).unwrap();
    let receipt = json!({"backup": BACKUP_NAME, "manifestSha256": "0".repeat(64)});
    private_json(&fixture.pin, &receipt);

    assert!(execute("replicate", &fixture.config).is_err());
    assert_eq!(
        fs::read(fixture.replicas.join("verified-replica.json")).unwrap(),
        previous
    );
}

#[test]
fn drill_uses_only_the_pinned_replica_and_keeps_last_success_on_error() {
    let f = Fixture::new();
    let pin = execute("replicate", &f.config).unwrap();
    let mut c = config::load(&f.config).unwrap();
    fs::remove_dir_all(&c.source).unwrap();
    fs::remove_file(&c.pin).unwrap();
    let identity = f.config.with_file_name("identity");
    private_write(&identity, b"synthetic");
    c.identity = Some(identity.clone());
    let receipt = config::operation(&c, "drill", |cfg| {
        drill(cfg, |job| {
            assert_eq!(job.source, c.replicas.join(BACKUP_NAME));
            assert_eq!(job.pin, pin["manifestSha256"]);
            assert_eq!(job.identity, identity);
            write(job.report, &json!({"status":"passed","databases":2}))
        })
    })
    .unwrap();
    assert_eq!(receipt["status"], "isolated_restore_verified");
    assert!(receipt.get("native").is_none());
    let evidence = c.replicas.join("verified-restore.json");
    let previous = fs::read(&evidence).unwrap();
    let failed = config::operation(&c, "drill", |cfg| {
        drill(cfg, |_| Err("isolated_native_restore_failed"))
    });
    assert_eq!(failed, Err("isolated_native_restore_failed"));
    assert_eq!(fs::read(&evidence).unwrap(), previous);
    assert_eq!(
        read(&c.replicas.join("last-drill-attempt.json")).unwrap()["status"],
        "failed"
    );
    assert!(!fs::read_dir(&c.replicas).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".drill-")
    }));
    c.identity = Some(c.replicas.join("identity"));
    assert_eq!(
        drill(&c, |_| panic!("untrusted identity reached runner")),
        Err("recovery_key_must_be_kept_separately")
    );
}

#[test]
fn storage_and_freshness_limits_fail_closed() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(
        space(tmp.path(), u64::MAX),
        Err("reader_insufficient_disk_replicas_preserved")
    );
    let t = OffsetDateTime::now_utc();
    let stamp = |h| (t + time::Duration::hours(h)).format(&Rfc3339).unwrap();
    for (start, end, hours) in [
        (-32, -31, 26),
        (-1, 1, 26),
        (-1, -2, 26),
        (-1, 0, 49),
        (-1, 0, 0),
    ] {
        assert!(
            freshness(
                &json!({"startedAt":stamp(start),"completedAt":stamp(end)}),
                hours
            )
            .is_err()
        );
    }
    assert!(timestamp(&json!("2026-01-01T10:00:00")).is_err());
}

#[test]
fn verify_requires_separate_matching_pin_and_all_parts() {
    let f = Fixture::new();
    let pin = read(&f.pin).unwrap()["manifestSha256"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut args = vec![
        "verify".into(),
        "--backup".into(),
        f.backup.clone().into_os_string(),
    ];
    assert_eq!(command(&args), Err("replica_manifest_pin_required"));
    args.extend([OsString::from("--manifest-sha256"), "bad".into()]);
    assert_eq!(command(&args), Err("invalid_manifest_pin"));
    args[4] = "0".repeat(64).into();
    assert_eq!(command(&args), Err("manifest_pin_mismatch"));
    args[4] = pin.into();
    let receipt = command(&args).unwrap();
    assert_eq!(receipt["status"], "replica_ciphertext_verified");
    assert_eq!(receipt["maxAgeHours"], 26);
    assert_eq!(receipt["decryptionPerformed"], false);
    args.extend([OsString::from("--max-age-hours"), "48".into()]);
    assert_eq!(command(&args).unwrap()["maxAgeHours"], 48);
    fs::remove_file(f.backup.join("database-001.dump.age")).unwrap();
    assert!(command(&args).is_err());
    args[0] = "replicate".into();
    assert_eq!(command(&args), Err("invalid_reader_command"));
}

#[test]
fn locks_exclude_only_the_same_operation_and_monitors_recheck_bytes() {
    let f = Fixture::new();
    let c = config::load(&f.config).unwrap();
    assert_eq!(
        execute("check-fresh", &f.config),
        Err("no_verified_replica")
    );
    config::operation(&c, "replicate", |cfg| {
        assert_eq!(
            execute("replicate", &f.config),
            Err("reader_replicate_already_running")
        );
        config::operation(cfg, "drill", |_| Ok(json!({"status":"test"})))?;
        replica::replicate(cfg)
    })
    .unwrap();
    let file = f.replicas.join(BACKUP_NAME).join("catalog.json.age");
    private_write(&file, b"broken");
    assert!(execute("check-fresh", &f.config).is_err());
    assert!(execute("replicate", &f.config).is_err());
    assert_eq!(fs::read(file).unwrap(), b"broken");
}

#[test]
fn earlier_or_equal_completion_cannot_replace_the_latest_verified_copy() {
    let f = Fixture::new();
    execute("replicate", &f.config).unwrap();
    let other = f.source.join("20260604T120001Z-000000000002");
    fs::rename(&f.backup, &other).unwrap();
    let manifest = other.join("manifest.json");
    let mut metadata = read(&manifest).unwrap();
    for offset in [0, 1] {
        let date = (timestamp(&metadata["startedAt"]).unwrap() - time::Duration::hours(offset))
            .format(&Rfc3339)
            .unwrap();
        metadata["startedAt"] = json!(date);
        metadata["completedAt"] = json!(date);
        private_json(&manifest, &metadata);
        private_json(&f.pin, &execute("pin", &other).unwrap());
        assert_eq!(
            execute("replicate", &f.config),
            Err("reader_rejects_older_backup_pin")
        );
        assert!(!f.replicas.join(other.file_name().unwrap()).exists());
    }
    let mut cfg = read(&f.config).unwrap();
    cfg["pin"] = json!(f.source.join("pin.json"));
    private_json(&f.config, &cfg);
    assert!(config::load(&f.config).is_err());
}
