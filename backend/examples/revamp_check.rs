//! Validate the eight C-01 revamp registries and their pinned evidence.
//!
//! This example is intentionally standalone: `rustc`/Cargo harnesses provide
//! `serde_json` and `sha2`; it is not wired into the production package.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::ffi::OsStr;
use std::fs::File;
#[cfg(any(windows, unix))]
use std::fs::OpenOptions;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

const REGISTRIES: [&str; 8] = [
    "requirements.json",
    "tasks.json",
    "decisions.json",
    "exceptions.json",
    "risks.json",
    "evidence.json",
    "gates.json",
    "inventory.json",
];
const MAX_REGISTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ARTIFACT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
struct Record {
    id: String,
    owner: String,
    status: String,
    dependencies: Vec<String>,
    evidence: Vec<String>,
    is_evidence: bool,
    reviewer: Option<String>,
}

fn fail(message: impl Into<String>) -> Box<dyn Error> {
    message.into().into()
}

fn required_string<'a>(
    value: &'a Value,
    key: &str,
    context: &str,
) -> Result<&'a str, Box<dyn Error>> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| fail(format!("{context}: `{key}` must be a nonempty string")))
}

fn string_array(value: &Value, key: &str, context: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let items = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| fail(format!("{context}: `{key}` must be an array")))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| {
                    fail(format!(
                        "{context}: `{key}` entries must be nonempty strings"
                    ))
                })
        })
        .collect()
}

fn valid_lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(any(windows, unix))]
fn safe_windows_component(component: &OsStr) -> bool {
    let Some(text) = component.to_str() else {
        return false;
    };
    #[cfg(unix)]
    {
        !text.is_empty()
            && text != "."
            && text != ".."
            && !text
                .chars()
                .any(|ch| ch == '/' || ch == '\\' || ch.is_control())
    }
    #[cfg(windows)]
    {
        if text.is_empty()
            || text.ends_with(' ')
            || text.ends_with('.')
            || text.chars().any(|ch| {
                ch.is_control() || matches!(ch, ':' | '<' | '>' | '"' | '|' | '?' | '*' | '\\')
            })
        {
            return false;
        }
        let stem = text.split('.').next().unwrap_or("").to_ascii_uppercase();
        !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
            && !(stem.len() == 5
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && matches!(stem.get(3..), Some("¹" | "²" | "³")))
    }
}

fn open_held(
    path: &Path,
    want_directory: bool,
    held: &mut Vec<File>,
    label: &str,
) -> Result<File, Box<dyn Error>> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x02000000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x00200000;
        // Sharing only for reads prevents cooperating Windows processes from
        // replacing, deleting, or modifying this path while its handle lives.
        let file = OpenOptions::new()
            .read(true)
            .share_mode(0x00000001)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|error| fail(format!("{label}: cannot securely open path: {error}")))?;
        let metadata = file.metadata()?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(fail(format!(
                "{label}: symlinks/reparse points are forbidden"
            )));
        }
        if (want_directory && !metadata.is_dir()) || (!want_directory && !metadata.is_file()) {
            return Err(fail(format!("{label}: unexpected file type")));
        }
        let retained = file.try_clone()?;
        held.push(retained);
        Ok(file)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)
            .map_err(|error| fail(format!("{label}: cannot securely open path: {error}")))?;
        let metadata = file.metadata()?;
        if (want_directory && !metadata.is_dir()) || (!want_directory && !metadata.is_file()) {
            return Err(fail(format!("{label}: unexpected file type")));
        }
        let retained = file.try_clone()?;
        held.push(retained);
        Ok(file)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (path, want_directory, held);
        Err(fail(format!(
            "{label}: secure traversal is unsupported on this platform"
        )))
    }
}

fn secure_root(root_arg: &Path, held: &mut Vec<File>) -> Result<PathBuf, Box<dyn Error>> {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let absolute = if root_arg.is_absolute() {
            root_arg.to_path_buf()
        } else {
            env::current_dir()?.join(root_arg)
        };
        let mut current = PathBuf::new();
        let mut saw_disk = false;
        let mut saw_root = false;
        for component in absolute.components() {
            match component {
                Component::Prefix(prefix) => {
                    if !matches!(prefix.kind(), Prefix::Disk(_)) || saw_disk {
                        return Err(fail(
                            "registry root must use a simple drive path; UNC/device/verbatim paths are rejected",
                        ));
                    }
                    current.push(prefix.as_os_str());
                    saw_disk = true;
                }
                Component::RootDir => {
                    if !saw_disk || saw_root {
                        return Err(fail("registry root has an ambiguous root component"));
                    }
                    current.push("\\");
                    saw_root = true;
                    let handle = open_held(&current, true, held, "registry volume root")?;
                    drop(handle);
                }
                Component::Normal(part) => {
                    if !saw_root {
                        return Err(fail("registry root is not absolute"));
                    }
                    if !safe_windows_component(part) {
                        return Err(fail(
                            "registry root contains a Windows ADS/device/ambiguous path component",
                        ));
                    }
                    current.push(part);
                    let handle = open_held(&current, true, held, "registry root component")?;
                    drop(handle);
                }
                Component::CurDir | Component::ParentDir => {
                    return Err(fail("registry root may not contain `.` or `..` components"));
                }
            }
        }
        if !saw_root {
            return Err(fail("registry root is not an absolute drive path"));
        }
        Ok(current)
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let absolute = if root_arg.is_absolute() {
            root_arg.to_path_buf()
        } else {
            env::current_dir()?.join(root_arg)
        };
        let mut current = open_held(Path::new("/"), true, held, "filesystem root")?;
        let mut saw_component = false;
        for component in absolute.components() {
            match component {
                Component::RootDir => {}
                Component::Normal(part) => {
                    if !safe_windows_component(part) {
                        return Err(fail("registry root contains an invalid component"));
                    }
                    let path = PathBuf::from(format!(
                        "/proc/self/fd/{}/{}",
                        current.as_raw_fd(),
                        part.to_string_lossy()
                    ));
                    current = open_held(&path, true, held, "registry root component")?;
                    saw_component = true;
                }
                Component::CurDir | Component::ParentDir | Component::Prefix(_) => {
                    return Err(fail("registry root may not contain ambiguous components"));
                }
            }
        }
        if !saw_component {
            // The filesystem root itself is a valid registry directory.
        }
        let held_fd = held
            .last()
            .expect("filesystem root handle retained")
            .as_raw_fd();
        Ok(PathBuf::from(format!("/proc/self/fd/{held_fd}")))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (root_arg, held);
        Err(fail(
            "safe held-handle traversal is unsupported on this platform",
        ))
    }
}

fn read_registry(
    root: &Path,
    filename: &str,
    source_sha: &mut Option<String>,
    held: &mut Vec<File>,
) -> Result<Vec<(Value, bool)>, Box<dyn Error>> {
    let path = root.join(filename);
    let handle = open_held(&path, false, held, filename)?;
    let mut bytes = Vec::new();
    handle
        .take(MAX_REGISTRY_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(fail(format!("{filename}: registry exceeds size limit")));
    }
    let document: Value = serde_json::from_slice(&bytes)
        .map_err(|error| fail(format!("{filename}: invalid JSON: {error}")))?;
    let context = filename.to_owned();
    if document.get("schema_version").and_then(Value::as_u64) != Some(1) {
        return Err(fail(format!("{filename}: schema_version must be 1")));
    }
    let source = required_string(&document, "source_sha", &context)?;
    if !valid_lower_hex(source, 40) {
        return Err(fail(format!(
            "{filename}: source_sha must be 40 lowercase hexadecimal characters"
        )));
    }
    match source_sha {
        Some(expected) if expected != source => {
            return Err(fail(format!(
                "{filename}: source_sha differs from the other registries"
            )));
        }
        None => *source_sha = Some(source.to_owned()),
        _ => {}
    }
    let records = document
        .get("records")
        .and_then(Value::as_array)
        .ok_or_else(|| fail(format!("{filename}: records must be an array")))?;
    if records.is_empty() && filename != "exceptions.json" {
        return Err(fail(format!(
            "{filename}: only exceptions.json may have no records"
        )));
    }
    Ok(records
        .iter()
        .cloned()
        .map(|record| (record, filename == "evidence.json"))
        .collect())
}

fn validate_artifact(
    root: &Path,
    relative: &str,
    expected_sha: &str,
    held: &mut Vec<File>,
) -> Result<(), Box<dyn Error>> {
    let rel = Path::new(relative);
    if rel.as_os_str().is_empty()
        || rel.is_absolute()
        || rel
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(fail(format!(
            "artifact `{relative}` must be a safe relative path"
        )));
    }

    #[cfg(target_os = "linux")]
    let trusted_root = PathBuf::from(format!("{}/.", root.display()));
    #[cfg(target_os = "linux")]
    let mut parent = open_held(&trusted_root, true, held, "artifact root")?;
    #[cfg(not(target_os = "linux"))]
    let mut current = root.to_path_buf();
    let component_count = rel.components().count();
    for (index, component) in rel.components().enumerate() {
        let Component::Normal(part) = component else {
            return Err(fail(format!(
                "artifact `{relative}` contains an unsafe path component"
            )));
        };
        if !safe_windows_component(part) {
            return Err(fail(format!(
                "artifact `{relative}` contains a Windows ADS/device/ambiguous component"
            )));
        }
        let is_last = index + 1 == component_count;
        #[cfg(target_os = "linux")]
        let path = {
            use std::os::fd::AsRawFd;
            PathBuf::from(format!(
                "/proc/self/fd/{}/{}",
                parent.as_raw_fd(),
                part.to_string_lossy()
            ))
        };
        #[cfg(not(target_os = "linux"))]
        let path = {
            current.push(part);
            current.clone()
        };
        let handle = open_held(
            &path,
            !is_last,
            held,
            &format!("artifact `{relative}` component"),
        )?;
        if is_last {
            let mut artifact_bytes = Vec::new();
            handle
                .take(MAX_ARTIFACT_BYTES + 1)
                .read_to_end(&mut artifact_bytes)?;
            if artifact_bytes.len() as u64 > MAX_ARTIFACT_BYTES {
                return Err(fail(format!("artifact `{relative}` exceeds size limit")));
            }
            let actual_sha = format!("{:x}", Sha256::digest(artifact_bytes));
            if actual_sha != expected_sha {
                return Err(fail(format!(
                    "artifact `{relative}` SHA-256 does not match"
                )));
            }
        } else {
            #[cfg(target_os = "linux")]
            {
                parent = handle;
            }
        }
    }
    Ok(())
}

fn validate(root_arg: &Path, require_complete: bool) -> Result<(), Box<dyn Error>> {
    let mut held = Vec::new();
    let root = secure_root(root_arg, &mut held)?;
    let mut source_sha = None;
    let mut raw = BTreeMap::<String, (Value, bool)>::new();
    for filename in REGISTRIES {
        for (value, is_evidence) in read_registry(&root, filename, &mut source_sha, &mut held)? {
            let id = required_string(&value, "id", filename)?.to_owned();
            if id.chars().any(char::is_control) {
                return Err(fail(format!(
                    "{filename}: record id contains control characters"
                )));
            }
            if raw.insert(id.clone(), (value, is_evidence)).is_some() {
                return Err(fail(format!("duplicate record id `{id}`")));
            }
        }
    }
    let pinned_sha = source_sha.ok_or_else(|| fail("no registry source_sha was found"))?;
    let mut records = BTreeMap::<String, Record>::new();
    for (id, (value, is_evidence)) in raw {
        let owner = required_string(&value, "owner", &id)?.to_owned();
        required_string(&value, "description", &id)?;
        let status = required_string(&value, "status", &id)?.to_owned();
        if !matches!(status.as_str(), "open" | "blocked" | "accepted") {
            return Err(fail(format!(
                "{id}: status must be open, blocked, or accepted"
            )));
        }
        let dependencies = string_array(&value, "dependencies", &id)?;
        let evidence = string_array(&value, "evidence", &id)?;
        let reviewer = if is_evidence {
            let artifact = required_string(&value, "artifact", &id)?;
            let sha = required_string(&value, "sha256", &id)?;
            if !valid_lower_hex(sha, 64) {
                return Err(fail(format!(
                    "{id}: sha256 must be 64 lowercase hexadecimal characters"
                )));
            }
            let reviewer = required_string(&value, "reviewer", &id)?.to_owned();
            if reviewer == owner {
                return Err(fail(format!(
                    "{id}: evidence reviewer must differ from its owner"
                )));
            }
            let tested_sha = required_string(&value, "tested_sha", &id)?;
            if !valid_lower_hex(tested_sha, 40) || tested_sha != pinned_sha {
                return Err(fail(format!(
                    "{id}: evidence tested_sha is stale or malformed"
                )));
            }
            let exit_code = value
                .get("exit_code")
                .and_then(Value::as_i64)
                .ok_or_else(|| fail(format!("{id}: exit_code must be an integer")))?;
            validate_artifact(&root, artifact, sha, &mut held)?;
            if status == "accepted" && exit_code != 0 {
                return Err(fail(format!(
                    "{id}: accepted evidence requires exit_code 0"
                )));
            }
            if status == "accepted" && tested_sha != pinned_sha {
                return Err(fail(format!(
                    "{id}: accepted evidence must be pinned to source_sha"
                )));
            }
            if !evidence.is_empty() {
                return Err(fail(format!(
                    "{id}: evidence records cannot reference evidence"
                )));
            }
            Some(reviewer)
        } else {
            None
        };
        if require_complete && status != "accepted" {
            return Err(fail(format!(
                "{id}: --require-complete requires every record to be accepted"
            )));
        }
        records.insert(
            id.clone(),
            Record {
                id,
                owner,
                status,
                dependencies,
                evidence,
                is_evidence,
                reviewer,
            },
        );
    }

    for record in records.values() {
        for dependency in &record.dependencies {
            if !records.contains_key(dependency) {
                return Err(fail(format!(
                    "{}: unresolved dependency `{dependency}`",
                    record.id
                )));
            }
        }
        for evidence_id in &record.evidence {
            let Some(evidence) = records.get(evidence_id) else {
                return Err(fail(format!(
                    "{}: unresolved evidence reference `{evidence_id}`",
                    record.id
                )));
            };
            if !evidence.is_evidence {
                return Err(fail(format!(
                    "{}: `{evidence_id}` is not an evidence record",
                    record.id
                )));
            }
            if evidence.reviewer.as_deref() == Some(record.owner.as_str()) {
                return Err(fail(format!(
                    "{evidence_id}: reviewer must differ from consumer `{}` owner",
                    record.id
                )));
            }
        }
        if record.status == "accepted" && !record.is_evidence && record.evidence.is_empty() {
            return Err(fail(format!(
                "{}: accepted records require evidence",
                record.id
            )));
        }
        if record.status == "accepted" {
            for dependency in &record.dependencies {
                if records[dependency].status != "accepted" {
                    return Err(fail(format!(
                        "{}: accepted record depends on unaccepted `{dependency}`",
                        record.id
                    )));
                }
            }
            for evidence_id in &record.evidence {
                if records[evidence_id].status != "accepted" {
                    return Err(fail(format!(
                        "{}: accepted record references unaccepted evidence `{evidence_id}`",
                        record.id
                    )));
                }
            }
        }
    }
    reject_cycles(&records)?;
    Ok(())
}

fn reject_cycles(records: &BTreeMap<String, Record>) -> Result<(), Box<dyn Error>> {
    // Iterative DFS avoids stack exhaustion on an adversarially deep graph.
    let mut visited = BTreeSet::new();
    for id in records.keys() {
        if visited.contains(id) {
            continue;
        }
        let mut active = BTreeSet::new();
        let mut stack = vec![(id.as_str(), false)];
        while let Some((current, leaving)) = stack.pop() {
            if leaving {
                active.remove(current);
                visited.insert(current.to_owned());
                continue;
            }
            if visited.contains(current) {
                continue;
            }
            if !active.insert(current.to_owned()) {
                return Err(fail(format!("dependency cycle includes `{current}`")));
            }
            stack.push((current, true));
            for dependency in &records[current].dependencies {
                if active.contains(dependency) {
                    return Err(fail(format!("dependency cycle includes `{dependency}`")));
                }
                if !visited.contains(dependency) {
                    stack.push((dependency, false));
                }
            }
        }
    }
    Ok(())
}

fn usage(program: &OsStr) -> String {
    format!(
        "usage: {} <registry-directory> [--require-complete]",
        Path::new(program).display()
    )
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    let root = args.next().ok_or_else(|| fail(usage(&program)))?;
    let option = args.next();
    let require_complete = match option.as_deref() {
        None => false,
        Some(value) if value == "--require-complete" => true,
        Some(_) => return Err(fail(usage(&program))),
    };
    if args.next().is_some() {
        return Err(fail(usage(&program)));
    }
    validate(Path::new(&root), require_complete)?;
    println!("registry validation passed");
    // Held no-delete-share handles block path replacement while validation is
    // active, but cannot freeze pre-existing writable handles or external hard
    // links to the same file. Callers must validate immutable inputs.
    eprintln!(
        "note: immutable inputs are required; pre-existing writable handles or external hard links can race validation"
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    const SOURCE: &str = "0123456789abcdef0123456789abcdef01234567";

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn record(id: &str, status: &str, dependencies: &[&str], evidence: &[&str]) -> Value {
        serde_json::json!({
            "id": id, "owner": format!("owner-{id}"), "description": "synthetic record",
            "status": status, "dependencies": dependencies, "evidence": evidence,
        })
    }

    fn make_fixture() -> Fixture {
        let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!("revamp-check-{}-{suffix}", std::process::id()));
        fs::create_dir_all(root.join("artifacts")).unwrap();
        fs::write(
            root.join("artifacts/run.log"),
            b"synthetic successful run\n",
        )
        .unwrap();
        let artifact_sha = format!("{:x}", Sha256::digest(b"synthetic successful run\n"));
        for filename in REGISTRIES {
            let records = match filename {
                "exceptions.json" => vec![],
                "evidence.json" => vec![serde_json::json!({
                    "id": "ev-1", "owner": "evidence-owner", "description": "synthetic evidence",
                    "status": "open", "dependencies": [], "evidence": [], "artifact": "artifacts/run.log",
                    "sha256": artifact_sha, "reviewer": "reviewer", "tested_sha": SOURCE, "exit_code": 0
                })],
                _ => vec![record(filename.trim_end_matches(".json"), "open", &[], &[])],
            };
            let document = serde_json::json!({ "schema_version": 1, "source_sha": SOURCE, "records": records });
            fs::write(root.join(filename), serde_json::to_vec(&document).unwrap()).unwrap();
        }
        Fixture(root)
    }

    fn document(fixture: &Fixture, filename: &str) -> Value {
        serde_json::from_slice(&fs::read(fixture.0.join(filename)).unwrap()).unwrap()
    }

    fn write_document(fixture: &Fixture, filename: &str, value: &Value) {
        fs::write(fixture.0.join(filename), serde_json::to_vec(value).unwrap()).unwrap();
    }

    fn set_evidence(fixture: &Fixture, edit: impl FnOnce(&mut Value)) {
        let mut doc = document(fixture, "evidence.json");
        edit(&mut doc["records"][0]);
        write_document(fixture, "evidence.json", &doc);
    }

    #[test]
    fn accepts_complete_valid_synthetic_registry_set() {
        let fixture = make_fixture();
        assert!(
            validate(&fixture.0, false).is_ok(),
            "{:?}",
            validate(&fixture.0, false)
        );
    }

    #[test]
    fn rejects_schema_version_duplicate_ids_and_bad_source_sha() {
        let fixture = make_fixture();
        let mut doc = document(&fixture, "requirements.json");
        doc["schema_version"] = serde_json::json!(2);
        write_document(&fixture, "requirements.json", &doc);
        assert!(validate(&fixture.0, false).is_err());

        let fixture = make_fixture();
        let mut doc = document(&fixture, "evidence.json");
        doc["records"][0]["sha256"] = serde_json::json!("Ｇ".repeat(64));
        write_document(&fixture, "evidence.json", &doc);
        assert!(validate(&fixture.0, false).is_err());

        let fixture = make_fixture();
        let mut doc = document(&fixture, "tasks.json");
        doc["records"][0]["id"] = serde_json::json!("requirements");
        write_document(&fixture, "tasks.json", &doc);
        assert!(validate(&fixture.0, false).is_err());

        let fixture = make_fixture();
        let mut doc = document(&fixture, "risks.json");
        doc["source_sha"] = serde_json::json!("ABC");
        write_document(&fixture, "risks.json", &doc);
        assert!(validate(&fixture.0, false).is_err());
    }

    #[test]
    fn rejects_dependency_cycles() {
        let fixture = make_fixture();
        let mut req = document(&fixture, "requirements.json");
        let mut task = document(&fixture, "tasks.json");
        req["records"][0]["dependencies"] = serde_json::json!(["tasks"]);
        task["records"][0]["dependencies"] = serde_json::json!(["requirements"]);
        write_document(&fixture, "requirements.json", &req);
        write_document(&fixture, "tasks.json", &task);
        assert!(
            validate(&fixture.0, false)
                .unwrap_err()
                .to_string()
                .contains("cycle")
        );
    }

    #[test]
    fn rejects_stale_hash_and_self_review_evidence() {
        let fixture = make_fixture();
        set_evidence(&fixture, |e| {
            e["tested_sha"] = serde_json::json!("f".repeat(40))
        });
        assert!(
            validate(&fixture.0, false)
                .unwrap_err()
                .to_string()
                .contains("stale")
        );

        let fixture = make_fixture();
        set_evidence(&fixture, |e| {
            e["sha256"] = serde_json::json!("0".repeat(64))
        });
        assert!(
            validate(&fixture.0, false)
                .unwrap_err()
                .to_string()
                .contains("SHA-256")
        );

        let fixture = make_fixture();
        set_evidence(&fixture, |e| e["reviewer"] = e["owner"].clone());
        assert!(
            validate(&fixture.0, false)
                .unwrap_err()
                .to_string()
                .contains("reviewer")
        );
    }

    #[test]
    fn rejects_path_traversal_and_link_components() {
        let fixture = make_fixture();
        set_evidence(&fixture, |e| {
            e["artifact"] = serde_json::json!("../outside.log")
        });
        assert!(validate(&fixture.0, false).is_err());

        let fixture = make_fixture();
        fs::remove_dir_all(fixture.0.join("artifacts")).unwrap();
        let outside = env::temp_dir().join(format!(
            "revamp-outside-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("run.log"), b"synthetic successful run\n").unwrap();
        #[cfg(windows)]
        let output = std::process::Command::new("cmd.exe")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(fixture.0.join("artifacts"))
            .arg(&outside)
            .output()
            .expect("Windows cmd.exe is required for junction fixture");
        #[cfg(windows)]
        assert!(
            output.status.success(),
            "junction fixture failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        #[cfg(target_os = "linux")]
        std::os::unix::fs::symlink(&outside, fixture.0.join("artifacts")).unwrap();
        assert!(validate(&fixture.0, false).is_err());
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn malformed_utf8_and_unicode_path_inputs_fail_without_panicking() {
        let fixture = make_fixture();
        fs::write(fixture.0.join("requirements.json"), [0xff, 0xfe]).unwrap();
        assert!(validate(&fixture.0, false).is_err());

        let fixture = make_fixture();
        set_evidence(&fixture, |e| {
            e["artifact"] = serde_json::json!("artifacts/💥.log")
        });
        assert!(validate(&fixture.0, false).is_err());

        let fixture = make_fixture();
        assert!(
            std::panic::catch_unwind(|| {
                let _ = validate_artifact(
                    &fixture.0,
                    "artifacts/COM¹.log",
                    &"0".repeat(64),
                    &mut Vec::new(),
                );
            })
            .is_ok()
        );
    }

    #[test]
    fn rejects_symlinked_registry_file() {
        #[cfg(target_os = "linux")]
        {
            let fixture = make_fixture();
            let original = fixture.0.join("requirements.json");
            let outside = env::temp_dir().join(format!(
                "revamp-registry-outside-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::rename(&original, &outside).unwrap();
            std::os::unix::fs::symlink(&outside, &original).unwrap();
            assert!(validate(&fixture.0, false).is_err());
            let _ = fs::remove_file(original);
            let _ = fs::remove_file(outside);
        }
    }

    #[test]
    fn require_complete_needs_accepted_records_and_evidence() {
        let fixture = make_fixture();
        assert!(validate(&fixture.0, true).is_err());
        set_evidence(&fixture, |e| e["status"] = serde_json::json!("accepted"));
        for filename in REGISTRIES
            .into_iter()
            .filter(|name| *name != "exceptions.json" && *name != "evidence.json")
        {
            let mut doc = document(&fixture, filename);
            doc["records"][0]["status"] = serde_json::json!("accepted");
            doc["records"][0]["evidence"] = serde_json::json!(["ev-1"]);
            write_document(&fixture, filename, &doc);
        }
        assert!(validate(&fixture.0, true).is_ok());
    }
}
