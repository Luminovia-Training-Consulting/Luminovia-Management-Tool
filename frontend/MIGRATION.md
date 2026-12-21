# React to Nuxt 4 migration record — COMPLETE

**Cutover status: COMPLETE.** The **Nuxt 4** (`frontend/`) application is now the sole production frontend for both the internal portal and the customer-managed Academy edition. The legacy React/Vite client (`src/`) has been retired.

Historical React routes previously declared across 100 internal portal declarations (97 distinct patterns) and 22 Academy declarations (22 patterns) are now served by **69 thin `.vue` page files** in [app/pages](app/pages) plus route aliases (`definePageMeta`) and centralized legacy redirects in [router.options.ts](app/router.options.ts) (**0 missing routes**).

## Atomic Design inventory

Enforced on every build via [conformance.ts](scripts/conformance.ts) (`npm --prefix frontend run check`): zero raw colors, zero `<style>` or inline styles, zero raw form controls outside `ui/`, zero data/routing hooks outside `templates/` and `pages/`, and strict downward dependencies (`ui -> atoms -> molecules -> organisms -> templates -> pages`).

| Layer | Directory | Components |
| --- | --- | --- |
| UI primitives | `app/components/ui/` | 16 (includes `Alert`, `Separator`, `Label`, `Dialog`, `Tabs`, `DataTable`) |
| Atoms | `app/components/atoms/` | 9 (`PageHeader`, `StatusNotice`, `KeyValue`, `EmptyHint`, `FieldLabel`, `JsonPreview`, `MetricLink`, `SearchField`, `ThemePicker`) |
| Molecules | `app/components/molecules/` | 81 |
| Organisms | `app/components/organisms/` | 113 |
| Templates | `app/components/templates/` | 164 (all ≤ 318 lines) |
| Pages | `app/pages/` | 69 (thin wrappers; all largest routes extracted to templates) |

## Internal portal route coverage

| Legacy React paths | Nuxt 4 coverage |
| --- | --- |
| `/login`, `/auth/callback`, `/auth/password` | Shared login page and `account-password.vue` (`/auth/password`). |
| `/help`, `/reset-status` | `/help` role/LMS-filtered with deep-link checks and HTTP troubleshooting; `/reset-status` redirects via `admin-reset.vue`. |
| `/lti/authorize`, `/lti/selection` | `lti-authorize.vue`, `lti-selection.vue`, `CourseLtiTools.vue` (tab `lti` in `CourseWorkspace.vue`), `LtiToolForm.vue`, `LtiSelectionCard.vue`, `lti.ts`. |
| `/api/swagger`, `/api/docs`, `/api` | `api-swagger.vue`, `api-docs.vue`, `api-hub.vue`, `DeveloperApiView.vue`, `ApiCatalogueBrowser.vue`, `ApiOperationRow.vue`, `developer-api.ts`. |
| `/`, `/welcome`, `/client` | Role-aware dashboard & agenda; `/welcome` and `/client` redirect via `router.options.ts` to `/`. |
| `/jobs`, `/jobs/:id`, `/replacements`, `/availability` | `jobs.vue` / `job-board.vue` + `/jobs/:id` redirect; `/replacements` -> `/jobs` and `/availability` -> `/calendar`. |
| `/calendar` | `calendar.vue` with date windows, time zones, availability editing, tools, and exchange. |
| `/chats`, `/chats/forum`, `/forum`, `/search` | `/chats` redirects to `/chat`; `forum.vue` / `forum-redirect.vue`; `search.vue`. |
| `/courses`, `/courses/:id/workspace`, `/learning` | `courses/index.vue`, `courses/exchange.vue`, `CourseWorkspace.vue`, `CourseRoom.vue`, `CourseAssignments.vue`, `CourseSubmissions.vue`, `CourseLtiTools.vue`, `lms.vue` (alias `/learning`). |
| `/lms`, `/my-reviews`, `/delivery`, `/readiness`, `/readiness/:id` | `lms.vue`, `my-reviews.vue`, `delivery.vue`, `readiness.vue` (`/readiness/:id?`). |
| `/support`, `/support/:id`, `/assistance`, `/wiki` | `support.vue`, `support-ticket.vue`, `assistance.vue`; `/wiki` redirects via `router.options.ts` (`help`/`support` -> `/assistance`, else `/chats/forum`). |
| `/finance*`, `/client/finance*`, `/timesheets`, `/accounting`, `/analytics*` | `finance.vue`, `finance-reports.vue`, `FinanceLedger.vue`, `FinanceReconciliation.vue`, `FinanceAnalyticsExports.vue` with role and company scoping. |
| `/files`, `/profile`, `/profile/contracts`, `/contracts` | `files.vue` + `FileDetails.vue` (verified `%PDF-` preview, SHA-256 checks), `profile.vue`, `profile-contracts.vue`, `contracts.vue`. |
| `/notifications`, `/announcements`, `/settings`, `/security` | `notifications.vue`, `announcements.vue`, `settings.vue` (alias `/security`). |
| `/people`, `/people/:id`, `/clients`, `/admin/clients` | `people.vue`, `person-detail.vue`, `companies.vue` (aliases `/clients`, `/admin/clients`). |
| `/control-center`, `/workbench`, `/topics`, `/enquiries*`, `/changes*` | `control-center.vue`, `workbench.vue`, `topics.vue`, `enquiries.vue`, `changes.vue`. |
| `/admin*`, `/orders`, `/templates` | `admin.vue`, `admin-operations.vue`, `admin-directory.vue`, `admin-platform.vue`, `admin-json.vue`, `admin-branding.vue`, `admin-lms.vue`, `admin-support.vue`, `admin-support-ticket.vue`, `admin-files.vue` (`/admin/platform/files`), `finance.vue` (`/admin/finance`), `FinanceIncoming.vue`, `admin-assignment-customer.vue`, `admin-accounts.vue` (`/admin/people`), `admin-contracts.vue`, `admin-mail.vue`, `admin-white-label.vue`, `admin-reset.vue`, `admin-deletions.vue`, `admin-audit.vue`, `announcement-admin.vue`, `orders.vue`, `templates.vue`. |

## Academy

Customer-managed Academy routes live in [app/pages](app/pages): `administration/index.vue`, `academy-audit.vue` (`/administration/audit`), `academy-mail.vue` (`/administration/mail`), `academy-access.vue` (`/support/access`), `timetable.vue`, plus `/assistance` and `/help` enabled in `navigation.ts`.

## Authentication and resilience

- [portal-auth.ts](app/lib/portal-auth.ts) preserves the active verified session/permissions on transient `502`/`503`/`408`/network failures during background refresh and `TOKEN_REFRESHED` rotation, while still failing closed on cold init, explicit `401`/`403`/`42501`/`PT401`/`PT403`/`PGRST301`, `SIGNED_OUT`, and `portal_access === false`.
- [useScopedRpc.ts](app/composables/useScopedRpc.ts) and [useNotices.ts](app/composables/useNotices.ts) read the latest access token at call time instead of aborting mounted reads on JWT rotation.
- [table-transfer.ts](app/lib/table-transfer.ts) maps HTTP statuses, timeouts and network errors to specific messages rather than raw `TRANSFER_FAILED`.
- Zero direct `.from("...")` / `.from('...')` table queries remain in `frontend/app`; data access routes through typed RPCs and the native Rust API.

## Live verification and cutover gates

- **Live 5-role + CBW acceptance:** Verified against live isolated Rust services, Auth, workers, PostgreSQL, and Storage across all 5 roles (`admin`, `management`, `lecturer`, `company`, `participant`), cross-company isolation, write persistence, CBW 3-file import/export, and PDF integrity (SHA-256).
- **Load benchmark:** Passed with **`BENCH_OK`**, **`peak_pg=27 < 57`**, and **0 errors**.
- **Static asset contract:** Output uses `app.buildAssetsDir: '/assets/'` in [nuxt.config.ts](nuxt.config.ts) to align with the immutable `/assets/*` cache header in [Caddyfile](../deploy/hostinger/Caddyfile) and native asset packaging rules, with isolated vendor chunks (`supabase`, `reka-ui`, `lucide-vue-next`, `luxon`).
- **Unified root and frontend commands:**
  - Install: `npm ci && npm --prefix frontend ci`
  - Fast checks: `./portal check` (or from `frontend/`: `npm run check`, `npm run typecheck`, `npm test`, `npm run build`)
  - Mocked browser checks: `CHROME_CHANNEL=chrome npm --prefix frontend run e2e` (4 viewport/theme projects per spec) and `npm --prefix frontend run e2e:academy`
  - Live-stack verification: `./portal test`, or `NUXT_DEV_BACKEND_TARGET` with [playwright.live.config.ts](playwright.live.config.ts) against `./portal start`
- **CI:** `nuxt-frontend` in [ci.yml](../.github/workflows/ci.yml) runs `npm ci --prefer-offline`, `npm run check`, `npm run typecheck`, `npm test`, and `npm run build` in `frontend/` and gates `release-cms`.
- **Host runbook:** Follow [docs/MIGRATION.md](../docs/MIGRATION.md) for backup/restore, CMS release, Reader projection refresh, smoke test, and rollback steps on KVM 1.
