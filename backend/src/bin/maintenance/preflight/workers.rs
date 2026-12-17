use super::docker;

const WRITERS: &[&str] = &["auth", "rest", "realtime", "storage", "api-gw"];
const REFUSED: &str = "postgres_preflight_requires_stopped_writers";

fn writer_names(no_edge: bool) -> impl Iterator<Item = String> {
    WRITERS
        .iter()
        .copied()
        .chain((!no_edge).then_some("functions"))
        .map(|service| format!("luminovia-supabase-{service}-1"))
}

fn require_stopped(output: &str) -> Result<(), &'static str> {
    if output.trim() != "false" {
        return Err(REFUSED);
    }
    Ok(())
}

pub(super) async fn stopped(no_edge: bool) -> Result<(), &'static str> {
    if no_edge {
        let output = docker(
            &[
                "ps",
                "--filter",
                "name=^/luminovia-supabase-functions-1$",
                "--format",
                "{{.ID}}",
            ],
            None,
            10,
        )
        .await?;
        if !output.trim().is_empty() {
            return Err(REFUSED);
        }
        let output = docker(
            &[
                "ps",
                "--filter",
                "label=com.docker.compose.project=luminovia-supabase",
                "--filter",
                "label=com.docker.compose.service=functions",
                "--format",
                "{{.ID}}",
            ],
            None,
            10,
        )
        .await?;
        if !output.trim().is_empty() {
            return Err(REFUSED);
        }
    }
    for name in writer_names(no_edge) {
        let output = docker(
            &["inspect", "--format", "{{.State.Running}}", &name],
            None,
            10,
        )
        .await?;
        require_stopped(&output)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_set_is_fixed_and_functions_is_edge_only() {
        assert_eq!(WRITERS, ["auth", "rest", "realtime", "storage", "api-gw"]);
        assert_eq!(
            writer_names(true).collect::<Vec<_>>(),
            [
                "luminovia-supabase-auth-1",
                "luminovia-supabase-rest-1",
                "luminovia-supabase-realtime-1",
                "luminovia-supabase-storage-1",
                "luminovia-supabase-api-gw-1",
            ]
        );
        assert_eq!(
            writer_names(false).last().as_deref(),
            Some("luminovia-supabase-functions-1")
        );
        assert!(require_stopped("false\n").is_ok());
        for malformed in ["", "true", "false\ntrue"] {
            assert!(require_stopped(malformed).is_err());
        }
    }
}
