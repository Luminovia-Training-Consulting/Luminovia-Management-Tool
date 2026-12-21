# React to Nuxt migration inventory

The root React client remains the production entry point. The Nuxt SPA is a parallel client for the internal portal and customer-managed Academy edition. **Live-backend acceptance across all roles and editions is tracked separately; keep both editions in the release plan until cutover is signed off.**

This snapshot counts distinct URL patterns in [portal routes](../src/app/portal-routes.tsx) and [Academy routes](../src/app/academy-routes.tsx). Join nested paths, count each layout and its index once, and include redirects and the wildcard. The portal has 100 declarations with 97 distinct patterns. Academy has 22 declarations with 22 patterns. [Nuxt pages](app/pages) now contain **69 `.vue` page files** plus route aliases (`definePageMeta`) and centralized legacy redirects in [router.options.ts](app/router.options.ts) (**0 Missing routes**). Compare each edition separately whenever a route, alias or navigation guard changes.

**Implemented (mocked)** means a Nuxt page and unit/Playwright coverage exist against mocked RPCs and require live-backend verification. **Partial** means a Nuxt page covers part of the workflow. **Related** means a different URL or embedded control covers some functionality. Paths in the first column are React URLs.

## Atomic Design inventory

Enforced on every build via [conformance.ts](scripts/conformance.ts) (`npm run check`): zero raw colors, zero `<style>` or inline styles, zero raw form controls outside `ui/`, zero data/routing hooks outside `templates/` and `pages/`, and strict downward dependencies (`ui -> atoms -> molecules -> organisms -> templates -> pages`).

| Layer | Directory | Components |
| --- | --- | --- |
| UI primitives | `app/components/ui/` | 16 (includes `Alert`, `Separator`, `Label`, `Dialog`, `Tabs`, `DataTable`) |
| Atoms | `app/components/atoms/` | 9 (`PageHeader`, `StatusNotice`, `KeyValue`, `EmptyHint`, `FieldLabel`, `JsonPreview`, `MetricLink`, `SearchField`, `ThemePicker`) |
| Molecules | `app/components/molecules/` | 81 |
| Organisms | `app/components/organisms/` | 113 |
| Templates | `app/components/templates/` | 164 (all ≤ 318 lines) |
| Pages | `app/pages/` | 69 (thin wrappers; all largest routes extracted to templates) |

## Internal portal

| React paths | Nuxt coverage | Blocker and next step |
| --- | --- | --- |
| `/login`, `/auth/callback` | Implemented (mocked), shared login page | Verify invitation, recovery, MFA and session expiry with actual Auth templates and gateway settings. |
| `/auth/password` | Implemented (mocked), `account-password.vue` (`/auth/password`) | Verify direct and saved recovery links end-to-end without forwarding sensitive query values. |
| `/help`, `/reset-status` | `/help` implemented (role/LMS-filtered, deep-link checks, HTTP troubleshooting); `/reset-status` redirects via `admin-reset.vue` | Keep public help verified across editions; verify reset progress flow. |
| `/lti/authorize`, `/lti/selection` | Implemented (mocked): `lti-authorize.vue`, `lti-selection.vue`, `CourseLtiTools.vue` (tab `lti` in `CourseWorkspace.vue`), `LtiToolForm.vue`, `LtiSelectionCard.vue`, `lti.ts` | Verify live OIDC launch, `learning-lti` function and deep-link publication against an external LTI 1.3 tool. |
| `/api/swagger`, `/api/docs`, `/api` | Implemented (mocked): `api-swagger.vue`, `api-docs.vue`, `api-hub.vue`, `DeveloperApiView.vue`, `ApiCatalogueBrowser.vue`, `ApiOperationRow.vue`, `developer-api.ts` | Verify static `/api/openapi.json` and `/api/explorer.json` assets and authenticated try-it calls in staging. |
| `/` | Implemented (mocked), role-aware dashboard & agenda | Verify live role-specific summaries, actions and navigation across all 5 roles. |
| `/welcome`, `/client` | Redirect via `router.options.ts` -> `/` | Verify company-role entry and history replacement. |
| `/jobs`, `/jobs/:id` | Implemented (mocked), `jobs.vue` / `job-board.vue` + `/jobs/:id` redirect | Verify direct job links, application, withdrawal and eligibility transitions against live Rust API. |
| `/replacements`, `/availability` | Redirect via `router.options.ts` -> `/jobs` and `/calendar` | Confirm legacy redirects in production gateway. |
| `/calendar` | Implemented (mocked), `calendar.vue` + tools/exchange | Verify date windows, time zones, scheduling, availability editing and calendar exchange live by role. |
| `/chats` | Redirect via `router.options.ts` -> `/chat` (history, send, read, archive, download) | Verify room access, uploads and Realtime updates against live stack. |
| `/chats/forum`, `/forum` | Implemented (mocked), `forum.vue` / `forum-redirect.vue` | Verify moderation and legacy thread links live. |
| `/search` | Implemented (mocked), `search.vue` | Verify permission-filtered global search and deep links live. |
| `/courses` | Implemented (mocked), `courses/index.vue` + `courses/exchange.vue` (embedded PDFs skipped on JSON import) | Verify live CBW 3-file import, planning, export and deletion preview. |
| `/courses/:id/workspace`, `/learning` | Implemented (mocked): redirect in `router.options.ts` (maps `#course-lti` to `section=lti`), `CourseWorkspace.vue`, `CourseRoom.vue`, `CourseAssignments.vue`, `CourseSubmissions.vue`, `CourseLtiTools.vue`, `lms.vue` (alias `/learning`) | Verify upload (`assignment-submission`, `course-submission`), download (`participant_submission`) and grading live against `luminovia-api`. |
| `/lms`, `/my-reviews`, `/delivery` | Implemented (mocked): `lms.vue`, `my-reviews.vue`, `delivery.vue` | Verify tabs, reviews and class log signing live. |
| `/readiness`, `/readiness/:id` | Implemented (mocked), `readiness.vue` (`/readiness/:id?`) | Verify resolution actions live. |
| `/support`, `/support/:id`, `/assistance`, `/wiki` | Implemented (mocked): `support.vue`, `support-ticket.vue`, `assistance.vue` (`PageHeader` + `/api` link + `HelpCatalog.vue` / `HelpBrowser.vue`); `/wiki` redirects via `router.options.ts` (`help`/`support` -> `/assistance`, else `/chats/forum`) | Verify live ticket history/replies and legacy wiki query forwarding. |
| `/finance` | Implemented (mocked): `@reconcile` opens `FinanceReconciliation.vue` (staff) or downloads `assignment_confirmation` PDF (personal); `?invoice=new` deep link | Verify live `assignment_finance_reconciliation` and PDF download against `luminovia-api`. |
| `/finance/accounting`, `/finance/exports`, `/finance/analytics`, `/finance/analytics/learning` | Implemented (mocked): `finance-reports.vue`, `FinanceLedger.vue` (`?invoice=new` link), `FinanceAnalyticsExports.vue` on `/exports` | Verify live CSV/JSON exports and analytics scoping. |
| `/client/finance`, `/client/finance/accounting`, `/client/finance/exports`, `/client/finance/analytics`, `/client/finance/analytics/learning` | Implemented (mocked) via `finance-reports.vue` company scope | Verify company membership checks and cross-company isolation live. |
| `/timesheets`, `/accounting`, `/analytics`, `/analytics/learning` | Redirect / legacy routes | Verify finance redirects preserve scope and filters. |
| `/files` | Implemented (mocked): `files.vue` + `FileDetails.vue` with verified `%PDF-` preview (no `sandbox` attribute) | Verify real CBW PDF preview/download and SHA-256 integrity live. |
| `/profile` | Implemented (mocked), `profile.vue` | Verify concurrent edits, evidence upload and owner checks live. |
| `/profile/contracts`, `/contracts` | Implemented (mocked), `profile-contracts.vue` & `contracts.vue` | Verify scope-aware legacy routing live. |
| `/notifications` | Implemented (mocked), `notifications.vue` | Verify audience filtering, read actions and deep links live. |
| `/announcements` | Implemented (mocked), `announcements.vue` | Verify audience selection live. |
| `/settings`, `/security` | Implemented (mocked), `settings.vue` (alias `/security`) | Verify preferences and MFA/security controls live. |
| `/people`, `/people/:id` | Implemented (mocked), `people.vue` & `person-detail.vue` (`commercial_people` POST fix applied) | Verify records, roles and lock actions live. |
| `/clients`, `/admin/clients` | Implemented (mocked), `companies.vue` (aliases `/clients`, `/admin/clients`) | Verify memberships and paginated access live. |
| `/control-center`, `/workbench` | Implemented (mocked), `control-center.vue` & `workbench.vue` | Verify online operations and closeout follow-up live. |
| `/topics` | Implemented (mocked), `topics.vue` | Verify taxonomy management live. |
| `/enquiries`, `/enquiries/:id`, `/changes`, `/changes/:id` | Implemented (mocked), `enquiries.vue` & `changes.vue` | Verify queues, decisions and conflict handling live. |
| `/admin`, `/admin/operations`, `/admin/directory`, `/admin/platform` | Implemented (mocked), `admin.vue`, `admin-operations.vue`, `admin-directory.vue`, `admin-platform.vue` | Verify authorization and denied states live. |
| `/admin/platform/json`, `/admin/platform/branding`, `/admin/platform/lms` | Implemented (mocked), `admin-json.vue`, `admin-branding.vue`, `admin-lms.vue` | Verify JSON validation/import, branding and LMS settings live. |
| `/admin/platform/support`, `/admin/platform/support/:id` | Implemented (mocked), `admin-support.vue`, `admin-support-ticket.vue` | Verify staff-only isolation live. |
| `/admin/files`, `/admin/platform/files` | Implemented (mocked), `admin-files.vue` (alias `/admin/platform/files`) | Verify staff file operations live. |
| `/admin/finance` | Implemented (mocked), `finance.vue` alias `/admin/finance` | Verify staff route, authorization and invoice management live. |
| `/admin/finance/accounting`, `/admin/finance/incoming`, `/admin/finance/exports`, `/admin/finance/analytics`, `/admin/finance/analytics/learning` | Implemented (mocked): `FinanceIncoming.vue` (`"Alle"` filter), `FinanceAnalyticsExports.vue`, `finance-reports.vue` | Verify incoming review decisions, accounting, exports and audit checks live. |
| `/admin/assignments`, `/admin/assignment-customer` | Implemented (mocked), `admin-assignment-customer.vue` | Verify assignment decisions and customer settings live. |
| `/admin/people`, `/admin/accounts` | Implemented (mocked), `admin-accounts.vue` (alias `/admin/people`) | Verify staff account administration live. |
| `/admin/contracts`, `/admin/mail` | Implemented (mocked), `admin-contracts.vue`, `admin-mail.vue` | Verify contracts and mail delivery recovery live. |
| `/admin/white-label`, `/admin/reset`, `/reset` | Implemented (mocked), `admin-white-label.vue`, `admin-reset.vue` | Verify setup and reset safeguards live. |
| `/admin/deletions`, `/admin/audit`, `/admin/announcements` | Implemented (mocked), `admin-deletions.vue`, `admin-audit.vue`, `announcement-admin.vue` | Verify `course_run`/`course_template` deletion permissions (`PORTAL_RUST_DELETIONS_INGRESS=1`, `LUMINOVIA_REMOVAL_SCOPE`) live. |
| `/orders`, `/templates` | Implemented (mocked), `orders.vue`, `templates.vue` (`mayDeleteRun` checks `access.kinds.includes('course_run')`) | Verify non-admin `courses.manage` run removal and restricted template removal live. |

## Academy

Customer-managed Academy routes exist in `frontend/app/pages/` (`administration/index.vue`, `academy-audit.vue` -> `/administration/audit`, `academy-mail.vue` -> `/administration/mail`, `academy-access.vue` -> `/support/access`, `timetable.vue`, plus `/assistance` and `/help` enabled in `navigation.ts`). Live multi-tenant Academy acceptance remains required before switching any production entry point.

## Authentication and resilience

- [portal-auth.ts](app/lib/portal-auth.ts) preserves the active verified session/permissions on transient `502`/`503`/`408`/network failures during background refresh and `TOKEN_REFRESHED` rotation, while still failing closed on cold init, explicit `401`/`403`/`42501`/`PT401`/`PT403`/`PGRST301`, `SIGNED_OUT`, and `portal_access === false`.
- [useScopedRpc.ts](app/composables/useScopedRpc.ts) and [useNotices.ts](app/composables/useNotices.ts) read the latest access token at call time instead of aborting mounted reads on JWT rotation.
- [table-transfer.ts](app/lib/table-transfer.ts) maps HTTP statuses, timeouts and network errors to specific messages rather than raw `TRANSFER_FAILED`.

## Verification gates

1. Preserve [root CI](../.github/workflows/ci.yml) for React quality build, type checking, lint, formatting, integrity, coverage and Rust feature tests. The `nuxt-frontend` CI job now runs `npm ci --prefer-offline`, `npm run check`, `npm run typecheck`, `npm test`, and `npm run build` in `frontend/` on every run and is required by `release-cms.needs` (leaving the React `quality`..`coverage` slice and `verify`/`verify-browser` gates unchanged).
2. Static output uses `app.buildAssetsDir: '/assets/'` in [nuxt.config.ts](nuxt.config.ts) to align with the immutable `/assets/*` cache header in [Caddyfile](../deploy/hostinger/Caddyfile) and native asset packaging rules, with isolated Rolldown vendor chunks (`supabase`, `reka-ui`, `lucide-vue-next`, `luxon`). Always remove the generated `frontend/dist` symlink after local builds if not needed.
3. From `frontend/`: run `npm ci`, `npm run check`, `npm run typecheck`, `npm test`, and `npm run build`.
4. Run mocked browser checks with `CHROME_CHANNEL=chrome npm run e2e` (4 viewport/theme projects per spec).
5. For live-stack testing against `./portal start` + `luminovia-api`, use `NUXT_DEV_BACKEND_TARGET` (optional Vite `/backend` proxy in [nuxt.config.ts](nuxt.config.ts)) and [playwright.live.config.ts](playwright.live.config.ts). Static builds leave `NUXT_DEV_BACKEND_TARGET` unset.
6. **Cutover status**: The Nuxt client is still parallel to the root React production entry point. Full live-backend acceptance across isolated Rust services, Auth, workers, database and storage fixtures for all 5 roles (`admin`, `management`, `lecturer`, `company`, `participant`), Academy multi-tenancy, cross-company isolation, write persistence, PDF integrity (SHA-256), and real load latency must pass before switching production traffic or retiring the React client.
