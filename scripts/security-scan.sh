#!/usr/bin/env bash
# Scan the same committed inputs locally and in the independent security workflow.
set -euo pipefail
umask 077

selection="${1:-all}"
base="${2:-}"
case "$selection" in all|source|dependencies|images) ;; *) exit 2 ;; esac
if [[ $# -gt 2 || ( -n "$base" && "$selection" != all && "$selection" != source ) ]]; then
  printf 'Usage: %s [all|source|dependencies|images] [base-commit-for-source]\n' "$0" >&2
  exit 2
fi

cd -- "$(dirname -- "$0")/.."
commit="$(git rev-parse --verify HEAD)"
if [[ -n "${GITHUB_ACTIONS:-}${GITHUB_SHA:-}" && "${GITHUB_SHA:-}" != "$commit" ]]; then
  printf 'Security scan requires the exact GitHub checkout.\n' >&2
  exit 2
fi
if ! git diff --quiet HEAD --; then
  printf 'Security scan requires an unmodified tracked checkout.\n' >&2
  exit 2
fi
printf 'Security scan %s for %s\n' "$selection" "$commit"

scratch="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/portal-security.XXXXXX")"
trap 'rm -rf -- "$scratch"' EXIT
trivy=("$scratch/trivy" --config '' --cache-dir "$scratch/trivy-cache")
findings_code=23

scan_source() {
  local args=("$scratch/gitleaks")
  if [[ -n "$base" ]]; then args+=("$base"); fi
  bash scripts/install-security-tools.sh gitleaks "$scratch" || return 1
  "$scratch/gitleaks" version || return 1
  node scripts/security-source-scan.mjs "${args[@]}"
}

install_trivy() {
  if [[ ! -x "$scratch/trivy" ]]; then
    bash scripts/install-security-tools.sh trivy "$scratch" || return 1
    "${trivy[@]}" --version
  fi
}

scan_dependencies() {
  local npm_status=0 status=0
  npm audit --package-lock-only --audit-level=low || npm_status=$?
  install_trivy || return 1
  node scripts/security-runtime-inventory.mjs edge-sbom > "$scratch/edge.cdx.json" || return 1
  "${trivy[@]}" sbom --scanners vuln --ignorefile /dev/null --exit-code "$findings_code" \
    --format json --output "$scratch/edge-vulnerabilities.json" "$scratch/edge.cdx.json" || status=$?
  if [[ "$status" != 0 && "$status" != "$findings_code" ]]; then
    printf 'Edge advisory scan did not complete (exit %s).\n' "$status" >&2
    return 1
  fi
  node scripts/security-runtime-inventory.mjs verify-edge-report \
    "$scratch/edge.cdx.json" "$scratch/edge-vulnerabilities.json" || return 1
  [[ "$npm_status" == 0 && "$status" == 0 ]]
}

scan_images() {
  local image status failed=0 manifest="$scratch/runtime-images.txt"
  install_trivy || return 1
  node scripts/security-runtime-inventory.mjs images > "$manifest" || return 1
  test -s "$manifest" || return 1
  while IFS= read -r image; do
    printf 'Scanning %s\n' "$image"
    status=0
    "${trivy[@]}" image --image-src remote --platform linux/amd64 --scanners vuln \
      --pkg-types os,library --timeout 5m --ignorefile /dev/null --severity HIGH,CRITICAL \
      --exit-code "$findings_code" "$image" || status=$?
    case "$status" in
      0) ;;
      "$findings_code")
        printf 'High or critical vulnerabilities found for %s.\n' "$image" >&2
        failed=1
        ;;
      *)
        printf 'Image scan did not complete for %s (exit %s).\n' "$image" "$status" >&2
        failed=1
        ;;
    esac
  done < "$manifest"
  return "$failed"
}

case "$selection" in
  source) scan_source ;;
  dependencies) scan_dependencies ;;
  images) scan_images ;;
  all)
    failed=0
    scan_source || failed=1
    scan_dependencies || failed=1
    scan_images || failed=1
    exit "$failed"
    ;;
esac
