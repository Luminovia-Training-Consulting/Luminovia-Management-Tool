export RUSTUP_TOOLCHAIN ?= 1.100.1

.PHONY: check clippy test-rust check-types check-frontend

check: clippy test-rust check-types check-frontend

clippy:
	cargo fmt --manifest-path backend/Cargo.toml --all -- --check
	cargo clippy --locked --manifest-path backend/Cargo.toml --workspace --all-targets --all-features -- -D warnings
	cargo clippy --locked --manifest-path scripts/revamp/migration-history/Cargo.toml --all-targets -- -D warnings
	cargo clippy --locked --manifest-path deploy/hostinger/monitoring/Cargo.toml --all-targets -- -D warnings

test-rust:
	cargo test --locked --manifest-path backend/Cargo.toml --workspace --all-features --lib --bins --tests
	cargo test --locked --manifest-path backend/Cargo.toml --example data_access_inventory
	cargo test --locked --manifest-path backend/Cargo.toml --example native_routes
	cargo test --locked --manifest-path scripts/revamp/migration-history/Cargo.toml

check-types:
	npm run check:ts-bindings

check-frontend:
	npm --prefix frontend run check
	npm --prefix frontend run typecheck
	npm run lint
	npm run format:check
	npm test
