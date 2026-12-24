//! Release reconciliation tests against a disposable GitHub metadata and asset fixture.
//! Ported from `scripts/cms-release-reconciliation.test.mjs`.
#![cfg(feature = "finance-db")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use luminovia_backend::hex::sha256_hex;
use serde_json::{Value, json};
use tempfile::TempDir;

const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
const ARCHIVE_BYTES: &[u8] = b"Fictional package for publication metadata tests";

const FAKE_GH_BASH: &str = r#"#!/usr/bin/env bash
set -euo pipefail
state_file="${FAKE_STATE:?}"
sha="${TARGET_SHA:?}"
repo="${GH_REPO:?}"
tag="cms-dev-${sha}"

read_state() { cat "$state_file"; }
write_state() {
  local tmp="${state_file}.tmp"
  cat > "$tmp"
  mv "$tmp" "$state_file"
}

if [[ "${1:-}" == "release" && "${2:-}" == "upload" ]]; then
  file_path="$4"
  name="$(basename "$file_path")"
  is_draft="$(jq -r '.releases[0].draft // false' "$state_file")"
  [[ "$is_draft" == "true" ]] || exit 10
  has_asset="$(jq -r --arg n "$name" 'any(.releases[0].assets[]; .name == $n)' "$state_file")"
  [[ "$has_asset" == "false" ]] || exit 11
  not_found_left="$(jq -r '.uploadNotFoundCount // 0' "$state_file")"
  if [[ "$not_found_left" -gt 0 ]]; then
    jq '.uploadNotFoundCount -= 1 | .uploadAttempts = ((.uploadAttempts // 0) + 1)' "$state_file" | write_state
    commit_before="$(jq -r '.commitThenNotFoundAsset // ""' "$state_file")"
    if [[ "$commit_before" == "$name" ]]; then
      size="$(wc -c < "$file_path" | tr -d '[:space:]')"
      digest="sha256:$(sha256sum -- "$file_path" | cut -d ' ' -f 1)"
      jq --arg n "$name" --argjson s "$size" --arg d "$digest" '
        .releases[0].assets += [{name: $n, state: "uploaded", size: $s, digest: $d}]
        | .writes += [$n]
      ' "$state_file" | write_state
    fi
    printf '%s\n' 'Release not found' >&2
    exit 1
  fi
  size="$(wc -c < "$file_path" | tr -d '[:space:]')"
  digest="sha256:$(sha256sum -- "$file_path" | cut -d ' ' -f 1)"
  jq --arg n "$name" --argjson s "$size" --arg d "$digest" '
    .releases[0].assets += [{name: $n, state: "uploaded", size: $s, digest: $d}]
    | .writes += [$n]
    | .uploadAttempts = ((.uploadAttempts // 0) + 1)
  ' "$state_file" | write_state
  interrupt="$(jq -r '.interruptAfter // ""' "$state_file")"
  if [[ "$interrupt" == "$name" ]]; then
    exit 12
  fi
  exit 0
fi

if [[ "${1:-}" == "release" && "${2:-}" == "download" ]]; then
  dir=""
  args=("$@")
  for ((i=0; i<${#args[@]}; i++)); do
    if [[ "${args[$i]}" == "--dir" ]]; then
      dir="${args[$((i+1))]}"
    fi
  done
  cp "${FAKE_DIRECTORY}/cms-release.json" "${dir}/cms-release.json"
  exit 0
fi

route=""
method="GET"
fields=()
for arg in "$@"; do
  if [[ "$arg" == repos/* ]]; then
    route="$arg"
  elif [[ "$arg" == "POST" || "$arg" == "PATCH" ]]; then
    method="$arg"
  elif [[ "$arg" == *=* ]]; then
    fields+=("$arg")
  fi
done

field_val() {
  local key="$1="
  for kv in "${fields[@]}"; do
    if [[ "$kv" == "$key"* ]]; then
      printf '%s' "${kv#"$key"}"
      return 0
    fi
  done
  return 1
}

if [[ "$route" == *"/branches/main" ]]; then
  jq -r --arg sha "$sha" '.head // $sha' "$state_file"
elif [[ "$route" == *"/actions/workflows/"* ]]; then
  wf="security.yml"
  if [[ "$route" == *"/ci.yml/"* ]]; then
    wf="ci.yml"
  fi
  jq -c --arg sha "$sha" --arg repo "$repo" --arg wf "$wf" '{
    workflow_runs: [{
      id: 1,
      created_at: "2026-12-06T09:00:00Z",
      head_sha: $sha,
      head_branch: "main",
      event: "push",
      path: (".github/workflows/" + $wf),
      repository: { full_name: $repo },
      head_repository: { full_name: $repo },
      status: "completed",
      conclusion: (.ci // "success")
    }]
  }' "$state_file"
elif [[ "$route" == *"/releases?per_page=100" ]]; then
  fails="$(jq -r '.inventoryFails // false' "$state_file")"
  [[ "$fails" != "true" ]] || exit 8
  jq -c 'if (.omitCreatedFromList == true) and ((.writes // []) | index("create") != null) then [[]] else [.releases] end' "$state_file"
elif [[ "$route" == *"/git/matching-refs/"* ]]; then
  jq -c --arg tag "$tag" '
    if (.tagCommit // "") != "" then
      [{ref: ("refs/tags/" + $tag), object: {type: "commit", sha: .tagCommit}}]
    else [] end
  ' "$state_file"
elif [[ "$route" == *"/releases" && "$method" == "POST" ]]; then
  existing="$(jq -r '.releases | length' "$state_file")"
  [[ "$existing" == "0" ]] || exit 9
  tc="$(field_val target_commitish)"
  tn="$(field_val tag_name)"
  nm="$(field_val name)"
  bd="$(field_val body)"
  jq --arg tc "$tc" --arg tn "$tn" --arg nm "$nm" --arg bd "$bd" '
    .releases += [{
      id: 77,
      target_commitish: $tc,
      tag_name: $tn,
      name: $nm,
      body: $bd,
      draft: true,
      prerelease: true,
      immutable: false,
      assets: []
    }]
    | .writes += ["create"]
  ' "$state_file" | write_state
  jq -c '.releases[0]' "$state_file"
elif [[ "$route" == *"/releases/77" && "$method" == "PATCH" ]]; then
  jq --arg sha "$sha" '
    .releases[0].draft = false
    | .releases[0].immutable = (.immutableEnabled != false)
    | .tagCommit = $sha
    | .writes += ["publish"]
  ' "$state_file" | write_state
  jq -c '.releases[0]' "$state_file"
elif [[ "$route" == *"/releases/77" ]]; then
  jq -c '.releases[0]' "$state_file"
else
  exit 13
fi
"#;

fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().unwrap_or(&manifest_dir).to_path_buf()
}

fn host_has_shell_tools() -> bool {
    for bin in ["bash", "jq", "sha256sum"] {
        let ok = Command::new(bin)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            return false;
        }
    }
    true
}

fn git_head(root: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .expect("git rev-parse HEAD");
    assert!(out.status.success(), "git rev-parse HEAD failed");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn make_asset(name: &str, data: &[u8]) -> Value {
    json!({
        "name": name,
        "state": "uploaded",
        "size": data.len(),
        "digest": format!("sha256:{}", sha256_hex(data)),
    })
}

fn make_draft(commit: &str, overrides: Value) -> Value {
    let mut base = json!({
        "id": 77,
        "target_commitish": commit,
        "tag_name": format!("cms-dev-{commit}"),
        "name": format!("CMS development {commit}"),
        "body": format!("<!-- luminovia-cms-release-v1:{commit} -->"),
        "draft": true,
        "prerelease": true,
        "immutable": false,
        "assets": [],
    });
    if let (Some(dst), Some(src)) = (base.as_object_mut(), overrides.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    base
}

struct Fixture {
    dir: TempDir,
    root: PathBuf,
    commit: String,
    state_file: PathBuf,
}

impl Fixture {
    fn new(overrides: Value) -> Self {
        let root = repo_root();
        let commit = git_head(&root);
        let dir = TempDir::new().expect("tempdir");
        let manifest = json!({
            "schemaVersion": 1,
            "repository": REPOSITORY,
            "branch": "main",
            "commit": commit,
            "archiveSha256": sha256_hex(ARCHIVE_BYTES),
        })
        .to_string();
        fs::write(dir.path().join("cms-release.json"), &manifest).expect("write manifest");
        fs::write(dir.path().join("cms-release.tar.gz"), ARCHIVE_BYTES).expect("write archive");

        let gh = dir.path().join("gh");
        fs::write(&gh, FAKE_GH_BASH).expect("write fake gh");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&gh, fs::Permissions::from_mode(0o700)).expect("chmod gh");
        }

        let mut initial = json!({ "releases": [], "writes": [] });
        if let (Some(dst), Some(src)) = (initial.as_object_mut(), overrides.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        let state_file = dir.path().join("state.json");
        fs::write(&state_file, initial.to_string()).expect("write state");

        Self {
            dir,
            root,
            commit,
            state_file,
        }
    }

    fn state(&self) -> Value {
        let raw = fs::read_to_string(&self.state_file).expect("read state");
        serde_json::from_str(&raw).expect("parse state")
    }

    fn run(&self, arg: Option<&str>) -> std::process::Output {
        let target = arg
            .map(str::to_owned)
            .unwrap_or_else(|| self.dir.path().to_string_lossy().into_owned());
        let path_env = std::env::var("PATH").unwrap_or_default();
        let new_path = format!("{}:{path_env}", self.dir.path().display());
        Command::new("bash")
            .args(["scripts/reconcile-cms-release.sh", &target])
            .current_dir(&self.root)
            .env("PATH", new_path)
            .env("GH_REPO", REPOSITORY)
            .env("TARGET_SHA", &self.commit)
            .env("FAKE_STATE", &self.state_file)
            .env("FAKE_DIRECTORY", self.dir.path())
            .output()
            .expect("spawn reconcile-cms-release.sh")
    }
}

#[test]
fn cms_release_manifest_and_shell_scripts_have_no_node() {
    let root = repo_root();
    let verify = fs::read_to_string(root.join("scripts/verify-cms-release.sh")).unwrap();
    assert!(!verify.contains("node"));
    let digest = sha256_hex(ARCHIVE_BYTES);
    assert_eq!(digest.len(), 64);
}

#[test]
fn upload_that_committed_before_losing_receipt_resumes_once() {
    if !host_has_shell_tools() {
        eprintln!("SKIP cms_release_reconciliation: requires bash, jq, and sha256sum.");
        return;
    }
    let f = Fixture::new(json!({ "interruptAfter": "cms-release.json" }));
    assert_eq!(f.run(Some("--check")).status.code(), Some(3));
    assert_eq!(f.run(None).status.code(), Some(12));
    assert_eq!(f.state()["releases"][0]["draft"], true);
    let retry = f.run(None);
    assert_eq!(
        retry.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&retry.stderr)
    );
    assert_eq!(
        f.state()["writes"],
        json!([
            "create",
            "cms-release.json",
            "cms-release.tar.gz",
            "publish"
        ])
    );
    assert_eq!(f.run(Some("--check")).status.code(), Some(0));
    assert_eq!(f.state()["writes"].as_array().unwrap().len(), 4);
}

#[test]
fn conflicting_foreign_and_duplicate_drafts_cannot_be_changed() {
    if !host_has_shell_tools() {
        eprintln!("SKIP cms_release_reconciliation: requires bash, jq, and sha256sum.");
        return;
    }
    let root = repo_root();
    let commit = git_head(&root);
    let manifest = json!({
        "schemaVersion": 1,
        "repository": REPOSITORY,
        "branch": "main",
        "commit": commit,
        "archiveSha256": sha256_hex(ARCHIVE_BYTES),
    })
    .to_string();
    let both = json!([
        make_asset("cms-release.json", manifest.as_bytes()),
        make_asset("cms-release.tar.gz", ARCHIVE_BYTES),
    ]);
    let cases = [
        (
            "foreign draft",
            json!({ "releases": [make_draft(&commit, json!({ "body": "operator-owned" }))] }),
        ),
        (
            "conflicting uploaded manifest",
            json!({ "releases": [make_draft(&commit, json!({ "assets": [make_asset("cms-release.json", b"different")] }))] }),
        ),
        (
            "duplicate release tag",
            json!({ "releases": [make_draft(&commit, json!({})), make_draft(&commit, json!({}))] }),
        ),
        (
            "existing Git tag",
            json!({ "releases": [make_draft(&commit, json!({ "assets": both }))], "tagCommit": commit }),
        ),
        (
            "release inventory unavailable",
            json!({ "inventoryFails": true }),
        ),
        ("failed exact suite", json!({ "ci": "failure" })),
    ];
    for (label, overrides) in cases {
        let f = Fixture::new(overrides);
        let out = f.run(None);
        assert_ne!(out.status.code(), Some(0), "{label} must fail");
        assert_eq!(f.state()["writes"], json!([]), "{label} must not write");
    }
}

#[test]
fn existing_published_release_must_be_immutable_and_tagged_to_exact_commit() {
    if !host_has_shell_tools() {
        eprintln!("SKIP cms_release_reconciliation: requires bash, jq, and sha256sum.");
        return;
    }
    let root = repo_root();
    let commit = git_head(&root);
    let manifest = json!({
        "schemaVersion": 1,
        "repository": REPOSITORY,
        "branch": "main",
        "commit": commit,
        "archiveSha256": sha256_hex(ARCHIVE_BYTES),
    })
    .to_string();
    let a_manifest = make_asset("cms-release.json", manifest.as_bytes());
    let a_archive = make_asset("cms-release.tar.gz", ARCHIVE_BYTES);
    let both = json!([a_manifest.clone(), a_archive]);

    let cases = [
        (
            "valid immutable release",
            make_draft(
                &commit,
                json!({ "draft": false, "immutable": true, "assets": both }),
            ),
            commit.clone(),
            true,
        ),
        (
            "no immutability",
            make_draft(&commit, json!({ "draft": false, "assets": both })),
            commit.clone(),
            false,
        ),
        (
            "incorrect Git tag target",
            make_draft(
                &commit,
                json!({ "draft": false, "immutable": true, "assets": both }),
            ),
            "f".repeat(40),
            false,
        ),
        (
            "missing archive",
            make_draft(
                &commit,
                json!({ "draft": false, "immutable": true, "assets": [a_manifest] }),
            ),
            commit.clone(),
            false,
        ),
    ];
    for (label, release, tag_commit, accepted) in cases {
        let f = Fixture::new(json!({ "releases": [release], "tagCommit": tag_commit }));
        let out = f.run(Some("--check"));
        assert_eq!(out.status.code() == Some(0), accepted, "{label}");
        assert_eq!(f.state()["writes"], json!([]), "{label}");
    }
}

#[test]
fn newly_created_draft_omitted_from_list_still_uploads_and_publishes() {
    if !host_has_shell_tools() {
        eprintln!("SKIP cms_release_reconciliation: requires bash, jq, and sha256sum.");
        return;
    }
    let f = Fixture::new(json!({
        "omitCreatedFromList": true,
        "uploadNotFoundCount": 1
    }));
    let out = f.run(None);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        f.state()["writes"],
        json!([
            "create",
            "cms-release.json",
            "cms-release.tar.gz",
            "publish"
        ])
    );
    assert_eq!(f.state()["uploadAttempts"], json!(3));
}

#[test]
fn upload_release_not_found_does_not_retry_if_asset_was_already_committed() {
    if !host_has_shell_tools() {
        eprintln!("SKIP cms_release_reconciliation: requires bash, jq, and sha256sum.");
        return;
    }
    let f = Fixture::new(json!({
        "omitCreatedFromList": true,
        "uploadNotFoundCount": 2,
        "commitThenNotFoundAsset": "cms-release.json"
    }));
    let out = f.run(None);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(f.state()["uploadAttempts"], json!(1));
    assert_eq!(f.state()["writes"], json!(["create", "cms-release.json"]));
}

#[test]
fn marker_is_preserved_and_optional_git_cliff_notes_append_below_it() {
    if !host_has_shell_tools() {
        eprintln!("SKIP cms_release_reconciliation: requires bash, jq, and sha256sum.");
        return;
    }
    let write_script = |dir: &Path, body: &str| -> PathBuf {
        let path = dir.join("git-cliff");
        fs::write(&path, body).expect("write fake git-cliff");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("chmod git-cliff");
        }
        path
    };
    let root = repo_root();
    let commit = git_head(&root);
    let marker = format!("<!-- luminovia-cms-release-v1:{commit} -->");

    let tampered = Fixture::new(json!({
        "releases": [make_draft(&commit, json!({ "body": format!("{marker}tampered") }))],
    }));
    assert_ne!(tampered.run(None).status.code(), Some(0));
    assert_eq!(tampered.state()["writes"], json!([]));

    let with_notes = Fixture::new(json!({ "interruptAfter": "cms-release.json" }));
    write_script(
        with_notes.dir.path(),
        "#!/usr/bin/env bash\nprintf '## [2026.12.24] - 2026-12-24\\n\\n- feat: sample release note\\n'\n",
    );
    assert_eq!(with_notes.run(None).status.code(), Some(12));
    let body = with_notes.state()["releases"][0]["body"]
        .as_str()
        .expect("release body string")
        .to_owned();
    assert!(body.starts_with(&format!("{marker}\n\n")), "body: {body:?}");
    assert!(
        body.contains("## [2026.12.24] - 2026-12-24"),
        "body: {body:?}"
    );
    assert!(
        body.contains("- feat: sample release note"),
        "body: {body:?}"
    );

    write_script(with_notes.dir.path(), "#!/usr/bin/env bash\nexit 1\n");
    let retry = with_notes.run(None);
    assert_eq!(
        retry.status.code(),
        Some(0),
        "retry stderr: {}",
        String::from_utf8_lossy(&retry.stderr)
    );
    assert_eq!(with_notes.state()["releases"][0]["draft"], json!(false));

    let fallback = Fixture::new(json!({}));
    write_script(fallback.dir.path(), "#!/usr/bin/env bash\nexit 1\n");
    let out = fallback.run(None);
    assert_eq!(
        out.status.code(),
        Some(0),
        "fallback stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fallback.state()["releases"][0]["body"], json!(marker));
}
