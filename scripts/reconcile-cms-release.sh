#!/usr/bin/env bash
# Resume the exact CMS package after an interrupted GitHub publication. A
# retry can add a missing file to its own draft and cannot replace an asset.
set -euo pipefail

[[ "$TARGET_SHA" =~ ^[0-9a-f]{40}$ ]]
[[ "$GH_REPO" == Luminovia-Training-Consulting/Luminovia-Management-Tool ]]
[[ "$(git rev-parse HEAD)" == "$TARGET_SHA" ]]
[[ $# == 1 ]]

tag="cms-dev-$TARGET_SHA"
title="CMS development $TARGET_SHA"
marker="<!-- luminovia-cms-release-v1:$TARGET_SHA -->"
api="repos/$GH_REPO"
archive_name=cms-release.tar.gz
manifest_name=cms-release.json
verification=workflow

fail() {
  printf '%s\n' "$1" >&2
  exit 1
}

# Only a successful release inventory can establish absence. A transport or
# permission failure must not create another draft with the same tag.
find_release() {
  local pages
  pages="$(gh api --paginate --slurp "$api/releases?per_page=100")" || return 1
  jq -c --arg tag "$tag" '
    if type != "array" or any(.[]; type != "array") then error("invalid release inventory")
    else [.[][] | select(.tag_name == $tag)] end
    | if length > 1 then error("duplicate exact release tag") else .[0] end
  ' <<< "$pages"
}

# A display name or target branch is not proof of the actual Git tag target.
check_tag() {
  local refs object kind sha
  refs="$(gh api "$api/git/matching-refs/tags/$tag")"
  object="$(jq -ce --arg ref "refs/tags/$tag" '
    [.[] | select(.ref == $ref)] | if length != 1 then error("missing or ambiguous exact tag") else .[0].object end
  ' <<< "$refs")"
  kind="$(jq -er '.type' <<< "$object")"
  sha="$(jq -er '.sha | select(test("^[0-9a-f]{40}$"))' <<< "$object")"
  [[ "$kind" == commit && "$sha" == "$TARGET_SHA" ]] || fail 'The release tag does not point to the exact main commit.'
}

require_absent_tag() {
  gh api "$api/git/matching-refs/tags/$tag" | jq -e --arg ref "refs/tags/$tag" '
    type == "array" and all(.[]; .ref != $ref)
  ' >/dev/null || fail 'The CMS release tag already exists outside its verified publication.'
}

hash_file() {
  sha256sum -- "$1" | cut -d ' ' -f 1
}

check_manifest() {
  [[ -f "$1" && ! -L "$1" && "$(stat -c '%s' -- "$1")" -le 4194304 ]] || return 1
  jq -er --arg repo "$GH_REPO" --arg sha "$TARGET_SHA" '
    select(.schemaVersion == 1 and .repository == $repo and .branch == "main" and .commit == $sha)
    | .archiveSha256 | select(type == "string" and test("^[0-9a-f]{64}$"))
  ' "$1"
}

# An asset is safe to keep only if GitHub reports the full expected bytes.
# Unknown, duplicate, incomplete or unexpected assets require operator review.
check_assets() {
  local release="$1" manifest_hash="$2" archive_hash="$3" count="$4"
  jq -e --arg manifest "$manifest_name" --arg archive "$archive_name" \
    --arg mh "sha256:$manifest_hash" --arg ah "sha256:$archive_hash" --argjson count "$count" '
    .assets | type == "array" and length >= $count and length <= 2
    and (map(.name) | unique | length) == length
    and all(.[]; .state == "uploaded" and .size > 0 and
      ((.name == $manifest and .digest == $mh) or (.name == $archive and .digest == $ah)))
  ' <<< "$release" >/dev/null
}

check_published() {
  local release="$1" scratch archive_hash manifest_hash manifest_size
  jq -e --arg tag "$tag" '
    .tag_name == $tag and .draft == false and .prerelease == true and .immutable == true
  ' <<< "$release" >/dev/null || fail 'The published CMS release is not immutable.'
  check_tag
  manifest_size="$(jq -er --arg name "$manifest_name" '.assets[] | select(.name == $name) | .size' <<< "$release")"
  [[ "$manifest_size" =~ ^[0-9]+$ && "$manifest_size" -gt 0 && "$manifest_size" -le 4194304 ]] || fail 'Invalid published release manifest size.'
  scratch="$(mktemp -d)"
  (
    trap 'rm -rf -- "$scratch"' EXIT
    gh release download "$tag" --repo "$GH_REPO" --pattern "$manifest_name" --dir "$scratch"
    archive_hash="$(check_manifest "$scratch/$manifest_name")"
    manifest_hash="$(hash_file "$scratch/$manifest_name")"
    check_assets "$release" "$manifest_hash" "$archive_hash" 2 || fail 'Published package digests do not match its manifest.'
  )
}

# Both modes recheck the public branch before each write. Local mode is set
# only inside this process after the full isolated test command succeeds.
verify_release() {
  if [[ "$verification" == local ]]; then
    [[ -z "$(git status --porcelain --untracked-files=normal)" ]]
    bash scripts/verify-cms-release.sh --current-main
  else
    bash scripts/verify-cms-release.sh
  fi
}

if [[ "$1" == --local ]]; then
  [[ "${GITHUB_ACTIONS:-}" != true ]] || fail 'Local verification is an operator workflow.'
  [[ "$(git symbolic-ref --quiet --short HEAD)" == main ]] || fail 'Check out main for local publication.'
  [[ -z "$(git status --porcelain --untracked-files=normal)" ]] || fail 'Local publication requires a clean checkout.'
  [[ "$(node -p 'process.versions.node')" == "$(cat .node-version)" ]] || fail 'Use the pinned Node version.'
  [[ -n "${VITE_SUPABASE_URL:-}" && -n "${VITE_SUPABASE_PUBLISHABLE_KEY:-}" ]] || fail 'Provide the public CMS build configuration.'
  bash scripts/verify-cms-release.sh --current-main
  # Only the local build needs the planner. Existing assets require no toolchain.
  rustup toolchain install 1.100.1 --profile minimal --no-self-update
  export RUSTUP_TOOLCHAIN=1.100.1
  ./portal test
  verification=local
  package_dir="$(mktemp -d)"
  trap 'rm -rf -- "$package_dir"' EXIT
  npm ci
  npm --prefix frontend ci
  npm run build
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo run --locked --manifest-path backend/Cargo.toml --features release-pack --bin luminovia-package -- --package-release --commit "$TARGET_SHA" --output "$package_dir"
else
  package_dir="$1"
fi

verify_release
release="$(find_release)"
if [[ "$release" != null ]] && jq -e '.draft == false' <<< "$release" >/dev/null; then
  check_published "$release"
  printf '%s\n' "Verified immutable CMS release $tag."
  exit 0
fi
[[ "$1" != --check ]] || exit 3

archive="$package_dir/$archive_name"
manifest="$package_dir/$manifest_name"
[[ -s "$archive" && ! -L "$archive" && -f "$archive" ]]
archive_hash="$(check_manifest "$manifest")"
[[ "$(hash_file "$archive")" == "$archive_hash" ]] || fail 'The local archive does not match the manifest.'
manifest_hash="$(hash_file "$manifest")"

upload_asset() {
  local asset="$1"
  local attempt=1
  local max_attempts=4
  local err_file status current
  err_file="$(mktemp)"
  while true; do
    status=0
    if gh release upload "$tag" "$package_dir/$asset" --repo "$GH_REPO" 2>"$err_file"; then
      rm -f -- "$err_file"
      return 0
    else
      status=$?
    fi
    cat "$err_file" >&2
    if [[ "$attempt" -lt "$max_attempts" ]] && grep -qi 'release not found' "$err_file"; then
      current="$(gh api "$api/releases/$release_id")" || {
        rm -f -- "$err_file"
        return "$status"
      }
      if jq -e --arg name "$asset" 'any(.assets[]; .name == $name) | not' <<< "$current" >/dev/null \
        && check_assets "$current" "$manifest_hash" "$archive_hash" 0; then
        attempt=$((attempt + 1))
        sleep 2
        continue
      fi
    fi
    rm -f -- "$err_file"
    return "$status"
  done
}

generate_release_notes() {
  local calver notes
  if ! command -v git-cliff >/dev/null 2>&1; then
    return 0
  fi
  calver="$(date -u +%Y.%m.%d)"
  notes="$(git-cliff --offline --no-exec --unreleased --strip all --tag "$calver" 2>/dev/null | sed -n '1,400p' || true)"
  if [[ -n "${notes//[[:space:]]/}" ]]; then
    printf '%s' "$notes"
  fi
}

if [[ "$release" == null ]]; then
  # GitHub must create the tag itself at publication. Do not adopt a tag from
  # a different actor or a cancelled/manual publication.
  require_absent_tag
  verify_release
  release_body="$marker"
  release_notes="$(generate_release_notes)"
  if [[ -n "$release_notes" ]]; then
    release_body="$(printf '%s\n\n%s' "$marker" "$release_notes")"
  fi
  release="$(gh api --method POST "$api/releases" -f tag_name="$tag" \
    -f target_commitish="$TARGET_SHA" -F draft=true -F prerelease=true \
    -f name="$title" -f body="$release_body")"
fi

release_id="$(jq -er --arg tag "$tag" --arg sha "$TARGET_SHA" --arg title "$title" --arg marker "$marker" '
  select(.tag_name == $tag and .target_commitish == $sha and .name == $title
    and (.body == $marker or ((.body | type) == "string" and (.body | startswith($marker + "\n"))))
    and .draft == true and .prerelease == true) | .id | select(type == "number" and . > 0)
' <<< "$release")" || fail 'Existing CMS draft does not match this workflow and commit.'
check_assets "$release" "$manifest_hash" "$archive_hash" 0 || fail 'Existing CMS draft has conflicting or incomplete assets.'

for asset in "$manifest_name" "$archive_name"; do
  if ! jq -e --arg name "$asset" 'any(.assets[]; .name == $name)' <<< "$release" >/dev/null; then
    verify_release
    upload_asset "$asset"
    release="$(gh api "$api/releases/$release_id")"
    check_assets "$release" "$manifest_hash" "$archive_hash" 1 || fail 'Uploaded CMS asset failed verification.'
  fi
done

check_assets "$release" "$manifest_hash" "$archive_hash" 2 || fail 'Both exact CMS assets are required before publication.'
require_absent_tag
verify_release
published="$(gh api --method PATCH "$api/releases/$release_id" -F draft=false)"
check_published "$published"
printf '%s\n' "Published immutable CMS release $tag."
