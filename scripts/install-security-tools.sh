#!/usr/bin/env bash
# Install the two approved Linux x86-64 release archives without running remote scripts.
set -euo pipefail

scanner="${1:?Expected gitleaks or trivy}"
tools_dir="${2:?Expected an installation directory}"
test "$#" -eq 2
test "$(uname -s):$(uname -m)" = Linux:x86_64
mkdir -p "$tools_dir"
download_dir="$(mktemp -d)"
trap 'rm -rf -- "$download_dir"' EXIT

install_archive() {
  local asset="$1" digest="$2" executable="$3"
  curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
    --retry 2 --max-time 180 --output "$download_dir/$executable.tar.gz" "$asset"
  printf '%s  %s\n' "$digest" "$download_dir/$executable.tar.gz" | sha256sum --check --strict
  tar -xOzf "$download_dir/$executable.tar.gz" "$executable" > "$download_dir/$executable"
  install -m 0755 "$download_dir/$executable" "$tools_dir/$executable"
}

# SHA-256 pins bind the official GitHub release assets, including archive bytes.
case "$scanner" in
  gitleaks)
    install_archive 'https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_x64.tar.gz' \
      551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb gitleaks
    ;;
  trivy)
    install_archive 'https://github.com/aquasecurity/trivy/releases/download/v0.77.0/trivy_0.77.0_Linux-64bit.tar.gz' \
      c9504e6ff8184b91e8e7266c84ad8538f76347f1e5488e07cb083855883cd9a6 trivy
    ;;
  *)
    exit 2
    ;;
esac
