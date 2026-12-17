//! Offline source boundary. No database or network credentials required.
use migration_history::{History, sha256};
use std::{collections::BTreeSet, fs, path::Path, process::Command};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap()
}

fn tracked() -> BTreeSet<String> {
    let out = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root())
        .output()
        .expect("Git checkout required");
    assert!(out.status.success(), "cannot inventory tracked files");
    String::from_utf8(out.stdout)
        .unwrap()
        .split_terminator('\0')
        .map(str::to_owned)
        .collect()
}

#[test]
fn loose_sql_is_confined_to_reviewed_supabase_bootstrap() {
    let files = tracked();
    let seen: BTreeSet<_> = files
        .iter()
        .map(String::as_str)
        .filter(|p| p.to_ascii_lowercase().ends_with(".sql"))
        .collect();
    let reviewed = BTreeSet::from([
        "deploy/hostinger/supabase/upstream/volumes/db/_supabase.sql",
        "deploy/hostinger/supabase/upstream/volumes/db/jwt.sql",
        "deploy/hostinger/supabase/upstream/volumes/db/logs.sql",
        "deploy/hostinger/supabase/upstream/volumes/db/pooler.sql",
        "deploy/hostinger/supabase/upstream/volumes/db/realtime.sql",
        "deploy/hostinger/supabase/upstream/volumes/db/roles.sql",
        "deploy/hostinger/supabase/upstream/volumes/db/webhooks.sql",
    ]);
    assert_eq!(
        seen, reviewed,
        "classify changed SQL files in closeout-database.md"
    );
    // A replacement body under an existing path needs the same review.
    let mut inventory = String::new();
    for path in seen {
        let file = root().join(path);
        assert!(file.symlink_metadata().unwrap().is_file(), "{path}");
        let contents = fs::read_to_string(file).unwrap().replace("\r\n", "\n");
        inventory.push_str(&format!("{path}\t{}\n", sha256(contents.as_bytes())));
    }
    assert_eq!(
        sha256(inventory.as_bytes()),
        "dcdb06cf3cb516f3c594bd67601e67326bae670b966728286b04357d4192a3ae",
        "review SQL content changes before updating the fingerprint"
    );
}

#[test]
fn archived_sources_match_committed_manifests_and_the_checkout() {
    let out = Command::new(env!("CARGO_BIN_EXE_migration-history"))
        .current_dir(root())
        .arg("check-sources")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let proof: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(proof["verified"], true);
    assert_eq!(proof["manifest_count"], 8);
    assert_eq!(proof["migration_count"], 784);
    // Verify the actual checkout too. check-sources deliberately reads HEAD.
    let loaded = History::from_checkout(root()).unwrap();
    assert_eq!(loaded.count(), 784);
    assert_eq!(
        loaded.migration_inventory_sha256(),
        "0fb36a6501960888456504782d5cae634b06ce7127e0a1099ab7e91bbe2c3f3b"
    );
    let files = tracked();
    assert!(files.contains("supabase/migration-history.gz"));
    let manifests = files
        .iter()
        .filter(|p| {
            p.starts_with("docs/architecture/revamp/") && p.ends_with("-migration-additions.tsv")
        })
        .count();
    // Seven additions in the archive and two additional historical replay records.
    assert_eq!(
        manifests, 9,
        "classify new manifests before extending the baseline"
    );
    for (revision, version, digest) in [
        (
            "e3d94c5a",
            "20261213170000",
            "f68bc133734b700864ff28cfa2e958c7a593f40fddd20aa13a854e5183dd01e3",
        ),
        (
            "0ce87acd",
            "20261213180000",
            "b464e52e0bc53e700979cbe7127147795df2f6c5b32bf0f41d343d1141129e6a",
        ),
    ] {
        let path = format!("docs/architecture/revamp/main-{revision}-migration-additions.tsv");
        assert!(files.contains(&path));
        let manifest = fs::read_to_string(root().join(path)).unwrap();
        assert_eq!(manifest.lines().count(), 2);
        let row: Vec<_> = manifest.lines().nth(1).unwrap().split('\t').collect();
        assert_eq!(row.len(), 4);
        assert_eq!((row[0], row[3]), (version, digest));
    }
}

#[test]
fn legacy_rpc_adapter_imports_cannot_expand_unreviewed() {
    let known = BTreeSet::from([
        "_shared/service-rpc.ts",
        "accounts/index.ts",
        "course-documents/index.ts",
        "files/index.ts",
        "invite-lecturer/index.ts",
        "learning-lti/index.ts",
        "mail-admin/index.ts",
    ]);
    for path in tracked() {
        let Some(rel) = path.strip_prefix("supabase/functions/") else {
            continue;
        };
        if !rel.ends_with(".ts") || rel.ends_with("_test.ts") || known.contains(rel) {
            continue;
        }
        let text = fs::read_to_string(root().join(&path)).unwrap();
        assert!(
            !text.contains("rpc-client-legacy"),
            "unexpected legacy RPC reference in {path}"
        );
    }
}

#[test]
fn summary_commands_and_consumers_share_one_reviewed_digest() {
    let run = |arg| {
        let out = Command::new(env!("CARGO_BIN_EXE_migration-history"))
            .arg(arg)
            .output()
            .unwrap();
        assert!(out.status.success(), "{arg} failed");
        out.stdout
    };
    let reset = sha256(&run("reset-plan"));
    for consumer in [
        "deploy/hostinger/reset-live.py",
        "deploy/hostinger/updates/package.mjs",
    ] {
        assert!(
            fs::read_to_string(root().join(consumer))
                .unwrap()
                .contains(&reset),
            "stale reset pin in {consumer}"
        );
    }
    let bytes = run("capture-plan");
    let release: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        release["summary"].as_str().unwrap().as_bytes(),
        run("database-summary")
    );
    let updater = fs::read_to_string(root().join("deploy/hostinger/updates/updater.py")).unwrap();
    let subset = sha256(&serde_json::to_vec(&release["updater"]).unwrap());
    assert!(updater.contains(&format!("UPDATER_PLAN_SHA256 = \"{subset}\"")));
    let digest = sha256(&bytes);
    for consumer in [
        "deploy/hostinger/backups/complete_backup.py",
        "backend/src/bin/maintenance/preflight/catalogue.rs",
        "deploy/hostinger/backups/restore_complete.mjs",
        "deploy/hostinger/updates/package.mjs",
        "scripts/revamp/migration-history/src/runtime/owners.rs",
    ] {
        let source = fs::read_to_string(root().join(consumer)).unwrap();
        assert!(source.contains(&digest), "stale hash in {consumer}");
    }
}
