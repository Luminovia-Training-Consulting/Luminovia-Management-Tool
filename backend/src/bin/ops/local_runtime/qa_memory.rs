//! Disk-backed temporary root and available-memory preflight checks for local QA.
//!
//! Ported from `scripts/runtime-qa-memory.mjs` and `scripts/runtime-qa-memory.test.mjs`.

use super::{RuntimeError, RuntimeErrorKind};
use std::fs;
use std::path::{Path, PathBuf};

const GIB: u64 = 1024 * 1024 * 1024;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const TMPFS_MAGIC: u64 = 0x0102_1994;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const RAMFS_MAGIC: u64 = 0x8584_58f6;

/// Selects a writable disk-backed temporary directory with injectable filesystem probes.
pub fn local_qa_temp_root_with<FStat, FAccess>(
    preferred: &Path,
    is_linux: bool,
    mut statfs_type: FStat,
    mut access_wx: FAccess,
) -> Result<PathBuf, RuntimeError>
where
    FStat: FnMut(&Path) -> Result<u64, ()>,
    FAccess: FnMut(&Path) -> Result<(), ()>,
{
    if !is_linux {
        return Ok(preferred.to_path_buf());
    }
    let var_tmp = Path::new("/var/tmp");
    let candidates: [&Path; 2] = [preferred, var_tmp];
    for (idx, candidate) in candidates.iter().enumerate() {
        if idx == 1 && *candidate == preferred {
            continue;
        }
        let Ok(fs_type) = statfs_type(candidate) else {
            continue;
        };
        if fs_type == TMPFS_MAGIC || fs_type == RAMFS_MAGIC {
            continue;
        }
        if access_wx(candidate).is_ok() {
            return Ok(candidate.to_path_buf());
        }
    }
    Err(RuntimeError::new(
        RuntimeErrorKind::Io,
        "Portal QA needs a writable disk-backed temporary directory. Set TMPDIR to a directory on disk.",
    ))
}

/// Keep large QA copies, browser profiles and temporary caches on disk.
pub fn local_qa_temp_root() -> Result<PathBuf, RuntimeError> {
    let preferred = std::env::temp_dir();
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{Access, access, statfs};
        local_qa_temp_root_with(
            &preferred,
            true,
            |p| statfs(p).map(|s| s.f_type as u64).map_err(|_| ()),
            |p| access(p, Access::WRITE_OK | Access::EXEC_OK).map_err(|_| ()),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        local_qa_temp_root_with(&preferred, false, |_| Err(()), |_| Err(()))
    }
}

/// Parses `MemAvailable: <kb> kB` from `/proc/meminfo` text.
pub fn parse_mem_available_bytes(meminfo: &str) -> Option<u64> {
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemAvailable:") {
            let trimmed = rest.trim_start();
            let digits_len = trimmed.bytes().take_while(u8::is_ascii_digit).count();
            if digits_len == 0 {
                continue;
            }
            let after_digits = &trimmed[digits_len..];
            if after_digits.trim() == "kB"
                && let Ok(kb) = trimmed[..digits_len].parse::<u64>()
            {
                return kb.checked_mul(1024);
            }
        }
    }
    None
}

/// Evaluates effective cgroup v2 or v1 memory headroom in bytes when a finite limit is active.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn cgroup_available_bytes_in(cgroup_v2_dir: &Path, cgroup_v1_dir: &Path) -> Option<u64> {
    // Check cgroup v2 (`memory.max` + `memory.current`).
    if let Ok(max_raw) = fs::read_to_string(cgroup_v2_dir.join("memory.max")) {
        let trimmed = max_raw.trim();
        if trimmed != "max"
            && let Ok(limit) = trimmed.parse::<u64>()
            && let Ok(cur_raw) = fs::read_to_string(cgroup_v2_dir.join("memory.current"))
            && let Ok(current) = cur_raw.trim().parse::<u64>()
        {
            return Some(limit.saturating_sub(current));
        }
    }
    // Check cgroup v1 (`memory.limit_in_bytes` + `memory.usage_in_bytes`).
    if let Ok(limit_raw) = fs::read_to_string(cgroup_v1_dir.join("memory.limit_in_bytes"))
        && let Ok(limit) = limit_raw.trim().parse::<u64>()
        && limit < (1_u64 << 60)
        && let Ok(usage_raw) = fs::read_to_string(cgroup_v1_dir.join("memory.usage_in_bytes"))
        && let Ok(usage) = usage_raw.trim().parse::<u64>()
    {
        return Some(limit.saturating_sub(usage));
    }
    None
}

#[cfg(target_os = "linux")]
fn linux_cgroup_available_bytes() -> Option<u64> {
    let mut candidates = vec![PathBuf::from("/sys/fs/cgroup")];
    if let Ok(proc_cg) = fs::read_to_string("/proc/self/cgroup") {
        for line in proc_cg.lines() {
            if let Some(rel) = line.strip_prefix("0::") {
                let rel_trimmed = rel.trim().trim_start_matches('/');
                if !rel_trimmed.is_empty() {
                    let mut p = PathBuf::from("/sys/fs/cgroup");
                    for seg in rel_trimmed.split('/') {
                        if !seg.is_empty() && seg != ".." && seg != "." {
                            p.push(seg);
                            candidates.push(p.clone());
                        }
                    }
                }
            }
        }
    }
    let v1_dir = Path::new("/sys/fs/cgroup/memory");
    let mut min_avail: Option<u64> = None;
    for dir in candidates {
        if let Some(avail) = cgroup_available_bytes_in(&dir, v1_dir) {
            min_avail = Some(min_avail.map_or(avail, |m| m.min(avail)));
        }
    }
    if min_avail.is_some() {
        return min_avail;
    }
    cgroup_available_bytes_in(Path::new("/sys/fs/cgroup"), v1_dir)
}

/// Checks available host and container memory against `minimum_gib` using injectable probes.
pub fn assert_local_qa_memory_with<FRead, FAvail>(
    minimum_gib: f64,
    is_linux: bool,
    ci: Option<&str>,
    mut read_meminfo: FRead,
    mut available_in_container: FAvail,
) -> Result<(), RuntimeError>
where
    FRead: FnMut() -> Result<String, ()>,
    FAvail: FnMut() -> Option<u64>,
{
    if !is_linux || ci == Some("true") {
        return Ok(());
    }
    let host_available = read_meminfo()
        .ok()
        .and_then(|info| parse_mem_available_bytes(&info));
    let container_available = available_in_container();
    let available = match (host_available, container_available) {
        (Some(h), Some(c)) => h.min(c),
        (Some(h), None) => h,
        (None, Some(c)) => c,
        (None, None) => return Ok(()),
    };
    if (available as f64) < minimum_gib * (GIB as f64) {
        let report = if container_available == Some(available) {
            "The container allows"
        } else {
            "Linux reports"
        };
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            format!(
                "Local QA needs {minimum_gib} GiB of available memory at this stage. {report} {:.1} GiB. Wait for other heavy tasks to finish before running this check.",
                (available as f64) / (GIB as f64)
            ),
        ));
    }
    Ok(())
}

/// Stop local QA before starting additional workers or Docker services under pressure.
pub fn assert_local_qa_memory(minimum_gib: f64) -> Result<(), RuntimeError> {
    let ci = std::env::var("CI").ok();
    #[cfg(target_os = "linux")]
    {
        assert_local_qa_memory_with(
            minimum_gib,
            true,
            ci.as_deref(),
            || fs::read_to_string("/proc/meminfo").map_err(|_| ()),
            linux_cgroup_available_bytes,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        assert_local_qa_memory_with(minimum_gib, false, ci.as_deref(), || Err(()), || None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_linux_qa_places_snapshots_and_browser_temporaries_on_disk() {
        let statfs = |candidate: &Path| {
            if candidate == Path::new("/ram") {
                Ok(TMPFS_MAGIC)
            } else {
                Ok(0xef53)
            }
        };
        assert_eq!(
            local_qa_temp_root_with(Path::new("/ram"), true, statfs, |_| Ok(())).unwrap(),
            PathBuf::from("/var/tmp")
        );
        assert_eq!(
            local_qa_temp_root_with(Path::new("/qa-disk"), true, statfs, |_| Ok(())).unwrap(),
            PathBuf::from("/qa-disk")
        );
        let err =
            local_qa_temp_root_with(Path::new("/ram"), true, statfs, |_| Err(())).unwrap_err();
        assert!(err.message.contains("disk-backed temporary directory"));
    }

    #[test]
    fn local_preflight_rejects_insufficient_host_memory_and_preserves_ci_or_unreported_hosts() {
        let low = || Ok("MemTotal: 32000000 kB\nMemAvailable: 2097152 kB\n".to_owned());
        let err = assert_local_qa_memory_with(3.0, true, Some(""), low, || None).unwrap_err();
        assert!(
            err.message.contains("Linux reports 2.0 GiB"),
            "{}",
            err.message
        );
        assert!(assert_local_qa_memory_with(1.5, true, Some(""), low, || None).is_ok());
        assert!(assert_local_qa_memory_with(3.0, true, Some("true"), low, || None).is_ok());
        assert!(assert_local_qa_memory_with(3.0, false, Some(""), low, || None).is_ok());
        assert!(
            assert_local_qa_memory_with(3.0, true, Some(""), || Ok(String::new()), || None).is_ok()
        );
    }

    #[test]
    fn local_preflight_respects_lower_cgroup_limit_and_permits_exact_boundary() {
        let ok_host = || Ok("MemAvailable: 6291456 kB\n".to_owned());
        let cgroup_2g = || Some(2 * GIB);
        let err = assert_local_qa_memory_with(3.0, true, Some(""), ok_host, cgroup_2g).unwrap_err();
        assert!(
            err.message.contains("The container allows 2.0 GiB"),
            "{}",
            err.message
        );
        assert!(assert_local_qa_memory_with(2.0, true, Some(""), ok_host, cgroup_2g).is_ok());
        let low_host_err = assert_local_qa_memory_with(
            2.0,
            true,
            Some(""),
            || Ok("MemAvailable: 1048576 kB\n".to_owned()),
            cgroup_2g,
        )
        .unwrap_err();
        assert!(low_host_err.message.contains("Linux reports 1.0 GiB"));
        assert!(
            assert_local_qa_memory_with(3.0, true, Some("true"), ok_host, || {
                panic!("CI must not read the cgroup");
            })
            .is_ok()
        );
    }

    #[test]
    fn local_preflight_catches_exhausted_cgroup_memory_without_proc_view() {
        let err =
            assert_local_qa_memory_with(1.0, true, Some(""), || Err(()), || Some(0)).unwrap_err();
        assert!(err.message.contains("The container allows 0.0 GiB"));
    }

    #[test]
    fn cgroup_available_bytes_reads_v2_and_v1_hierarchies() {
        let dir = tempfile::tempdir().unwrap();
        let v2 = dir.path().join("v2");
        let v1 = dir.path().join("v1");
        fs::create_dir_all(&v2).unwrap();
        fs::create_dir_all(&v1).unwrap();
        fs::write(v2.join("memory.max"), "max\n").unwrap();
        assert_eq!(cgroup_available_bytes_in(&v2, &v1), None);

        fs::write(v2.join("memory.max"), "4096\n").unwrap();
        fs::write(v2.join("memory.current"), "1096\n").unwrap();
        assert_eq!(cgroup_available_bytes_in(&v2, &v1), Some(3000));
    }
}
