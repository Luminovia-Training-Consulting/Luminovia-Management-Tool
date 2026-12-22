//! Ported from `scripts/revamp/check-migration-sources.test.mjs`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use migration_history::{History, sha256};
use tempfile::TempDir;

const MANIFEST_NAMES: &[&str] = &[
    "migration-sources.tsv",
    "main-c83799ef-migration-additions.tsv",
    "main-26ee25ff-migration-additions.tsv",
    "main-d6a3422-migration-additions.tsv",
    "main-9e8c8a2-migration-additions.tsv",
    "main-a4580aa5-migration-additions.tsv",
    "main-dc95c03c-migration-additions.tsv",
    "main-d9d0bed6-migration-additions.tsv",
    "main-20261222-migration-additions.tsv",
    "main-e3d94c5a-migration-additions.tsv",
    "main-0ce87acd-migration-additions.tsv",
];

fn repo_checkout() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn git_ok(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn run_check_sources(dir: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_migration-history"))
        .args(["check-sources", "--revision", "HEAD"])
        .current_dir(dir)
        .output()
        .expect("run migration-history check-sources")
}

fn row(dir: &Path, version: &str, rel_path: &str) -> String {
    let oid = git_ok(dir, &["hash-object", rel_path]);
    let digest = sha256(&fs::read(dir.join(rel_path)).unwrap());
    format!("{version}\t{rel_path}\t{oid}\t{digest}")
}

fn commit_manifests(dir: &Path, texts: &[String]) {
    let header = "version\tpath\tgit_blob\tsha256\n";
    let base = dir.join("scripts/revamp/migration-history/manifests");
    for (i, name) in MANIFEST_NAMES.iter().enumerate() {
        let body = texts.get(i).map(String::as_str).unwrap_or(header);
        fs::write(base.join(name), body).unwrap();
    }
    git_ok(dir, &["add", "."]);
    git_ok(dir, &["commit", "-qm", "fixture"]);
}

#[test]
fn check_sources_enforces_manifests_chronology_and_archived_prefix() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();

    git_ok(root, &["init", "-q"]);
    git_ok(root, &["config", "core.autocrlf", "false"]);
    git_ok(root, &["config", "user.email", "test@example.invalid"]);
    git_ok(root, &["config", "user.name", "Fixture"]);
    fs::create_dir_all(root.join("scripts/revamp/migration-history/manifests")).unwrap();
    fs::create_dir_all(root.join("supabase/migrations")).unwrap();

    let p1 = "supabase/migrations/20260101996099_first.sql";
    let p2 = "supabase/migrations/20260102000000_second.sql";
    let p3 = "supabase/migrations/20260103000000_unlisted.sql";
    let invalid_date = "supabase/migrations/20261301000000_impossible_date.sql";

    fs::write(root.join(p1), b"select 1;\r\n").unwrap();
    fs::write(root.join(p2), b"select 2;\n").unwrap();
    fs::write(root.join(p3), b"select 3;\n").unwrap();

    let header = "version\tpath\tgit_blob\tsha256\n";
    let r1 = row(root, "20260101996099", p1);
    let r2 = row(root, "20260102000000", p2);
    let r3 = row(root, "20260103000000", p3);

    let good: Vec<String> = (0..MANIFEST_NAMES.len())
        .map(|i| match i {
            0 => format!("{header}{r1}"),
            1 => format!("{header}{r2}\n{r3}"),
            _ => "version\tpath\tgit_blob\tsha256".to_owned(),
        })
        .collect();
    commit_manifests(root, &good);

    let res = run_check_sources(root);
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&res.stdout).unwrap();
    assert_eq!(receipt["migration_count"], 3);

    let rejects = |label: &str, bad: Vec<String>| {
        commit_manifests(root, &bad);
        let outcome = run_check_sources(root);
        assert_eq!(
            outcome.status.code(),
            Some(1),
            "{label}: {}",
            String::from_utf8_lossy(&outcome.stderr)
        );
        outcome
    };

    rejects("duplicate version row", vec![format!("{header}{r1}\n{r1}")]);
    rejects(
        "duplicate version across manifests",
        vec![format!("{header}{r1}"), format!("{header}{r1}")],
    );

    let bad_digest = format!(
        "{header}{}\t{}",
        r1.rsplit_once('\t').unwrap().0,
        "0".repeat(64)
    );
    rejects(
        "source digest mismatch",
        vec![bad_digest, format!("{header}{r2}\n{r3}")],
    );

    rejects(
        "missing tracked source",
        vec![
            format!("{header}{r1}"),
            format!(
                "{header}20260102000000\tsupabase/migrations/20260102000000_missing.sql\t{}\t{}\n{r3}",
                "0".repeat(40),
                "0".repeat(64)
            ),
        ],
    );

    let unlisted_out = rejects(
        "unlisted migration",
        vec![format!("{header}{r1}"), format!("{header}{r2}")],
    );
    assert!(
        String::from_utf8_lossy(&unlisted_out.stderr)
            .contains("manifest union membership/blob mismatch")
    );

    rejects(
        "global chronology violation",
        vec![format!("{header}{r2}"), format!("{header}{r1}\n{r3}")],
    );

    fs::write(root.join(invalid_date), b"select 4;\n").unwrap();
    let r_invalid = row(root, "20261301000000", invalid_date);
    rejects(
        "impossible calendar date",
        vec![
            format!("{header}{r1}"),
            format!("{header}{r2}\n{r3}"),
            header.to_owned(),
            format!("{header}{r_invalid}"),
        ],
    );

    let checkout = repo_checkout();
    let archive_bytes = fs::read(checkout.join("supabase/migration-history.gz")).unwrap();
    let sql_dir = root.join("supabase/migrations");
    fs::remove_dir_all(&sql_dir).unwrap();
    fs::create_dir_all(&sql_dir).unwrap();

    let history = History::from_checkout(&checkout).unwrap();
    let prefix = History::checkout_prefix_bytes(&archive_bytes).unwrap();
    let newer_count = history.count() - prefix.count();

    if checkout.join("supabase/migrations").is_dir() {
        for entry in fs::read_dir(checkout.join("supabase/migrations")).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if name.get(..14).is_some_and(|v| v > "20261213161000") {
                fs::copy(entry.path(), sql_dir.join(&name)).unwrap();
            }
        }
    }

    let actual: Vec<String> = MANIFEST_NAMES
        .iter()
        .map(|n| {
            fs::read_to_string(
                checkout
                    .join("scripts/revamp/migration-history/manifests")
                    .join(n),
            )
            .unwrap()
        })
        .collect();
    fs::write(root.join("supabase/migration-history.gz"), &archive_bytes).unwrap();
    commit_manifests(root, &actual);

    let res = run_check_sources(root);
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&res.stdout).unwrap();
    assert_eq!(receipt["migration_count"], 784 + newer_count);

    let mut damaged = actual.clone();
    let first = &damaged[0];
    let pos = first.find('\n').unwrap() + 1;
    let line_end = first[pos..].find('\n').unwrap_or(first.len() - pos) + pos;
    let line = &first[pos..line_end];
    let prefix_part = line.rsplit_once('\t').unwrap().0;
    let replaced = format!(
        "{}{prefix_part}\t{}{}",
        &first[..pos],
        "0".repeat(64),
        &first[line_end..]
    );
    assert_ne!(replaced, actual[0]);
    damaged[0] = replaced;
    let dmg_out = rejects("damaged archived digest", damaged);
    assert!(String::from_utf8_lossy(&dmg_out.stderr).contains("archived source digest mismatch"));

    fs::write(
        root.join("supabase/migration-history.gz"),
        &archive_bytes[..100],
    )
    .unwrap();
    rejects("truncated migration archive", actual);
}
