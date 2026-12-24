# Luminovia frontend

This latest stable **Nuxt SPA** (`frontend/`, `ssr: false`) is the sole production frontend for both the internal portal and the customer-managed Academy edition, built with Vue, Vue Router, TypeScript (`strict`, `noUnusedLocals`, `noUnusedParameters`, `noImplicitReturns`), Tailwind CSS v4, `@nuxt/ui` v4, Iconify (`@iconify-json/lucide`, bundled offline with `fallbackToApi: false`, zero external icon CDN requests), `@tanstack/vue-query` in-memory server-state caching, `@atlaskit/pragmatic-drag-and-drop`, `date-fns`, Zod, and Atomic Design (`atoms -> molecules -> organisms -> templates -> pages`). There are **0 `shadcn-vue`, `reka-ui`, `lucide-vue-next`, `luxon`, or `app/components/ui/`** files remaining. **Production runs 0 Node.js and 0 Deno** (100% compiled Rust binaries + Caddy + static Nuxt SPA + Supabase); Node.js and **npm** (strictly retained, exact `package-lock.json` pins) are confined to Nuxt / Vite / Vitest / Playwright / `oxlint` / `oxfmt` dev and CI builds.

## Development

Browser-only TypeScript schemas and helpers live in `shared/` and remain independent of the generated `.nuxt/` directory. Generated `ts-rs` Rust RPC contracts live in `shared/generated/rust/` (exported domain types plus `NativeRpcName`/`NativeRpcRequestMap`); regenerate them from the repository root with `npm run generate:ts-bindings` (invoking `luminovia-ci -- ts-bindings --write`) and verify drift with `npm run check:ts-bindings`. Run `npx tsc -p shared` from this directory to verify that the shared modules have no framework dependencies.

Client server-state caching lives in memory via `@tanstack/vue-query` (`app/lib/query-client.ts`, `app/plugins/vue-query.client.ts`, `app/composables/usePortalQuery.ts`); never persist private `/rest/v1/*` or `/functions/v1/*` responses to `localStorage`/`sessionStorage`, and always call `clearPortalQueries()` on logout, token loss, or user switch.

Use the repository Node version from [`.node-version`](../.node-version). Run `npm ci` here (or `npm ci && npm --prefix frontend ci` from the repository root). Configure only public values in the build environment:

- `NUXT_PUBLIC_SUPABASE_URL` (or compatibility `VITE_SUPABASE_URL`) is the portal API origin including `/backend`.
- `NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY` (or compatibility `VITE_SUPABASE_PUBLISHABLE_KEY`) is the matching public key.
- `NUXT_PUBLIC_BUILD_ID` is the reviewed commit identifier.

Run `npm run dev` for local development. Run `npm run check`, `npm run typecheck` (`strict`, `noUnusedLocals`, `noUnusedParameters`, `noImplicitReturns`), `npm test`, and `npm run build:prod` (or `npm run build:quality` to run `scripts/sync-dist.ts --budget`: initial entry/shell `<= 250 KiB` gzip, per-chunk `<= 600 KiB` gzip, strict `script-src 'self'` CSP, externalized `window.__NUXT__`, and zero external icon CDN requests) for verification. Run `npm run lint` (`oxlint . --max-warnings 0`) and `npm run format:check` (`oxfmt --check`) from the repository root; follow the [Mandatory Quality Gate](../docs/AGENTS.md#mandatory-quality-gate-before-finishing-any-task) and never bypass checks with inline suppression comments. Install the Playwright Chromium binary or set `CHROME_CHANNEL=chrome` and run `npm run e2e` (or `npm run e2e:academy`). Mocked browser tests intercept backend calls with synthetic responses; use [playwright.live.config.ts](playwright.live.config.ts) against `./portal start` or run `./portal test` from the repository root for live-stack verification.

## Shared UI and Atomic Design

The central theme is `app/assets/main.css` (`@import 'tailwindcss' source('../');`, `@import '@nuxt/ui';`, `@theme inline { ... }`) paired with defaults in `app/app.config.ts`. The early theme script uses the same storage key as `useTheme`; keep the script on the same origin. Use semantic Tailwind CSS v4 utilities (`bg-default`, `bg-elevated`, `text-default`, `text-muted`, `border-default`), offline Iconify icons (`i-lucide-*`), `@nuxt/ui` v4 primitives, and typed variants.

[conformance.ts](scripts/conformance.ts) (`npm run check`) enforces the Atomic Design dependency hierarchy (`atoms -> molecules -> organisms -> templates -> pages`), zero raw colors, zero `<style>` or inline styles, zero raw form controls outside shared primitives, zero legacy `reka-ui`/`lucide-vue-next`/`components/ui/`/`useToast` imports, and zero data/routing hooks outside `templates/` and `pages/`. Extend existing components before adding new ones.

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
