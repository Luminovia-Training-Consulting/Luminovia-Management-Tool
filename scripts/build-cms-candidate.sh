#!/usr/bin/env bash
# Build the immutable candidate from the checked-out revision. No publishing or host access.
set -euo pipefail
[[ ${GITHUB_SHA:-} =~ ^[0-9a-f]{40}$ && $(git rev-parse HEAD) == "$GITHUB_SHA" ]]
[[ -d ${RUNNER_TEMP:?} && ! -e "$RUNNER_TEMP/cms-release" ]]
git diff --exit-code --quiet HEAD -- .
# A later profile may only be set if all earlier profiles are active.
previous=1
for flag in PORTAL_RUST_PACKAGE PORTAL_RUST_STORAGE_ONLY PORTAL_RUST_DELIVERY_ONLY PORTAL_RUST_NO_EDGE PORTAL_RUST_NATIVE_COMPOSE; do
  value=${!flag:-0}
  case "$previous:$value" in
    1:1|1:0|0:0) previous="$value" ;;
    *) echo "Invalid native release profile at $flag" >&2; exit 1 ;;
  esac
done
if [[ ${PORTAL_RUST_STORAGE_ONLY:-0} == 1 ]]; then
  [[ ${PORTAL_KVM_BASELINE:-} == d9d0bed6 ]]
fi
[[ -n ${VITE_SUPABASE_URL:-} && -n ${VITE_SUPABASE_PUBLISHABLE_KEY:-} ]]
export NUXT_PUBLIC_SUPABASE_URL="${NUXT_PUBLIC_SUPABASE_URL:-$VITE_SUPABASE_URL}"
export NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY="${NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY:-$VITE_SUPABASE_PUBLISHABLE_KEY}"
export NUXT_PUBLIC_BUILD_ID="${NUXT_PUBLIC_BUILD_ID:-${GITHUB_SHA:0:7}}"
case "$#:$*" in
  0:) npm run typecheck && npm run build ;;
  1:--already-typechecked) npm run build ;;
  *) exit 2 ;;
esac
git diff --exit-code --quiet HEAD -- .
rustup toolchain install 1.100.1 --profile minimal --no-self-update
export RUSTUP_TOOLCHAIN=1.100.1
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo run --locked --manifest-path backend/Cargo.toml \
  --features release-pack --bin luminovia-package -- \
  --package-release --commit "$GITHUB_SHA" --output "$RUNNER_TEMP/cms-release"
git diff --exit-code --quiet HEAD -- .
(
  cd "$RUNNER_TEMP/cms-release"
  test -s cms-release.json && test -s cms-release.tar.gz
  sha256sum cms-release.json cms-release.tar.gz
)
