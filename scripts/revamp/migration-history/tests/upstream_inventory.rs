//! Offline proof for the vendored Supabase subset and its database bootstrap.
use migration_history::sha256;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn deployment() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap()
        .join("deploy/hostinger")
}

fn tracked_upstream() -> BTreeSet<String> {
    let output = Command::new("git")
        .args(["ls-files", "-z", "--", "."])
        .current_dir(deployment().join("supabase/upstream"))
        .output()
        .expect("Git checkout required");
    assert!(output.status.success(), "cannot enumerate vendored files");
    String::from_utf8(output.stdout)
        .unwrap()
        .split_terminator('\0')
        .map(str::to_owned)
        .collect()
}

#[test]
fn vendored_bytes_match_provenance() {
    let base = deployment().join("supabase");
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(base.join("upstream-provenance.json")).unwrap()).unwrap();
    let digests = manifest["sha256"].as_object().unwrap();
    let excluded: BTreeSet<_> = manifest["excluded_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    assert_eq!(
        excluded,
        BTreeSet::from([
            "dev/data.sql",
            "dev/docker-compose.dev.yml",
            "reset.sh",
            "volumes/db/init/data.sql",
            "volumes/snippets/.gitkeep",
            "volumes/storage/.gitkeep"
        ])
    );
    let tracked = tracked_upstream();
    assert_eq!(
        tracked,
        digests
            .keys()
            .filter(|name| !excluded.contains(name.as_str()))
            .cloned()
            .collect(),
        "unexpected vendored files"
    );
    let local = manifest["local_sha256"].as_object().unwrap();
    // Never let an override silently replace a bootstrap script or a shell utility.
    assert_eq!(local.len(), 15, "review changed vendored files");
    for (name, value) in local {
        assert!(
            tracked.contains(name)
                && matches!(
                    Path::new(name).extension().and_then(|ext| ext.to_str()),
                    Some("md" | "yaml" | "yml" | "ts")
                ),
            "unexpected local override: {name}"
        );
        assert_ne!(value, &digests[name], "redundant local override: {name}");
    }
    for name in tracked {
        assert!(
            !name.starts_with("dev/") && name != "volumes/db/init/data.sql",
            "development input: {name}"
        );
        let file = base.join("upstream").join(&name);
        assert!(file.symlink_metadata().unwrap().is_file(), "{name}");
        assert_eq!(
            sha256(&fs::read(file).unwrap()),
            local
                .get(&name)
                .unwrap_or(&digests[&name])
                .as_str()
                .unwrap(),
            "{name}"
        );
    }
}

#[test]
fn compose_only_mounts_the_pinned_database_bootstrap() {
    const INIT: &str = "/docker-entrypoint-initdb.d";
    let inputs = tracked_upstream()
        .into_iter()
        .filter(|name| name.starts_with("volumes/db/") && name.ends_with(".sql"))
        .collect::<BTreeSet<_>>();
    assert_eq!(inputs.len(), 7, "review database bootstrap changes");
    let native_inputs = BTreeSet::from([
        "volumes/db/_supabase.sql".to_owned(),
        "volumes/db/jwt.sql".to_owned(),
        "volumes/db/realtime.sql".to_owned(),
        "volumes/db/roles.sql".to_owned(),
    ]);
    for (path, prefix) in [
        ("selfhost/compose.yml", "../supabase/upstream/"),
        ("supabase/upstream/docker-compose.yml", "./"),
        ("selfhost/compose.native.yml", ""),
        ("selfhost/compose.override.yml", ""),
    ] {
        let file = deployment().join(path);
        if path == "selfhost/compose.override.yml" && !file.exists() {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        let mut mounted = BTreeSet::new();
        let mut db = false;
        for line in text.lines() {
            let code = line.split('#').next().unwrap().trim_end();
            if code.is_empty() {
                continue;
            }
            if !code.starts_with("    ") {
                db = code == "  db:";
            }
            assert!(
                !code.contains("./dev/") && !code.contains("docker-compose.dev.yml"),
                "{path}: {line}"
            );
            if !code.contains(INIT) && !code.contains(".sql") {
                continue;
            }
            assert!(
                db && !prefix.is_empty(),
                "unexpected database input in {path}: {line}"
            );
            let mount = code
                .trim()
                .strip_prefix("- ")
                .expect("expected short bind syntax");
            let (source, target) = mount.split_once(':').unwrap();
            let name = source.strip_prefix(prefix).unwrap();
            assert!(
                target.starts_with("/docker-entrypoint-initdb.d/") && target.ends_with(".sql:Z"),
                "{target}"
            );
            assert!(mounted.insert(name.to_string()), "duplicate mount: {name}");
            assert!(
                file.parent().unwrap().join(source).is_file(),
                "{path}: {source}"
            );
        }
        if path == "selfhost/compose.yml" {
            assert!(
                mounted == inputs || mounted == native_inputs,
                "{path}: {mounted:?}"
            );
        } else if !prefix.is_empty() {
            assert_eq!(mounted, inputs, "{path}");
        }
    }
}
