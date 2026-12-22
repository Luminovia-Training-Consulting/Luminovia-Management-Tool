//! Bounded configuration overlay for local GitHub and PR previews.
//!
//! Ported from `scripts/runtime-github-config.mjs`.

use luminovia_backend::hex::is_lower_hex;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewConfigError(&'static str);

impl PreviewConfigError {
    #[cfg(test)]
    pub const fn message(&self) -> &'static str {
        self.0
    }
}

impl fmt::Display for PreviewConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for PreviewConfigError {}

pub fn is_valid_github_preview_project(project: &str) -> bool {
    project
        .strip_prefix("luminovia-portal-github-")
        .is_some_and(|hex| is_lower_hex(hex, 12))
}

pub fn is_valid_pr_preview_project(project: &str) -> bool {
    let Some(rest) = project.strip_prefix("luminovia-portal-pr-") else {
        return false;
    };
    let Some((num, hex)) = rest.split_once('-') else {
        return false;
    };
    !num.is_empty()
        && !num.starts_with('0')
        && num.bytes().all(|b| b.is_ascii_digit())
        && is_lower_hex(hex, 12)
}

/// Builds the loopback/project overlay for the persistent local GitHub preview.
pub fn github_preview_config(source: &str, project: &str) -> Result<String, PreviewConfigError> {
    if !is_valid_github_preview_project(project) {
        return Err(PreviewConfigError("Invalid owned GitHub preview project."));
    }
    preview_config(source, project, 10_000, 5373)
}

/// Builds the loopback/project overlay for an isolated PR preview package.
pub fn pr_preview_config(source: &str, project: &str) -> Result<String, PreviewConfigError> {
    if !is_valid_pr_preview_project(project) {
        return Err(PreviewConfigError("Invalid owned PR preview project."));
    }
    preview_config(source, project, 3_000, 5473)
}

fn parse_port_line(line: &str) -> Option<(&str, u32)> {
    let (key_raw, rest) = line.split_once('=')?;
    let key = key_raw.trim_end();
    if !matches!(key, "port" | "shadow_port" | "inspector_port") {
        return None;
    }
    let rest_trimmed = rest.trim_start();
    let digits_len = rest_trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits_len == 0 {
        return None;
    }
    let after = rest_trimmed[digits_len..].trim_start();
    if !after.is_empty() && !after.starts_with('#') {
        return None;
    }
    let value = rest_trimmed[..digits_len].parse::<u32>().ok()?;
    Some((key, value))
}

fn extract_quoted_value(rhs: &str) -> Option<&str> {
    let first = rhs.find('"')?;
    let after = &rhs[first + 1..];
    let second = after.find('"')?;
    Some(&after[..second])
}

fn preview_config(
    source: &str,
    project: &str,
    offset: u32,
    site_port: u16,
) -> Result<String, PreviewConfigError> {
    let mut section = String::new();
    let mut project_count = 0usize;
    let mut site_count = 0usize;
    let mut out = Vec::new();

    for line in source.split('\n') {
        if let Some(rest) = line.strip_prefix('[')
            && let Some(end) = rest.find(']')
        {
            section = rest[..end].to_owned();
        }
        if let Some(after_key) = line.strip_prefix("project_id")
            && after_key.trim_start().starts_with('=')
        {
            project_count += 1;
            out.push(format!("project_id = \"{project}\""));
            continue;
        }
        if let Some((key, value)) = parse_port_line(line) {
            if key == "inspector_port" {
                out.push(format!("{key} = {}", 54383 + offset));
            } else if !(54300..=54399).contains(&value) {
                return Err(PreviewConfigError(
                    "Unknown local port layout; preview source needs review.",
                ));
            } else {
                out.push(format!("{key} = {}", value + offset));
            }
            continue;
        }
        if section == "auth"
            && let Some(after_key) = line.strip_prefix("site_url")
            && let Some(rhs) = after_key.trim_start().strip_prefix('=')
        {
            let value = extract_quoted_value(rhs);
            if value != Some("http://127.0.0.1:5173") {
                return Err(PreviewConfigError(
                    "Unexpected Auth origin; preview source needs review.",
                ));
            }
            site_count += 1;
            out.push(format!("site_url = \"http://127.0.0.1:{site_port}\""));
            continue;
        }
        if section == "auth"
            && let Some(after_key) = line.strip_prefix("additional_redirect_urls")
            && after_key.trim_start().starts_with('=')
        {
            out.push(format!(
                "additional_redirect_urls = [\"http://127.0.0.1:{site_port}/auth/callback\", \"http://localhost:{site_port}/auth/callback\"]"
            ));
            continue;
        }
        out.push(line.to_owned());
    }

    if project_count != 1 || site_count != 1 {
        return Err(PreviewConfigError(
            "Missing unique local project/Auth origin.",
        ));
    }
    Ok(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_CONFIG: &str = r#"project_id = "luminovia-portal"
[api]
port = 54321
[db]
port = 54322
shadow_port = 54320
major_version = 17
[db.pooler]
port = 54329
[studio]
port = 54323
[inbucket]
port = 54324
[auth]
site_url = "http://127.0.0.1:5173"
additional_redirect_urls = ["http://127.0.0.1:5173/auth/callback"]
[edge_runtime]
inspector_port = 8083
"#;

    #[test]
    fn github_preview_config_isolates_loopback_ports_and_rejects_bad_inputs() {
        let result =
            github_preview_config(FIXTURE_CONFIG, "luminovia-portal-github-aabbccddeeff").unwrap();
        assert!(result.contains(r#"site_url = "http://127.0.0.1:5373""#));
        assert!(result.contains("shadow_port = 64320"));
        assert!(result.contains("port = 64321"));
        assert!(result.contains("inspector_port = 64383"));

        assert!(
            github_preview_config(FIXTURE_CONFIG, "../../other")
                .unwrap_err()
                .message()
                .contains("Invalid owned")
        );
        assert!(
            github_preview_config(
                &FIXTURE_CONFIG.replace("http://127.0.0.1:5173", "https://hosted.example.invalid"),
                "luminovia-portal-github-aabbccddeeff",
            )
            .unwrap_err()
            .message()
            .contains("Unexpected Auth")
        );
    }

    #[test]
    fn canonical_qa_and_preview_overlays_cannot_be_nested() {
        let qa = FIXTURE_CONFIG
            .replace("543", "553")
            .replace(":5173", ":5273");
        assert!(
            github_preview_config(&qa, "luminovia-portal-github-abcdef012345")
                .unwrap_err()
                .message()
                .contains("Unknown local port layout")
        );
        let preview =
            github_preview_config(FIXTURE_CONFIG, "luminovia-portal-github-abcdef012345").unwrap();
        assert!(
            github_preview_config(&preview, "luminovia-portal-github-abcdef012345")
                .unwrap_err()
                .message()
                .contains("Unknown local port layout")
        );
    }

    #[test]
    fn pr_preview_config_uses_pr_ports_and_validates_project_id() {
        let result =
            pr_preview_config(FIXTURE_CONFIG, "luminovia-portal-pr-5-aabbccddeeff").unwrap();
        assert!(result.contains("port = 57321"));
        assert!(result.contains(r#"site_url = "http://127.0.0.1:5473""#));
        assert!(pr_preview_config(FIXTURE_CONFIG, "luminovia-portal-pr-0-aabbccddeeff").is_err());
    }
}
