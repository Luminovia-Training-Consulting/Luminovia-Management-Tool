//! Inspect systemd's effective command, including overrides, before retiring
//! the Python launcher. Never execute or echo the observed command line.
use std::io::{self, Read};

const LIMIT: u64 = 16 * 1024;
const INVALID: &str = "native monitor unit review required";
const BINARY: &str = "/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance";

fn approved(input: &str) -> bool {
    let (mut load, mut reload, mut command) = (None, None, None);
    for line in input.lines() {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        let slot = match key {
            "LoadState" => &mut load,
            "NeedDaemonReload" => &mut reload,
            "ExecStart" => &mut command,
            _ => return false,
        };
        if slot.replace(value).is_some() {
            return false;
        }
    }
    if reload != Some("no") {
        return false;
    }
    match (load, command) {
        (Some("not-found" | "masked"), Some("")) => true,
        (Some("loaded"), Some(value)) => {
            // A oneshot service may have several commands. Reject an appended
            // command even if the first one names the expected native binary.
            let Some(body) = value.strip_prefix("{ ").and_then(|v| v.strip_suffix(" }")) else {
                return false;
            };
            if body.contains(['{', '}']) {
                return false;
            }
            let mut fields = body.split(" ; ");
            let Some(path) = fields.next().and_then(|s| s.strip_prefix("path=")) else {
                return false;
            };
            let Some(argv) = fields.next().and_then(|s| s.strip_prefix("argv[]=")) else {
                return false;
            };
            path == BINARY
                && matches!(
                    argv.strip_prefix(BINARY),
                    Some(
                        " --deployment-monitor --once"
                            | " --deployment-monitor --once --recover-stateless"
                    )
                )
                && !fields.any(|s| s.starts_with("argv[]=") || s.starts_with("path="))
        }
        _ => false,
    }
}

pub(crate) fn verify() -> super::Result<()> {
    let mut input = String::new();
    io::stdin()
        .lock()
        .take(LIMIT + 1)
        .read_to_string(&mut input)
        .map_err(|_| INVALID)?;
    if input.len() as u64 > LIMIT || !approved(&input) {
        return Err(INVALID);
    }
    println!("native-monitor-unit-v1");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_effective_monitor_command_is_accepted() {
        let start = format!(
            "{{ path={BINARY} ; argv[]={BINARY} --deployment-monitor --once ; ignore_errors=no ; pid=0 }}"
        );
        let facts = format!("LoadState=loaded\nExecStart={start}\nNeedDaemonReload=no\n");
        assert!(approved(&facts));
        assert!(approved(
            &facts.replace("--once", "--once --recover-stateless")
        ));
        for bad in [
            facts.replace(BINARY, "/usr/bin/python3"),
            facts.replace("--once", "--status"),
            facts.replace("--once", "--once --extra"),
            facts.replace("Reload=no", "Reload=yes"),
            facts.replace(&start, &format!("{start} ; {start}")),
            format!("{facts}ExecStart="),
            facts.replace("LoadState=loaded", "LoadState=error"),
        ] {
            assert!(!approved(&bad));
        }
    }
    #[test]
    fn no_unit_requires_explicit_evidence() {
        assert!(!approved(""));
        for state in ["not-found", "masked"] {
            let facts = format!("NeedDaemonReload=no\nLoadState={state}\nExecStart=");
            assert!(approved(&facts));
            assert!(!approved(&(facts + "python3")));
        }
    }
}
