//! Host commands are fixed executables without shell expansion or inherited
//! Docker contexts. Never capture engine diagnostics or buffer a row stream.
use super::Fingerprint;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};
const ERROR: &str = "postgres_preflight_process_failed";
const LIMIT: u64 = 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

async fn read(stdout: impl AsyncRead + Unpin, fingerprint: bool) -> Result<String> {
    if fingerprint {
        let mut stream = BufReader::new(stdout);
        let mut hash = Fingerprint::default();
        let mut line = Vec::with_capacity(80);
        loop {
            line.clear();
            if (&mut stream)
                .take(80)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| ERROR)?
                == 0
            {
                return hash.finish();
            }
            hash.record(&line)?;
        }
    }
    let mut out = String::new();
    if stdout
        .take(LIMIT + 1)
        .read_to_string(&mut out)
        .await
        .map_err(|_| ERROR)?
        > LIMIT as usize
    {
        return Err(ERROR);
    }
    Ok(out.trim().to_owned())
}

async fn run(
    mut cmd: Command,
    input: Option<&str>,
    seconds: u64,
    fingerprint: bool,
) -> Result<String> {
    let mut child = cmd
        .env_clear()
        .envs([
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/root"),
            ("LC_ALL", "C"),
        ])
        .kill_on_drop(true)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ERROR)?;
    let writer = child.stdin.take();
    let reader = child.stdout.take().ok_or(ERROR)?;
    let send = async move {
        if let Some(mut writer) = writer {
            writer
                .write_all(input.ok_or(ERROR)?.as_bytes())
                .await
                .map_err(|_| ERROR)?;
        }
        Ok(())
    };
    let result = timeout(Duration::from_secs(seconds), async {
        let (_, output) = tokio::try_join!(send, read(reader, fingerprint))?;
        if !child.wait().await.map_err(|_| ERROR)?.success() {
            return Err(ERROR);
        }
        Ok(output)
    })
    .await
    .unwrap_or(Err(ERROR));
    if result.is_err() {
        let _ = child.kill().await;
    }
    result
}

fn cli() -> Command {
    let mut cmd = Command::new("/usr/bin/docker");
    cmd.arg("--host=unix:///var/run/docker.sock");
    cmd
}

#[cfg(not(test))]
pub(in crate::maintenance) async fn docker(
    args: &[&str],
    input: Option<&str>,
    seconds: u64,
) -> Result<String> {
    let mut cmd = cli();
    cmd.args(args);
    run(cmd, input, seconds, false).await
}

pub(in crate::maintenance) async fn copy(source: &Path, dest: &Path, seconds: u64) -> Result<()> {
    let mut cmd = Command::new("/usr/bin/cp");
    cmd.args(["-a", "--reflink=auto", "--"])
        .arg(source.join("."))
        .arg(dest);
    run(cmd, None, seconds, false).await.map(drop)
}

pub(super) async fn query(
    id: &str,
    database: &str,
    script: &str,
    fingerprint: bool,
) -> Result<String> {
    #[cfg(test)]
    if let Some(result) = super::fixture::query(id, database, script) {
        return result;
    }
    let mut cmd = cli();
    cmd.args(["exec","-i","-e",r"PGOPTIONS=-c default_transaction_read_only=on -c default_transaction_isolation=repeatable\ read -c search_path=pg_catalog,pg_temp -c timezone=UTC -c extra_float_digits=3",
        id,"psql","-XwqAt","-h","/var/run/postgresql","-p","5432","-U","supabase_admin","-d",database,"-v","ON_ERROR_STOP=1","-1","-f","-"]);
    run(cmd, Some(script), 150, fingerprint).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn bounded_streams_use_one_validator() {
        let sample = b"roles\nroleSettings\nmemberships\npolicies\nfunctions\ntables\nend\n";
        assert_eq!(
            read(&sample[..], true).await,
            super::super::digest(&sample[..])
        );
        assert!(read(&sample[..sample.len() - 1], true).await.is_err());
        assert!(read(tokio::io::repeat(0), true).await.is_err());
        assert!(read(tokio::io::repeat(0), false).await.is_err());
        assert!(
            run(Command::new("/usr/bin/false"), None, 2, false)
                .await
                .is_err()
        );
    }
    #[tokio::test]
    async fn copy_contents_without_a_nested_source() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        let target = tmp.path().join("target");
        std::fs::create_dir(&source).unwrap();
        std::fs::create_dir(&target).unwrap();
        std::fs::write(source.join("PG_VERSION"), b"17").unwrap();
        copy(&source, &target, 5).await.unwrap();
        std::fs::write(target.join("PG_VERSION"), b"18").unwrap();
        assert_eq!(std::fs::read(source.join("PG_VERSION")).unwrap(), b"17");
        assert!(!target.join("source").exists());
    }
}
