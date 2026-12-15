use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
};

const MAX_CONFIG: usize = 64 * 1024;
const MAX_STATE: usize = 4 * 1024 * 1024;
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const MAX_RANGES: usize = 28;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Course {
    pub id: String,
    pub from: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pending {
    pub configured_start: String,
    pub anchor: String,
    pub ranges: Vec<(i64, i64)>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Checkpoint {
    pub version: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    pub courses: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub pending: BTreeMap<String, Pending>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CourseList {
    courses: Vec<Course>,
}

pub(super) fn courses(path: &Path) -> Result<Vec<Course>> {
    let bytes = read(path, MAX_CONFIG)?;
    let parsed: CourseList = serde_json::from_slice(&bytes).map_err(|_| ())?;
    if parsed.courses.is_empty() || parsed.courses.len() > 32 {
        return Err(());
    }
    let mut ids = std::collections::BTreeSet::new();
    for c in &parsed.courses {
        if !uuid(&c.id) || !ids.insert(&c.id) {
            return Err(());
        }
        millis(&c.from)?;
    }
    Ok(parsed.courses)
}

pub(super) fn load(path: &Path) -> Result<Checkpoint> {
    let bytes = match read(path, MAX_STATE) {
        Ok(bytes) => bytes,
        Err(())
            if fs::symlink_metadata(path)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
        {
            return Ok(Checkpoint {
                version: 1,
                destination: None,
                courses: BTreeMap::new(),
                pending: BTreeMap::new(),
            });
        }
        Err(()) => return Err(()),
    };
    let state: Checkpoint = serde_json::from_slice(&bytes).map_err(|_| ())?;
    if state.version != 1
        || state.destination.as_ref().is_some_and(|s| {
            s.len() != 64
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
    {
        return Err(());
    }
    for (id, at) in &state.courses {
        if !uuid(id) {
            return Err(());
        }
        millis(at)?;
    }
    for (id, p) in &state.pending {
        if !uuid(id) || p.ranges.is_empty() || p.ranges.len() > MAX_RANGES {
            return Err(());
        }
        let start = millis(&p.configured_start)?;
        let anchor = millis(&p.anchor)?;
        let lower_bound = start.max(anchor.saturating_sub(HOUR));
        let upper_bound = anchor.checked_add(DAY).ok_or(())?;
        let mut prev = None;
        for (lo, hi) in &p.ranges {
            if lo >= hi || *lo < lower_bound || *hi > upper_bound || prev.is_some_and(|n| n != *lo)
            {
                return Err(());
            }
            prev = Some(*hi);
        }
        if start > anchor || p.ranges.last().is_none_or(|(_, hi)| *hi <= anchor) {
            return Err(());
        }
    }
    Ok(state)
}

pub(super) fn save(path: &Path, state: &Checkpoint) -> Result<()> {
    let encoded = serde_json::to_vec(state).map_err(|_| ())?;
    if encoded.len() >= MAX_STATE {
        return Err(());
    }
    let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("xapi-{}-{id}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|_| ())?;
    let result = (|| -> Result<()> {
        file.write_all(&encoded).map_err(|_| ())?;
        file.write_all(b"\n").map_err(|_| ())?;
        file.sync_all().map_err(|_| ())?;
        fs::rename(&tmp, path).map_err(|_| ())?;
        if let Some(parent) = path.parent() {
            fs::File::open(if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            })
            .and_then(|f| f.sync_all())
            .map_err(|_| ())?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
