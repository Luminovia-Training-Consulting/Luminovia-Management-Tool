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
   - `make check` runs `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (plus `migration-history` and `monitoring` crates), Rust unit/integration/inventory/route tests, `npm run check:ts-bindings`, `npm --prefix frontend run check` (Atomic Design / token / raw-control conformance), `npx nuxt typecheck` (`strict`, `noUnusedLocals`, `noUnusedParameters`, `noImplicitReturns`), `npm run lint` (`oxlint . --max-warnings 0`), `npm run format:check` (`oxfmt --check`), and Vitest unit tests.
   - Bundle budget (`frontend/scripts/sync-dist.ts --budget`): **Initial entry/shell `<= 250 KiB` gzip** (excluding `<template data-nuxt-prefetch>`), **per-chunk `<= 600 KiB` gzip**, strict `script-src 'self'` CSP, and externalized `window.__NUXT__`.
2. **No lint or type suppressions:** Never use `#[allow(dead_code)]`, `#[allow(unused)]`, `@ts-ignore`, `@ts-expect-error`, `// eslint-disable`, or `// oxlint-disable` to bypass checks — delete unused code or fix the type/boundary issue instead.
3. **Supabase migration security:** Every new Supabase migration in `supabase/migrations/` MUST include `ALTER TABLE ... ENABLE ROW LEVEL SECURITY;` and explicit, least-privilege RLS policies (never unrestricted `USING (true)` or `WITH CHECK (true)` predicates on writes or `anon`/`public`). Released history in `supabase/migration-history.gz` remains byte-identical. While `PORTAL_RUST_STORAGE_ONLY=1` (`storage-d9d0bed6-v1`) is active, production releases must remain free of loose SQL files in `supabase/migrations/` (apply optional additive read-performance indexes via operator DBA maintenance instead).
4. **Frontend architecture and performance:**
   - Client server-state caching uses in-memory `@tanstack/vue-query` (`frontend/app/lib/query-client.ts`, `frontend/app/plugins/vue-query.client.ts`, `frontend/app/composables/usePortalQuery.ts`); never persist private `/rest/v1/*` or `/functions/v1/*` responses to `localStorage`/`sessionStorage`, and always call `clearPortalQueries()` on logout, token loss, or user switch.
   - Keep `shadcn-vue` base primitives intact under `frontend/app/components/ui/` until Wave 3 replaces them completely with `@nuxt/ui` v4.
   - Prefer `shallowRef` + `computed` over deep `ref` + `watch` for large lists, tables, and cursor stacks; update `shallowRef` arrays immutably.
   - Lazy-load heavy secondary dialogs, editors, shell overlays, and report views with `defineAsyncComponent`.
   - Keep SPA mode configured globally (`ssr: false` in `frontend/nuxt.config.ts`).
   - Do not hand-edit `frontend/shared/generated/rust/`; regenerate with `npm run generate:ts-bindings`.
   - Do not call `usePortal*()` composables outside `frontend/app/components/templates/` and `pages/` (`conformance.ts` boundary rule).
5. **Rust build & release performance:**
   - Dev and test builds trim dependency debug info in `backend/Cargo.toml` (`[profile.dev]` / `[profile.test]`: `debug = "line-tables-only"`, dependency packages `debug = false`) to cut link times and target cache size while preserving crate backtraces.
   - Production builds use `backend/Cargo.toml` `[profile.release]` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`).
   - Optional local speedup: configure `mold`/`lld` linker and `sccache` in your personal `~/.cargo/config.toml` rather than committing them to repo `.cargo/config.toml` (CI runners and offline release builds do not preinstall them).

## Nuxt UI v4 + Tailwind CSS v4 Cheat-Sheet (Mandatory for Wave 3+)

All Wave 3 migrations MUST use **Nuxt UI v4** + **Tailwind CSS v4** syntax — never hallucinate v2/v3 props (`v-model` on modals, `:options`, `UFormGroup`, `UToggle`, `UDivider`, or `tailwind.config.js`).

| Component / API | Required v4 Usage | Avoid (v2/v3 Legacy) |
| --- | --- | --- |
| `UModal` / `USlideover` | `v-model:open="isOpen"`, slots `#default`, `#header`, `#body`, `#footer`, `#content` | `v-model="isOpen"`, flat content without `#body` |
| `USelect` / `USelectMenu` | `:items="options"`, `value-key="value"`, `label-key="label"`, `v-model="selected"` | `:options="..."`, `option-attribute` |
| `UTable` | Built-in `@tanstack/vue-table`: `:data="rows"`, `:columns="cols"` (`TableColumn<T>[]`), slots `#<col>-cell`, `#empty` (pair with `@tanstack/vue-virtual` for >500-row admin/finance lists) | `:rows="..."`, `#<col>-data` |
| `UCommandPalette` | `v-model:search-term="q"`, `:groups="groups"` | `:commands="..."` |
| `UButton` | `color="primary\|neutral\|error\|success\|warning\|info"`, `variant="solid\|outline\|soft\|subtle\|ghost\|link"`, `size="xs\|sm\|md\|lg\|xl"`, `icon="i-lucide-..."`, `trailing-icon`, `loading`, `to` | `color="gray\|red"`, `lucide-vue-next` imports |
| `UCard` | Slots `#header`, `#default`, `#footer` | Custom card wrappers duplicating tokens |
| `UForm` / `UFormField` | `<UForm :state="state" :schema="zodSchema">` + `<UFormField name="email" label="E-Mail">` | `<UFormGroup>` |
| Controls & Layout | `USwitch`, `USeparator`, `UDropdownMenu`, `UPopover`, `UTooltip`, `UBadge`, `UAlert`, `UTabs`, `UAccordion`, `UPagination`, `USkeleton`, `UAvatar`, `UProgress` | `UToggle`, `UDivider`, `UDropdown` |
| Toasts & Theme | `const toast = useToast(); toast.add({ title, description, color })`; root `<UApp>` / `<UTheme>` | Custom toast stores |
| Icons (Iconify) | `icon="i-lucide-calendar"` or `<UIcon name="i-lucide-calendar" />` | `import { Calendar } from 'lucide-vue-next'` |

- **Tailwind CSS v4 tokens:** Configure `@import "tailwindcss";`, `@import "@nuxt/ui";`, and `@theme { ... }` in `frontend/app/assets/main.css` (and defaults in `frontend/app/app.config.ts`). Use semantic v4 classes (`bg-default`, `bg-elevated`, `text-default`, `text-muted`, `border-default`); do NOT introduce `tailwind.config.js` or raw hex colors in components.
- **Large SFC decomposition rule:** Any Vue SFC exceeding **400 LOC** (e.g., `CourseAdminEditDialog.vue`) MUST be split into a thin `.vue` template plus an extracted composable (e.g., `useCourseAdminForm.ts`) and focused subcomponents.

See [docs/AGENTS.md](docs/AGENTS.md) for full authorization, privacy, i18n, comment, Git, and approval rules.
