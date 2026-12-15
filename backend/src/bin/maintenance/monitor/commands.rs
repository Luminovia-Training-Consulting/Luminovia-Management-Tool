use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

const MAX_OUTPUT: usize = 64 * 1024;
const CONTAINER: &str = "luminovia-supabase-api-gw-1";
const INSPECT_FORMAT: &str = "{{.Id}}\n{{index .Config.Labels \"com.docker.compose.project\"}}\n{{index .Config.Labels \"com.docker.compose.service\"}}\n{{.State.Status}}\n{{if .State.Health}}{{.State.Health.Status}}{{end}}";

async fn run_bounded(program: &str, args: &[&str], duration: Duration) -> Option<(i32, Vec<u8>)> {
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let read = async move {
        let mut bytes = Vec::new();
        let mut limited = (&mut stdout).take((MAX_OUTPUT + 1) as u64);
        limited.read_to_end(&mut bytes).await.ok()?;
        (bytes.len() <= MAX_OUTPUT).then_some(bytes)
    };
    let result = timeout(duration, async {
        let (output, status) = tokio::join!(read, child.wait());
        Some((status.ok()?.code()?, output?))
    })
    .await
    .ok()??;
    Some(result)
}

pub(super) async fn updater(root: &Path, option: &str) -> super::Result<Value> {
    if !matches!(option, "--installed" | "--check") || !root.is_absolute() {
        return Err("unsafe_monitor_controller");
    }
    let controller = root.join("control/updater.py");
    let parent = controller.parent().ok_or("unsafe_monitor_controller")?;
    let parent_meta = tokio::fs::symlink_metadata(parent)
        .await
        .map_err(|_| "unsafe_monitor_controller")?;
    let meta = tokio::fs::symlink_metadata(&controller)
        .await
        .map_err(|_| "unsafe_monitor_controller")?;
    use std::os::unix::fs::MetadataExt;
    let uid = 0;
    if parent_meta.file_type().is_symlink()
        || !parent_meta.is_dir()
        || parent_meta.uid() != uid
        || parent_meta.mode() & 0o022 != 0
        || meta.file_type().is_symlink()
        || !meta.is_file()
        || meta.uid() != uid
        || meta.nlink() != 1
        || meta.mode() & 0o022 != 0
    {
        return Err("unsafe_monitor_controller");
    }
    let path = controller.to_str().ok_or("unsafe_monitor_controller")?;
    let root = root.to_str().ok_or("unsafe_monitor_controller")?;
    let Some((code, bytes)) = run_bounded(
        "/usr/bin/python3",
        &["-I", path, option, "--root", root],
        Duration::from_secs(70),
    )
    .await
    else {
        return Ok(json!({}));
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(json!({}));
    };
    let Some(object) = value.as_object() else {
        return Ok(json!({}));
    };
    if code != 0 {
        return Ok(json!({"status":"unavailable","failureCode":object.get("failureCode")}));
    }
    Ok(
        json!({"status":object.get("status"),"commit":super::commit(object.get("commit").and_then(Value::as_str))}),
    )
}

pub(super) async fn unhealthy_gateway() -> Option<String> {
    let (code, output) = run_bounded(
        "/usr/bin/docker",
        &[
            "--host",
            "unix:///var/run/docker.sock",
            "inspect",
            "--type",
            "container",
            "--format",
            INSPECT_FORMAT,
            CONTAINER,
        ],
        Duration::from_secs(10),
    )
    .await?;
    if code != 0 {
        return None;
    }
    let text = std::str::from_utf8(&output).ok()?;
    let mut lines = text.lines();
    let id = lines.next()?;
    if lines.next()? != "luminovia-supabase"
        || lines.next()? != "api-gw"
        || lines.next()? != "running"
        || lines.next()? != "unhealthy"
        || lines.next().is_some()
    {
        return None;
    }
    (id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
    .then(|| id.to_owned())
}

pub(super) async fn restart(id: &str) -> bool {
    if id.len() != 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return false;
    }
    matches!(
        run_bounded(
            "/usr/bin/docker",
            &[
                "--host",
                "unix:///var/run/docker.sock",
                "restart",
                "--time",
                "10",
                id
            ],
            Duration::from_secs(25)
        )
        .await,
        Some((0, _))
    )
}
