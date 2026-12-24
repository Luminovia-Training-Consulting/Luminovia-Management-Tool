//! Bounded concurrency, snapshot filtering, and QA host temp/memory guards.
//!
//! Ported from:
//! - `scripts/testing/run-bounded.mjs`
//! - `scripts/runtime-snapshot.mjs`
//! - `scripts/runtime-qa-memory.mjs`

use std::fs;
#[cfg(test)]
use std::future::Future;
use std::path::{Component, Path, PathBuf};
#[cfg(test)]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[cfg(test)]
use tokio::sync::{Mutex, Semaphore};
#[cfg(test)]
use tokio::task::JoinSet;

#[cfg(target_os = "linux")]
const GIB: u64 = 1024 * 1024 * 1024;

/// Runs independent tasks with bounded concurrency, stopping scheduling on first failure.
#[cfg(test)]
pub async fn run_bounded<T, F, Fut>(items: Vec<T>, limit: usize, op: F) -> Result<(), String>
where
    T: Send + 'static,
    F: Fn(T) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), String>> + Send,
{
    if limit == 0 {
        return Err("A positive integer concurrency limit is required.".to_owned());
    }
    let semaphore = Arc::new(Semaphore::new(limit));
    let failed = Arc::new(AtomicBool::new(false));
    let first_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let op = Arc::new(op);
    let mut set = JoinSet::new();

    for item in items {
        if failed.load(Ordering::Acquire) {
            break;
        }
        let Ok(permit) = semaphore.clone().acquire_owned().await else {
            break;
        };
        if failed.load(Ordering::Acquire) {
            drop(permit);
            break;
        }
        let failed = failed.clone();
        let first_error = first_error.clone();
        let op = op.clone();
        set.spawn(async move {
            let _permit = permit;
            if failed.load(Ordering::Acquire) {
                return;
            }
            if let Err(err) = op(item).await
                && !failed.swap(true, Ordering::AcqRel)
            {
                *first_error.lock().await = Some(err);
            }
        });
    }

    while let Some(joined) = set.join_next().await {
        if let Err(err) = joined
            && !failed.swap(true, Ordering::AcqRel)
        {
            *first_error.lock().await = Some(err.to_string());
        }
    }

    if let Some(err) = first_error.lock().await.take() {
        return Err(err);
    }
    Ok(())
}

/// Filters source paths when creating disposable QA or preview snapshots.
pub fn runtime_snapshot_source(source: &Path, source_root: &Path) -> bool {
    let Ok(rel) = source.strip_prefix(source_root) else {
        return false;
    };
    if rel.as_os_str().is_empty() {
        return true;
    }
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(os) => {
                let Some(s) = os.to_str() else {
                    return false;
                };
                parts.push(s);
            }
            _ => return false,
        }
    }
    for &part in &parts {
        if matches!(
            part,
            ".git"
                | ".local"
                | ".nuxt"
                | ".output"
                | ".theme"
                | "node_modules"
                | "dist"
                | "coverage"
                | "test-results"
                | "playwright-report"
                | "target"
                | "__pycache__"
        ) || (part.starts_with(".env") && part != ".env.example")
            || part.starts_with(".nuxt-")
            || part.ends_with(".tsbuildinfo")
            || part.ends_with(".pyc")
        {
            return false;
        }
    }
    if parts.first().copied() == Some("supabase")
        && parts
            .get(1)
            .is_some_and(|p| matches!(*p, ".temp" | ".branches"))
    {
        return false;
    }
    if parts.first().copied() == Some("deploy")
        && parts.get(1).copied() == Some("hostinger")
        && (parts.iter().skip(2).any(|&p| p == "private" || p == "site")
            || parts.last().is_some_and(|p| p.ends_with(".env")))
    {
        return false;
    }
    fs::symlink_metadata(source).is_ok_and(|m| !m.file_type().is_symlink())
}

/// Returns a disk-backed temporary root on Linux (avoiding tmpfs/ramfs).
pub fn local_qa_temp_root() -> Result<PathBuf, String> {
    let preferred = std::env::temp_dir();
    #[cfg(not(target_os = "linux"))]
    {
        Ok(preferred)
    }
    #[cfg(target_os = "linux")]
    {
        const TMPFS_MAGIC: i64 = 0x0102_1994;
        const RAMFS_MAGIC: i64 = 0x8584_58f6;
        let var_tmp = PathBuf::from("/var/tmp");
        let candidates = if preferred == var_tmp {
            vec![preferred]
        } else {
            vec![preferred, var_tmp]
        };
        for candidate in candidates {
            let Ok(stat) = rustix::fs::statfs(&candidate) else {
                continue;
            };
            if stat.f_type == TMPFS_MAGIC || stat.f_type == RAMFS_MAGIC {
                continue;
            }
            if rustix::fs::access(
                &candidate,
                rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK,
            )
            .is_ok()
            {
                return Ok(candidate);
            }
        }
        Err(
            "Portal QA needs a writable disk-backed temporary directory. Set TMPDIR to a directory on disk."
                .to_owned(),
        )
    }
}

/// Ensures sufficient available Linux memory before launching heavy local QA stages.
pub fn assert_local_qa_memory(minimum_gib: u64) -> Result<(), String> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = minimum_gib;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var("CI").ok().as_deref() == Some("true") {
            return Ok(());
        }
        let mut host_available: Option<u64> = None;
        if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
            for line in meminfo.lines() {
                if let Some(rest) = line.strip_prefix("MemAvailable:")
                    && let Some(kb_str) = rest.trim().strip_suffix(" kB")
                    && let Ok(kb) = kb_str.trim().parse::<u64>()
                {
                    host_available = Some(kb.saturating_mul(1024));
                    break;
                }
            }
        }
        let mut container_available: Option<u64> = None;
        if let Ok(max_raw) = fs::read_to_string("/sys/fs/cgroup/memory.max")
            && let Ok(limit) = max_raw.trim().parse::<u64>()
            && let Ok(cur_raw) = fs::read_to_string("/sys/fs/cgroup/memory.current")
            && let Ok(current) = cur_raw.trim().parse::<u64>()
        {
            container_available = Some(limit.saturating_sub(current));
        }

        let available = match (host_available, container_available) {
            (Some(h), Some(c)) => Some(h.min(c)),
            (h, c) => h.or(c),
        };
        if let Some(avail) = available
            && avail < minimum_gib.saturating_mul(GIB)
        {
            let source = if container_available == Some(avail) {
                "The container allows"
            } else {
                "Linux reports"
            };
            let gib_str = format!("{:.1}", avail as f64 / GIB as f64);
            return Err(format!(
                "Local QA needs {minimum_gib} GiB of available memory at this stage. {source} {gib_str} GiB. Wait for other heavy tasks to finish before running this check."
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn run_bounded_respects_limit_and_stops_on_failure() {
        let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let max_seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        run_bounded(vec![0, 1, 2, 3, 4, 5], 2, {
            let active = active.clone();
            let max_seen = max_seen.clone();
            move |_| {
                let active = active.clone();
                let max_seen = max_seen.clone();
                async move {
                    let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_seen.fetch_max(cur, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    active.fetch_sub(1, Ordering::SeqCst);
                    Ok(())
                }
            }
        })
        .await
        .unwrap();
        assert!(max_seen.load(Ordering::SeqCst) <= 2);

        let err = run_bounded(vec![0, 1, 2], 1, |i| async move {
            if i == 0 {
                Err("boom".to_owned())
            } else {
                Ok(())
            }
        })
        .await
        .unwrap_err();
        assert_eq!(err, "boom");
        assert!(
            run_bounded(Vec::<usize>::new(), 0, |_| async { Ok(()) })
                .await
                .is_err()
        );
    }

    #[test]
    fn snapshot_filter_excludes_secrets_and_generated_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/app.ts"), "export {};").unwrap();
        fs::write(root.join(".env.example"), "X=1").unwrap();
        fs::write(root.join(".env.local"), "SECRET=1").unwrap();
        fs::create_dir_all(root.join("deploy/hostinger/private")).unwrap();
        fs::write(root.join("deploy/hostinger/private/key.pem"), "k").unwrap();

        fs::create_dir_all(root.join("backend/target/debug")).unwrap();
        fs::write(root.join("backend/target/debug/bin"), "b").unwrap();

        assert!(runtime_snapshot_source(&root.join("src/app.ts"), root));
        assert!(runtime_snapshot_source(&root.join(".env.example"), root));
        assert!(!runtime_snapshot_source(&root.join(".env.local"), root));
        assert!(!runtime_snapshot_source(
            &root.join("deploy/hostinger/private/key.pem"),
            root
        ));
        assert!(!runtime_snapshot_source(
            &root.join("backend/target/debug/bin"),
            root
        ));
    }
}
