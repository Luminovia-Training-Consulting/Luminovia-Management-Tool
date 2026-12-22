# Luminovia Portal — Agent Instructions

Canonical handbook: [docs/AGENTS.md](docs/AGENTS.md) · Documentation index: [docs/README.md](docs/README.md) · Security policy: [SECURITY.md](SECURITY.md)

## Repository Structure

| Path | Purpose |
| --- | --- |
| `backend/` | Rust (latest stable) workspace (`luminovia-api`, workers, maintenance, updater, ops, `luminovia-ts-bindings`, and integration tests). |
| `frontend/` | Nuxt / Vue SPA (latest stable; `app/`, `shared/`, `shared/generated/rust/`, `scripts/conformance.ts`, `tests/`, `e2e*`). |
| `supabase/` | Immutable migration history (`migration-history.gz`), forward migrations (`migrations/` when added), config, and Auth templates. |
| `deploy/` | Self-host deployment (`deploy/hostinger/`) and Academy configuration (`deploy/academy/`). |
| `docs/` | Maintained product, API, operations, and contribution documentation. |
| `Makefile` | Single repo-root quality gate (`make check`). |

## Latest Stable Stack Policy

- **Core stack:** Rust, Nuxt, Vue, Vue Router, Tailwind CSS (`@tailwindcss/vite`), shadcn-vue (`shadcn-nuxt`), Reka UI, Supabase CLI & `@supabase/supabase-js`, `ts-rs` (feature-gated under `ts-bindings`; `default = []`), and Node.js (dev/CI tooling only — **0 Node.js and 0 Deno in production**) all track the **latest stable** compatible release.
- **TypeScript:** `strict`, `noUnusedLocals`, `noUnusedParameters`, `noImplicitReturns` enabled across app, shared, and node configs (held compatible with `typescript-eslint` peer bounds).
- **Update automation:**
  - Root `package.json` keeps exact stable pins required by `daily-maintenance.yml`, which checks npm `latest` daily and auto-promotes verified updates.
  - `frontend/package.json` keeps exact pins synchronized with `frontend/package-lock.json` because `backend/src/bin/ops/local_runtime/helpers.rs` verifies exact version equality; Dependabot updates `/frontend` weekly in a grouped PR.
  - `backend/Cargo.toml` uses SemVer caret ranges with `Cargo.lock` verified via `--locked` in CI; Dependabot groups RustCrypto crates together (`.github/dependabot.yml`) so `digest`/`cipher` generations advance in lockstep.
  - The Rust toolchain tracks the latest stable release verified in CI (`Makefile` allows caller `RUSTUP_TOOLCHAIN` overrides).

## Strict Rules

1. **Mandatory Quality Gate:** Every task must end by running `make check` and passing with **zero errors and zero warnings**.
   - `make check` runs `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (plus `migration-history` and `monitoring` crates), Rust unit/integration/inventory/route tests, `npm run check:ts-bindings`, `npm --prefix frontend run check` (Atomic Design / token / raw-control conformance), `npx nuxt typecheck` (`strict`, `noUnusedLocals`, `noUnusedParameters`, `noImplicitReturns`), `npm run lint` (`eslint . --max-warnings 0`), `npm run format:check`, and Vitest unit tests.
2. **No lint or type suppressions:** Never use `#[allow(dead_code)]`, `#[allow(unused)]`, `@ts-ignore`, `@ts-expect-error`, or `// eslint-disable` to bypass checks — delete unused code or fix the type/boundary issue instead.
3. **Supabase migration security:** Every new Supabase migration in `supabase/migrations/` MUST include `ALTER TABLE ... ENABLE ROW LEVEL SECURITY;` and explicit, least-privilege RLS policies (never unrestricted `USING (true)` or `WITH CHECK (true)` predicates on writes or `anon`/`public`). Released history in `supabase/migration-history.gz` remains byte-identical. While `PORTAL_RUST_STORAGE_ONLY=1` (`storage-d9d0bed6-v1`) is active, production releases must remain free of loose SQL files in `supabase/migrations/` (apply optional additive read-performance indexes via operator DBA maintenance instead).
4. **Frontend architecture and performance:**
   - Keep `shadcn-vue` base primitives intact under `frontend/app/components/ui/`, and keep domain feature components cleanly grouped without unnecessary boilerplate.
   - Prefer `shallowRef` + `computed` over deep `ref` + `watch` for large lists, tables, and cursor stacks; update `shallowRef` arrays immutably.
   - Lazy-load heavy secondary dialogs, editors, and report views with `defineAsyncComponent`.
   - Keep internal admin, staff, client, finance, settings, and Academy management routes configured with `ssr: false` (`routeRules` in `frontend/nuxt.config.ts`).
   - Do not hand-edit `frontend/shared/generated/rust/`; regenerate with `npm run generate:ts-bindings`.
5. **Rust build & release performance:**
   - Dev and test builds trim dependency debug info in `backend/Cargo.toml` (`[profile.dev]` / `[profile.test]`: `debug = "line-tables-only"`, dependency packages `debug = false`) to cut link times and target cache size while preserving crate backtraces.
   - Production builds use `backend/Cargo.toml` `[profile.release]` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`).
   - Optional local speedup: configure `mold`/`lld` linker and `sccache` in your personal `~/.cargo/config.toml` rather than committing them to repo `.cargo/config.toml` (CI runners and offline release builds do not preinstall them).

See [docs/AGENTS.md](docs/AGENTS.md) for full authorization, privacy, i18n, comment, Git, and approval rules.
