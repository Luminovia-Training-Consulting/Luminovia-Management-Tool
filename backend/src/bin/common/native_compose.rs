//! Schema 5 uses a fixed Compose template. Check the first two levels before
//! packaging and again before activation. This does not evaluate arbitrary YAML.
const HEADERS: &[&str] = &[
    "name: luminovia-supabase",
    "services:",
    "  mail-relay:",
    "  db:",
    "  auth:",
    "  rest:",
    "  realtime:",
    "  storage:",
    "  api-gw:",
    "  mailpit:",
    "networks:",
    "  backend:",
    "volumes:",
    "  db-config: null",
];

pub(super) fn reviewed_layout(raw: &str) -> bool {
    if raw.contains(['\r', '\0', '\t']) || !raw.ends_with('\n') {
        return false;
    }
    // Never filter keys by their spelling. A quoted label, merged map or
    // inline service definition is still a Compose service declaration.
    raw.lines()
        .filter(|line| {
            let content = line.trim_start_matches(' ');
            !content.is_empty() && !content.starts_with('#') && !line.starts_with("    ")
        })
        .eq(HEADERS.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_reviewed_native_service_and_root_keys_are_allowed() {
        let template = format!("{}\n", HEADERS.join("\n"));
        let add = |line: &str| template.replace("  storage:", &format!("{line}\n  storage:"));
        assert!(reviewed_layout(&add("  # comment\n    image: test")));
        for extra in [
            "  hidden: {image: auxiliary}",
            "  'hidden':",
            "  custom_service:",
            "  MixedCase:",
            "  <<: *unexpected",
            "  db:",
            "services:",
            "include: [extra.yml]",
            "---",
        ] {
            assert!(!reviewed_layout(&add(extra)), "{extra}");
        }
        assert!(!reviewed_layout(&template.replace("  auth:\n", "")));
    }
}
