//! Package only the approved KVM services. This build tool never starts a
//! candidate service or loads its code. The packager rechecks each digest
//! against the bytes it retains for the archive.
mod services;
use migration_history::sha256;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

const TARGET: &str = "x86_64-unknown-linux-gnu";
const TOOLCHAIN: &str = "1.100.1";
const FEATURES: &[&str] = &["calendar-api", "finance-db"];
const SERVICES: &[&str] = &[
    "luminovia-academy",
    "luminovia-api",
    "luminovia-maintenance",
    "luminovia-reader",
    "luminovia-updater",
    "luminovia-worker",
];
const TOOLS: &[(&str, &str)] = &[
    ("luminovia-removal-auth", "removalAuth"),
    ("luminovia-website-enquiry", "websiteEnquiry"),
    ("luminovia-notices", "notices"),
    ("luminovia-push", "pushDelivery"),
    ("luminovia-webhook", "webhook"),
];
const CHECK: &str = "luminovia-release-check";
const PROJECTIONS: &str =
    include_str!("../../../../backend/src/bin/reader/projection-inventory.json");
const MAX_BINARY: u64 = 64 * 1024 * 1024;

fn invalid() -> io::Error {
    io::Error::other("invalid native release artifact")
}
pub(super) fn targets() -> io::Result<()> {
    let names = SERVICES
        .iter()
        .copied()
        .chain(TOOLS.iter().map(|t| t.0))
        .collect::<Vec<_>>();
    let groups = json!([
        {"features":FEATURES,"names":names},
        {"features":["revamp-tools"],"names":[CHECK]}
    ]);
    let input = read_request()?;
    let standalone = input["nativeCompose"].as_bool().ok_or_else(invalid)?;
    let services = services::paths(standalone);
    serde_json::to_writer(
        io::stdout().lock(),
        &json!({"groups":groups,"services":services}),
    )?;
    Ok(())
}

fn record(dir: &Path, name: &str, group: &str) -> io::Result<Value> {
    let path = dir.join(name);
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || !(64..=MAX_BINARY).contains(&meta.len()) {
        return Err(invalid());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)?
        .take(meta.len() + 1)
        .read_to_end(&mut bytes)?;
    // ELF64, little endian, current version, ET_DYN and EM_X86_64.
    if bytes.len() as u64 != meta.len()
        || !bytes.starts_with(b"\x7fELF\x02\x01\x01")
        || bytes[16..20] != [3, 0, 62, 0]
    {
        return Err(invalid());
    }
    Ok(
        json!({"path":format!("deploy/hostinger/{group}/{name}"),"sha256":sha256(&bytes),"size":meta.len()}),
    )
}

fn digest(input: &Value, key: &str, len: usize) -> io::Result<String> {
    input[key]
        .as_str()
        .filter(|s| s.len() == len && s.bytes().all(|c| matches!(c,b'0'..=b'9'|b'a'..=b'f')))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn read_request() -> io::Result<Value> {
    bounded_request(4096)
}

fn bounded_request(limit: u64) -> io::Result<Value> {
    let mut bytes = Vec::new();
    io::stdin().lock().take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn service_blobs() -> io::Result<()> {
    // Includes JSON escaping of Git's tab and NUL separators.
    let input = bounded_request(64 * 1024)?;
    let standalone = input["nativeCompose"].as_bool().ok_or_else(invalid)?;
    let tree = input["entries"].as_str().ok_or_else(invalid)?;
    let rows = services::blobs(tree, standalone)?;
    serde_json::to_writer(io::stdout().lock(), &rows)?;
    Ok(())
}

pub(super) fn manifest() -> io::Result<()> {
    let input = read_request()?;
    if input["target"] != TARGET || input["toolchain"] != TOOLCHAIN {
        return Err(invalid());
    }
    let delivery = input["deliveryOnly"].as_bool().ok_or_else(invalid)?;
    let owners = &input["owners"];
    let schema = owners["schemaVersion"].as_u64().ok_or_else(invalid)?;
    if !matches!(schema, 1 | 2 | 4 | 5) || delivery != (schema >= 2) {
        return Err(invalid());
    }
    let expected = crate::runtime::owners::declarations(schema)?;
    if owners != &expected {
        return Err(invalid());
    }
    let mut build = json!({
        "commit":digest(&input,"commit",40)?,"sourceTree":digest(&input,"sourceTree",40)?,
        "cargoLockSha256":digest(&input,"cargoLockSha256",64)?,
        "toolchain":TOOLCHAIN,"target":TARGET,"profile":"release","features":FEATURES,
        "projections":serde_json::from_str::<Value>(PROJECTIONS)?,
        "projectionPlan":"native-projections-v1","authEvents":"auth-audit-v1",
        "scheduleOwner":"native-schedules-v2","ingress":"native-ingress-v1",
        "storageBaseline":"storage-d9d0bed6-v1","profileHandoff":"reserved-identity-v1",
        "xapiIdentity":"operator-xapi-key-v1"
    });
    build
        .as_object_mut()
        .ok_or_else(invalid)?
        .extend(expected.as_object().ok_or_else(invalid)?.clone());
    if delivery {
        build["retirementPlan"] = json!("native-delivery-v1");
    }
    let root = std::env::current_dir()?.canonicalize()?;
    let dir = root.join("target").join(TARGET).join("release");
    if dir.canonicalize()? != dir {
        return Err(invalid());
    }
    let mut files = Vec::new();
    for &service in SERVICES {
        files.push(record(&dir, service, "rust")?);
    }
    build["binaries"] = json!(files);
    for &(name, field) in TOOLS {
        let file = record(&dir, name, "finance")?;
        build[field] = file.clone();
        files.push(file);
    }
    files.push(record(&dir, CHECK, "updates")?);
    let metadata = serde_json::to_string(&build)? + "\n";
    if metadata.len() > 16384 {
        return Err(invalid());
    }
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, &json!({"metadata":metadata,"files":files}))?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn services_include_luminovia_updater_without_duplicates() {
        assert!(SERVICES.contains(&"luminovia-updater"));
        assert_eq!(
            SERVICES,
            &[
                "luminovia-academy",
                "luminovia-api",
                "luminovia-maintenance",
                "luminovia-reader",
                "luminovia-updater",
                "luminovia-worker",
            ]
        );
        let mut names = BTreeSet::new();
        for name in SERVICES
            .iter()
            .copied()
            .chain(TOOLS.iter().map(|t| t.0))
            .chain(std::iter::once(CHECK))
        {
            assert!(name.starts_with("luminovia-"), "{name}");
            assert!(names.insert(name), "duplicate binary: {name}");
        }
    }

    #[test]
    fn record_accepts_x86_64_et_dyn_updater_binary_and_rejects_invalid_headers() {
        let dir = tempfile::tempdir().unwrap();
        let mut elf = vec![0u8; 64];
        elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        elf[16..20].copy_from_slice(&[3, 0, 62, 0]);
        let bin = dir.path().join("luminovia-updater");
        fs::write(&bin, &elf).unwrap();

        let recorded = record(dir.path(), "luminovia-updater", "rust").unwrap();
        assert_eq!(
            recorded,
            json!({
                "path": "deploy/hostinger/rust/luminovia-updater",
                "sha256": sha256(&elf),
                "size": 64,
            })
        );

        let mut bad = elf;
        bad[16..20].copy_from_slice(&[2, 0, 62, 0]);
        fs::write(&bin, &bad).unwrap();
        assert!(record(dir.path(), "luminovia-updater", "rust").is_err());
    }
}
