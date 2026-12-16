#!/usr/bin/env bash
# Build the one-purpose loopback client for the Storage container on a
# matching Linux host. No Docker socket or installation credentials required.
set -euo pipefail
export LC_ALL=C
if [[ $# != 1 || $1 != /* || -e $1 || -L $1 || ! -d $(dirname -- "$1") ]]; then
    echo "Expected an unused absolute output file in an existing directory" >&2
    exit 2
fi
root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
toolchain=1.100.1
target=$(rustc "+$toolchain" -vV | sed -n 's/^host: //p')
case "$target" in
    x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu|x86_64-unknown-linux-musl|aarch64-unknown-linux-musl) ;;
    *) echo "Unsupported Linux build host" >&2; exit 2 ;;
esac
build=$(mktemp -d -- "$(dirname -- "$1")/.storage-build.XXXXXXXX")
trap 'rm -r -- "$build"' EXIT
# An explicit target keeps static linking away from host-side proc macros.
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS='-C target-feature=+crt-static -C strip=symbols'
cargo "+$toolchain" build --manifest-path "$root/backend/Cargo.toml" --locked \
    --target-dir "$build" --release --target "$target" --no-default-features \
    --features storage-export --bin luminovia-storage-export
binary="$build/$target/release/luminovia-storage-export"
readelf -W -l -d "$binary" > "$build/headers"
if grep -Eq 'INTERP|\(NEEDED\)' "$build/headers"; then
    echo "Storage helper must not depend on a dynamic loader or shared libraries" >&2
    exit 1
fi
# Publish only the checked file. A concurrent build cannot overwrite a result.
chmod 0755 -- "$binary"
ln -T -- "$binary" "$1"
