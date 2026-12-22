# Luminovia frontend

This **Nuxt 4** (`4.7.1`) application (`frontend/`) is the sole production frontend for both the internal portal and the customer-managed Academy edition, built with Vue `3.5.48`, Vue Router `5.7.6`, TypeScript `6.0.3`, Tailwind CSS `4.3.5`, shadcn-vue (`shadcn-nuxt` `2.9.0`, `reka-ui` `2.12.0`), Zod `4.6.7`, and Atomic Design (69 route pages; 440 components: 24 `ui`, 11 `atoms`, 85 `molecules`, 136 `organisms`, 184 `templates`). **Production runs 0 Node.js and 0 Deno** (100% compiled Rust binaries + Caddy + static Nuxt 4 SPA + Supabase); Node.js is strictly confined to Nuxt 4 / Vite / Vitest / Playwright / ESLint / Prettier dev and CI builds.

## Development

Browser-only TypeScript schemas and helpers live in `shared/` and remain independent of the generated `.nuxt/` directory. Generated `ts-rs` `12.0.1` Rust RPC contracts live in `shared/generated/rust/` (13 files, 346 exported domain types plus `NativeRpcName`/`NativeRpcRequestMap`, 306 RPCs in `NativeRpcRequestMap`); regenerate them from the repository root with `npm run generate:ts-bindings` and verify drift with `npm run check:ts-bindings`. Run `npx tsc -p shared` from this directory to verify that the shared modules have no framework dependencies.

Use the repository Node version `26.15.1` from [`.node-version`](../.node-version). Run `npm ci` here (or `npm ci && npm --prefix frontend ci` from the repository root). Configure only public values in the build environment:

- `NUXT_PUBLIC_SUPABASE_URL` (or compatibility `VITE_SUPABASE_URL`) is the portal API origin including `/backend`.
- `NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY` (or compatibility `VITE_SUPABASE_PUBLISHABLE_KEY`) is the matching public key.
- `NUXT_PUBLIC_BUILD_ID` is the reviewed commit identifier.

Run `npm run dev` for local development. Run `npm run check`, `npm run typecheck` (`strict`, `noUnusedLocals`, `noUnusedParameters`, `noImplicitReturns`), `npm test`, and `npm run build:prod` (which packages `.output/public` via `scripts/sync-dist.ts`) for verification. Run `npm run lint` and `npm run format:check` from the repository root; follow the [Mandatory Quality Gate](../docs/AGENTS.md#mandatory-quality-gate-before-finishing-any-task) and never bypass checks with inline suppression comments. Install the Playwright Chromium binary or set `CHROME_CHANNEL=chrome` and run `npm run e2e` (or `npm run e2e:academy`). Mocked browser tests intercept backend calls with synthetic responses; use [playwright.live.config.ts](playwright.live.config.ts) against `./portal start` or run `./portal test` from the repository root for live-stack verification.

## Shared UI and Atomic Design

The central theme is `app/assets/main.css`. The early theme script uses the same storage key as `useTheme`; keep the script on the same origin. Use semantic Tailwind CSS v4 utilities, Lucide icons (`lucide-vue-next` `1.0.0`), shared shadcn-vue primitives, typed variants, and `cn` for class merging.

[conformance.ts](scripts/conformance.ts) (`npm run check`) enforces the Atomic Design dependency hierarchy (`ui -> atoms -> molecules -> organisms -> templates -> pages`), zero raw colors, zero `<style>` or inline styles, zero raw form controls outside `ui/`, and zero data/routing hooks outside `templates/` and `pages/`. Extend existing components before adding new ones.

## Release boundary

The static client in `.output/public` (staged by [sync-dist.ts](scripts/sync-dist.ts)) requires SPA fallback, public callback routes (`/auth/callback`, `/auth/password`), immutable `/assets/*` headers, and the native Rust backend services (`backend/`). The setup action requires the staff account reader projection and matching API. Template removal requires the scoped removal worker. Never enable a feature based solely on a client flag; the Rust service and PostgreSQL remain authoritative for authorization and state changes.

## Local course import preview check

To validate a real JSON or ZIP sample without submitting it, set `COURSE_IMPORT_SAMPLE` to its local path and run the focused Vitest test from `frontend/`.

```powershell
$env:COURSE_IMPORT_SAMPLE = "C:/path/to/course.zip"
npm test -- tests/course-import-sample.test.ts
Remove-Item Env:COURSE_IMPORT_SAMPLE
```

The check is skipped when the variable is absent. It reports package positions and readiness only. A successful preview does not verify a production transfer or database write.
