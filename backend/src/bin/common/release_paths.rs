//! Shared release boundary for the package planner, manifest validator and
//! activation planner. Historical updater inventories can contain a backend
//! .env.example or spaces. A newly produced package cannot contain either.
pub(crate) const MAX_PATH: usize = 250;

pub(crate) fn allowed<const NEW_PACKAGE: bool>(name: &str) -> bool {
    let site = name.starts_with("site/");
    let historical = !NEW_PACKAGE
        && (name == "scripts/mail-relay.py" || name.starts_with("supabase/functions/"));
    if !(site
        || historical
        || name.starts_with("supabase/migrations/")
        || name.starts_with("deploy/hostinger/"))
    {
        return false;
    }
    // Reject oversized input before scanning it. A UTF-16 code unit needs
    // at most three UTF-8 bytes. JS counts supplementary characters twice.
    if name.len() > MAX_PATH * 3 || name.encode_utf16().count() > MAX_PATH {
        return false;
    }
    if name
        .bytes()
        .any(|b| matches!(b, b'\\' | 0) || NEW_PACKAGE && (b <= 32 || b == 127))
    {
        return false;
    }
    name.split('/').all(|part| {
        !matches!(
            part,
            "" | "." | ".." | "private" | ".local" | ".git" | "node_modules"
        ) && (!part.starts_with(".env") || (!site && !NEW_PACKAGE && part == ".env.example"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_paths_are_anchored_and_exclude_checkout_secrets() {
        for name in [
            "site/index.html",
            "deploy/hostinger/rust/luminovia-maintenance",
            "supabase/migrations/step.sql",
            "site/example.env",
        ] {
            assert!(allowed::<true>(name) && allowed::<false>(name), "{name:?}");
        }
        for name in [
            "",
            "/site/index.html",
            "site/",
            "site//a",
            "site/./a",
            "site/../a",
            "site/a\\b",
            "site/a\0b",
            "site/.env.example",
            "site/a/.env.production",
            "deploy/hostinger/.env.local",
            "deploy/hostinger/.git/config",
            "deploy/hostinger/.local/data",
            "site/private/a",
            "site/x/node_modules/a",
            "scripts/mail-relay.py/child",
            "scripts/another.py",
            "deploy/hostingerX/script",
        ] {
            assert!(
                !allowed::<true>(name) && !allowed::<false>(name),
                "{name:?}"
            );
        }
    }

    #[test]
    fn new_builds_enforce_the_packagers_stricter_policy() {
        for name in [
            "deploy/hostinger/.env.example",
            "supabase/functions/files/index.ts",
            "scripts/mail-relay.py",
            "site/two words",
            "site/x\n",
            "site/a\x7fb",
        ] {
            assert!(allowed::<false>(name), "{name:?}");
            assert!(!allowed::<true>(name), "{name:?}");
        }
    }

    #[test]
    fn utf16_bound_matches_the_existing_updater_and_packager() {
        for suffix in ["ä", "甲", "😀"] {
            let path = format!(
                "site/{}{suffix}",
                "甲".repeat(MAX_PATH - 5 - suffix.encode_utf16().count())
            );
            assert!(allowed::<true>(&path) && allowed::<false>(&path));
            let over = path + "x";
            assert!(!allowed::<true>(&over) && !allowed::<false>(&over));
        }
    }
}
