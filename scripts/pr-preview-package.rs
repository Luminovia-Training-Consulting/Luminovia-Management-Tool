//! Package a tested Git revision for the Linux PR job. Only Git objects enter
//! the archive. Neither QA output nor credentials from the worktree are read.
use std::{
    env,
    fs::{self, DirBuilder, File},
    io::{self, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Profile {
    Docs,
    Standard,
    Full,
}
impl Profile {
    fn parse(name: &str) -> Result<Self> {
        match name {
            "docs" => Ok(Self::Docs),
            "standard" => Ok(Self::Standard),
            "full" => Ok(Self::Full),
            _ => Err(
                "An explicit verified CI profile is required for the preview package CLI.".into(),
            ),
        }
    }
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Docs => ("docs", "pr-quality-runtime-edge"),
            Self::Standard => ("standard", "pr-quality-runtime-edge-postgresql"),
            Self::Full => ("full", "pr-full-application-native-postgresql"),
        }
    }
}

struct Revision {
    head: String,
    tested: String,
    run: u64,
    attempt: u64,
    number: u64,
    profile: Profile,
}

fn positive(value: &str) -> Result<u64> {
    // Consumers parse the manifest as JavaScript numbers.
    if value.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(n @ 1..=9_007_199_254_740_991) = value.parse::<u64>() {
            return Ok(n);
        }
    }
    Err("Expected a positive safe integer.".into())
}
fn hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn private(path: &[u8]) -> bool {
    path.split(|&b| b == b'/').any(|p| {
        matches!(
            p,
            b".local"
                | b"node_modules"
                | b"coverage"
                | b"test-results"
                | b"playwright-report"
                | b"private"
        ) || (p.starts_with(b".env") && p != b".env.example")
            || [b".env".as_slice(), b".pem", b".key", b".agekey"]
                .iter()
                .any(|suffix| p.ends_with(suffix))
    })
}

fn git(cwd: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("timeout")
        .args([
            "30s",
            "git",
            "--no-replace-objects",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(cwd)
        .output()?;
    if !output.status.success() || output.stdout.len() > 8 * 1024 * 1024 {
        return Err("Cannot verify or archive the tested Git revision.".into());
    }
    Ok(output.stdout)
}
// Feed the archive via a file descriptor, keeping memory use independent of
// the size of the compressed source. sha256sum is part of GNU coreutils.
fn digest(input: Stdio, bytes: Option<&[u8]>) -> Result<String> {
    let mut child = Command::new("sha256sum")
        .stdin(input)
        .stdout(Stdio::piped())
        .spawn()?;
    let written = if let Some(data) = bytes {
        child
            .stdin
            .take()
            .ok_or("Missing checksum input")?
            .write_all(data)
    } else {
        Ok(())
    };
    let result = child.wait_with_output()?;
    written?;
    let hash = std::str::from_utf8(&result.stdout)?
        .split_whitespace()
        .next()
        .unwrap_or_default();
    if !result.status.success() || !hex(hash, 64) {
        return Err("Checksum failed.".into());
    }
    Ok(hash.to_owned())
}
impl Revision {
    fn from_env() -> Result<Self> {
        Ok(Self {
            head: env::var("PR_HEAD_SHA")?,
            tested: env::var("GITHUB_SHA")?,
            run: positive(&env::var("GITHUB_RUN_ID")?)?,
            attempt: positive(&env::var("GITHUB_RUN_ATTEMPT")?)?,
            number: positive(&env::var("PR_NUMBER")?)?,
            profile: Profile::parse(&env::var("CI_PROFILE")?)?,
        })
    }
    fn package(&self, cwd: &Path, output: &Path) -> Result<()> {
        if !output.is_absolute() || !hex(&self.head, 40) || !hex(&self.tested, 40) {
            return Err("Invalid exact-revision PR preview package arguments.".into());
        }
        if git(cwd, &["rev-parse", "HEAD"])? != format!("{}\n", self.tested).as_bytes() {
            return Err("The preview checkout differs from the tested revision.".into());
        }
        // Pin every subsequent read to this immutable object. NUL separation
        // avoids Git's quoting rules for unusual or non-UTF-8 paths.
        let paths = git(cwd, &["ls-tree", "-r", "-z", "--name-only", &self.tested])?;
        if paths.split(|&b| b == 0).any(private) {
            return Err(
                "Private or generated material is tracked. Preview publication refused.".into(),
            );
        }
        let config = git(
            cwd,
            &["show", &format!("{}:supabase/config.toml", self.tested)],
        )?;
        let config_hash = digest(Stdio::piped(), Some(&config))?;
        // Never reuse an existing directory, including a symlink.
        if let Err(e) = DirBuilder::new().mode(0o700).create(output) {
            if e.kind() == io::ErrorKind::AlreadyExists {
                return Err("EEXIST: preview output already exists.".into());
            }
            return Err(e.into());
        }
        let result = self.write(cwd, output, &config_hash);
        if result.is_err() {
            let _ = fs::remove_dir_all(output);
        }
        result
    }
    fn write(&self, cwd: &Path, output: &Path, config_hash: &str) -> Result<()> {
        let archive = output.join("portal-source.tar.gz");
        git(
            cwd,
            &[
                "archive",
                "--format=tar.gz",
                "--prefix=portal/",
                "--output",
                archive.to_str().ok_or("Invalid output path")?,
                &self.tested,
            ],
        )?;
        let archive_hash = digest(File::open(&archive)?.into(), None)?;
        let Self {
            head,
            tested,
            number,
            run,
            attempt,
            ..
        } = self;
        let (profile, scope) = self.profile.labels();
        // Every interpolated field is either validated hexadecimal, a number
        // or a closed enum label. No paths or arbitrary text enter JSON.
        fs::write(
            output.join("manifest.json"),
            format!(
                r#"{{
  "version": 1,
  "kind": "local-pr-preview",
  "pull_request": {number},
  "source_head": "{head}",
  "tested_revision": "{tested}",
  "run_id": {run},
  "run_attempt": {attempt},
  "archive_sha256": "{archive_hash}",
  "source_config_sha256": "{config_hash}",
  "verification_profile": "{profile}",
  "verification_scope": "{scope}",
  "hosted": false
}}
"#
            ),
        )?;
        fs::write(output.join("preview"), LAUNCHER)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(output.join("preview"), fs::Permissions::from_mode(0o755))?;
        }
        let database = if self.profile == Profile::Docs {
            "not run for documentation-only changes"
        } else {
            "included"
        };
        let acceptance = if self.profile == Profile::Full {
            "included"
        } else {
            "not included in this Draft profile"
        };
        fs::write(
            output.join("README.txt"),
            format!(
                r#"Luminovia PR #{number}: local application preview

This package contains committed source from tested revision {tested}.
Verification profile: {profile}.
PostgreSQL suites: {database}.
Full Auth/Storage/browser/PWA/retained-data acceptance: {acceptance}.
PR head: {head}. It is a downloadable local preview, not a hosted website.
It contains no live backend connection, generated account passwords or QA traces.
Review PR source before running it: contributor code executes on your computer.
Unpack into a fresh directory for this PR; do not overwrite a development checkout.

Complete local preview (Linux, Rust 1.100.1,
Docker Engine and Compose >=2.20.2; ports 5473 and 573xx must be free):

  tar -xzf portal-source.tar.gz
  ./preview start
  ./preview credentials

Use this wrapper; do not run ./portal from the extracted canonical source.
The wrapper creates an owned .preview/source copy with a separate project ID,
database volumes and ports 5473/573xx. Normal development remains separate,
even if it is stopped. The source archive and canonical config remain unchanged.

Open: http://127.0.0.1:5473
Stop while keeping your fictional local data:

  ./preview stop

The launcher installs locked dependencies, starts a separate local backend and
captures fictional email in Mailpit. No connection to cms.luminovia.org is needed.
Do not copy production credentials or real personal records into this preview.
Details: portal/docs/README.md.
"#
            ),
        )?;
        Ok(())
    }
}
const LAUNCHER: &str = r#"#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
exec cargo run --quiet --locked --manifest-path "$DIR/portal/backend/Cargo.toml" --features finance-db --bin luminovia-ops -- --runtime-pr-preview "$DIR" "$@"
"#;

fn run() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let output = PathBuf::from(args.next().ok_or("Expected absolute preview directory.")?);
    if args.next().is_some() {
        return Err("Expected a single output path.".into());
    }
    let revision = Revision::from_env()?;
    revision.package(&env::current_dir()?, &output)?;
    println!(
        "Local preview package ready for PR #{}. No hosted site was deployed.",
        revision.number
    );
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    #[test]
    fn exact_identifiers_profiles_and_browser_safe_ids() {
        for value in ["0", "-1", "1.5", "9007199254740992", "", "1\n"] {
            assert!(positive(value).is_err());
        }
        assert_eq!(positive("9007199254740991").unwrap(), 9_007_199_254_740_991);
        assert!(hex(&"a".repeat(40), 40));
        assert!(!hex(&"g".repeat(40), 40));
        assert!(!hex(&"a".repeat(39), 40));
        assert!(Profile::parse("other").is_err());
        for (profile, scope) in [
            ("docs", "pr-quality-runtime-edge"),
            ("standard", "pr-quality-runtime-edge-postgresql"),
            ("full", "pr-full-application-native-postgresql"),
        ] {
            assert_eq!(Profile::parse(profile).unwrap().labels(), (profile, scope));
        }
    }
    #[test]
    fn private_paths_checked_by_raw_component() {
        for value in [
            "a/.local/password",
            "private/data",
            "x/test-results/y",
            "coverage/x",
            "foo/node_modules/data",
            "playwright-report/results",
            "\n.env/secret.key",
            "keys/site.pem",
            "keys/a.agekey",
            "x/.env.local",
            "prod.env",
        ] {
            assert!(private(value.as_bytes()), "{value}");
        }
        assert!(private(b"folder/\xff/.env"));
        assert!(!private(b"portal/.env.example"));
        assert!(!private(b"docs/private-notes.md"));
    }
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn exact_source_archive_refuses_reuse_mismatch_and_tracked_secrets() {
        let path = env::temp_dir().join(format!("pr-preview-package-{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&path).unwrap();
        let scratch = Scratch(path);
        let cwd = scratch.0.join("repository");
        let output = scratch.0.join("package");
        fs::create_dir(&cwd).unwrap();
        let command = |args: &[&str]| git(&cwd, args).unwrap();
        command(&["init", "--quiet"]);
        command(&["config", "user.name", "Test"]);
        command(&["config", "user.email", "test@example.invalid"]);
        fs::create_dir(cwd.join("supabase")).unwrap();
        fs::write(cwd.join("supabase/config.toml"), b"abc").unwrap();
        fs::write(cwd.join(".env.example"), "sample").unwrap();
        let commit = || {
            command(&["add", "-f", "."]);
            command(&[
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--quiet",
                "-m",
                "fixture",
            ]);
            String::from_utf8(command(&["rev-parse", "HEAD"]))
                .unwrap()
                .trim()
                .to_owned()
        };
        let mut revision = Revision {
            head: "a".repeat(40),
            tested: "d".repeat(40),
            profile: Profile::Full,
            number: 8,
            run: 9,
            attempt: 1,
        };
        let tested = commit();
        assert!(revision.package(&cwd, &output).is_err());
        assert!(!output.exists());
        revision.tested = tested;
        fs::write(cwd.join(".env.test.local"), "fixture").unwrap();
        fs::write(cwd.join("supabase/config.toml"), "uncommitted").unwrap();
        revision.package(&cwd, &output).unwrap();
        let contents = Command::new("tar")
            .arg("-tzf")
            .arg(output.join("portal-source.tar.gz"))
            .output()
            .unwrap();
        assert!(contents.status.success());
        let names = String::from_utf8(contents.stdout).unwrap();
        assert!(names.contains("portal/.env.example"));
        assert!(!names.contains(".env.test.local"));
        let manifest = fs::read_to_string(output.join("manifest.json")).unwrap();
        assert!(
            manifest.contains("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert!(manifest.contains(&revision.tested));
        assert!(revision.package(&cwd, &output).is_err());
        let link = scratch.0.join("link");
        symlink(&output, &link).unwrap();
        assert!(revision.package(&cwd, &link).is_err());
        assert!(output.join("manifest.json").is_file());
        revision.tested = commit();
        let denied = scratch.0.join("denied");
        assert!(
            revision
                .package(&cwd, &denied)
                .unwrap_err()
                .to_string()
                .contains("Private or generated")
        );
        assert!(!denied.exists());
    }
}
