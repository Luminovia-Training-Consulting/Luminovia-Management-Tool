use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

const MAX_OUTPUT: usize = 64 * 1024;
const CONTAINER: &str = "luminovia-supabase-api-gw-1";
const INSPECT_FORMAT: &str = "{{.Id}}\n{{index .Config.Labels \"com.docker.compose.project\"}}\n{{index .Config.Labels \"com.docker.compose.service\"}}\n{{.State.Status}}\n{{if .State.Health}}{{.State.Health.Status}}{{end}}";

async fn docker(args: &[&str], duration: Duration) -> Option<(i32, Vec<u8>)> {
    let mut child = Command::new("/usr/bin/docker")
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

pub(super) async fn unhealthy_gateway() -> Option<String> {
    let (code, output) = docker(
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
        docker(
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
