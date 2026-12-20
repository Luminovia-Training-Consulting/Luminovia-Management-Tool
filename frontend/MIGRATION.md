# React to Nuxt migration inventory

The root React client remains the production entry point. The Nuxt SPA is a parallel client for the internal portal. **No group has passed full parity acceptance.** Keep both editions in the release plan.

This snapshot counts distinct URL patterns in [portal routes](../src/app/portal-routes.tsx) and [Academy routes](../src/app/academy-routes.tsx). Join nested paths, count each layout and its index once, and include redirects and the wildcard. The portal has 100 declarations with 97 distinct patterns. Academy has 22 declarations with 22 patterns. [Nuxt pages](app/pages) contain 13 pages plus one callback alias. Compare each edition separately whenever a route, alias or navigation guard changes.

**Partial** means a Nuxt page covers part of the workflow. **Related** means a different URL or embedded control covers some functionality and the old link is unresolved. **Missing** means there is no corresponding page. **Redirect** means the legacy mapping still needs a compatibility test and implementation. Paths in the first column are React URLs.

## Internal portal

| React paths | Nuxt coverage | Blocker and next step |
| --- | --- | --- |
| `/login`, `/auth/callback` | Partial, shared login page | Verify invitation, recovery, MFA and session expiry with actual Auth templates and gateway settings. |
| `/auth/password` | Related, password step in `/login` | Handle direct and saved recovery links without forwarding sensitive query values. |
| `/help`, `/reset-status` | Missing | Add public help and reset progress outside the authenticated shell. |
| `/lti/authorize`, `/lti/selection` | Missing | Restore launch authorization and deep-link selection with validated origin, state and session handling. |
| `/api/swagger`, `/api/docs`, `/api` | Missing | Restore standalone docs, explorer and assistance tab with original access gates. |
| `/` | Partial, seven-day agenda | Restore role-specific dashboard summaries, actions and navigation. |
| `/welcome`, `/client` | Redirect | Replace history with `/` and verify company-role entry. |
| `/jobs`, `/jobs/:id` | Partial list and history, related detail inspector | Support direct job links and verify application, withdrawal and eligibility transitions. |
| `/replacements`, `/availability` | Redirect | Restore targets `/jobs` and `/calendar` respectively. |
| `/calendar` | Partial, scoped agenda and detail | Compare date windows, time zones, scheduling, availability editing and calendar exchange by role. |
| `/chats` | Related, `/chat` has history, send, read, archive and download | Preserve conversation links and verify room access, uploads and delivery updates. |
| `/chats/forum`, `/forum` | Missing | Restore forum navigation, moderation and legacy thread links. |
| `/search` | Missing | Add permission-filtered global search and result links. |
| `/courses` | Partial, course list and detail inspector | Restore section navigation, planning and edit controls. Verify scoped assignment and document access. |
| `/courses/:id/workspace`, `/learning` | Missing | Implement workspace entry, learning content, progress and enrollment checks. |
| `/lms`, `/my-reviews`, `/delivery` | Missing | Preserve LMS tabs and legacy review and class log entry points. |
| `/readiness`, `/readiness/:id` | Missing | Port course readiness list, detail and resolution actions. |
| `/support`, `/support/:id`, `/assistance`, `/wiki` | Missing | Restore assistance hub, wiki links, ticket history and replies. |
| `/finance` | Partial, invoice totals and filtered history | Verify personal billing, generation and lifecycle actions against finance services. |
| `/finance/accounting`, `/finance/exports`, `/finance/analytics`, `/finance/analytics/learning` | Missing | Implement personal ledgers, exports and both analytics scopes. |
| `/client/finance`, `/client/finance/accounting`, `/client/finance/exports`, `/client/finance/analytics`, `/client/finance/analytics/learning` | Missing | Restore company membership checks and company-only reporting. Never substitute staff data. |
| `/timesheets`, `/accounting`, `/analytics`, `/analytics/learning` | Redirect | Restore finance redirects and preserve scope and supported filters. |
| `/files` | Missing | Add library, version, sharing and upload workflows. Embedded downloads only cover specific documents. |
| `/profile` | Partial, name, contact, time zone, single bio and read-only qualifications and evidence | Add evidence upload and request completion. Verify concurrent edits, owner checks and legacy bilingual bio handling. |
| `/profile/contracts`, `/contracts` | Missing | Restore personal contracts and scope-aware legacy routing. |
| `/notifications` | Partial, paginated inbox with unread filter and local search | Verify audience filtering and implement read actions and deep links. |
| `/announcements` | Missing | Implement announcements and audience selection. |
| `/settings`, `/security` | Missing | Restore preferences and security controls including the settings redirect. |
| `/people`, `/people/:id` | Partial directory and setup status, missing detail route | Restore personal records, qualifications, role changes and lock actions with separate permission checks. |
| `/clients`, `/admin/clients` | Related, `/companies` lists companies, contacts and authorized members with eligible setup resend | Verify memberships and paginated access. Port management, imports and exports and retain old URLs. |
| `/control-center`, `/workbench` | Missing | Restore online operations and course closeout follow-up with state checks. |
| `/topics` | Missing | Restore taxonomy management and dependent selections. |
| `/enquiries`, `/enquiries/:id`, `/changes`, `/changes/:id` | Missing | Implement queues, detail links, decisions and conflict handling. |
| `/admin`, `/admin/operations`, `/admin/directory`, `/admin/platform` | Missing | Restore authorized administration hubs and denied states. |
| `/admin/platform/json`, `/admin/platform/branding`, `/admin/platform/lms` | Missing | Port online configuration, JSON validation and import preview, branding and LMS settings. |
| `/admin/platform/support`, `/admin/platform/support/:id` | Missing | Keep staff ticket queues and actions separate from personal support. |
| `/admin/files`, `/admin/platform/files` | Missing | Implement staff file operations and legacy redirect. |
| `/admin/finance` | Related, staff mode in `/finance` | Restore staff route, authorization and invoice management. |
| `/admin/finance/accounting`, `/admin/finance/incoming`, `/admin/finance/exports`, `/admin/finance/analytics`, `/admin/finance/analytics/learning` | Missing | Restore incoming invoice review, accounting, exports and staff analytics with audit checks. |
| `/admin/assignments`, `/admin/assignment-customer` | Missing | Implement assignment decisions and customer settings. Personal orders lack these controls. |
| `/admin/people`, `/admin/accounts` | Related, `/people` has setup resend for eligible accounts | Restore legacy lecturer links and full staff account administration. Verify denied and completed accounts. |
| `/admin/contracts`, `/admin/mail` | Missing | Restore staff contracts, mail administration and delivery recovery. |
| `/admin/white-label`, `/admin/reset`, `/reset` | Missing | Restore setup and reset safeguards, confirmation and reset alias. |
| `/admin/deletions`, `/admin/audit`, `/admin/announcements` | Missing | Implement privileged review, audit and publishing workflows. Template removal has a narrower scope. |
| `/*` | Missing | Add equivalent standalone unknown-route handling and verify direct reloads. |

Two additional Nuxt entry points have no exact React route. `/orders` shows confirmed assignments and linked before/after files. Check upcoming and monthly windows, current access and blocked files. `/templates` exposes the course library and a restricted removal workflow. Verify preview, confirmation, worker availability and rejection of out-of-scope requests. Neither entry replaces a staff administration page.

## Academy

Nuxt has no Academy-specific route tree or edition switch. Every group below lacks Academy acceptance. Matching internal paths can show the wrong workspace. Keep Academy on its existing entry point.

| React paths | Blocker and next step |
| --- | --- |
| `/login`, `/auth/callback`, `/auth/password` | Verify Academy identity, branding, access policy, recovery and return destination before sharing the portal flow. |
| `/help`, `/support/access` | Restore public help and Academy support access boundaries. |
| `/lti/authorize`, `/lti/selection` | Implement Academy launch and selection with tenant isolation. |
| `/`, `/courses`, `/learning`, `/courses/:id/workspace` | Restore both redirects to the learning hub and the enrolled learner workspace. |
| `/administration`, `/administration/audit`, `/administration/mail` | Restore administration permissions, audit and mail settings. |
| `/notifications`, `/timetable`, `/analytics/learning`, `/settings` | Implement Academy inbox, timetable, learning reports and preferences. |
| `/api`, `/api/docs`, `/api/swagger` | Restore Academy API tools and documentation gates. |
| `/*` | Verify standalone fallback without internal portal navigation. |

## Authentication and release blockers

- The [client plugin](app/plugins/portal.client.ts) and [shell](app/app.vue) expose only `/login` and `/auth/callback` before sign-in. Successful login goes to `/`. Test safe internal return destinations and public links before redirecting old traffic.
- Verify `human-login`, session exchange, `portal_access`, mandatory password setup, TOTP enrollment and challenge, and `get_my_permissions`. Test revoked access, sign-out and actor changes with pending reads. The API must enforce permissions independently of visible navigation.
- Test explicit token-hash confirmation and same-browser PKCE exchange. Check URL cleanup, invalid and reused tokens, neutral reset responses and one-time expiry after 24 hours in the Auth service. Setup resend requires the matching account reader and API exposing `can_resend_setup` and the setup mail template for `/auth/callback?setup=1`.
- Complete German and English coverage, keyboard and screen-reader testing, responsive layouts, offline snapshots and online-only action guards. Plan service-worker cache retirement and rollback. Use a separate test origin and keep the existing production service worker isolated.

## Verification gates

1. Preserve [root CI](../.github/workflows/ci.yml) for React quality build, type checking, lint, formatting, integrity, coverage and Rust feature tests. Run Nuxt checks separately from `frontend/`. A green root build alone provides no Nuxt acceptance.
2. Follow [frontend setup](README.md). Run `npm ci`, `npm run check`, `npm run typecheck`, `npm test` and `npm run build`. Require these checks and browser tests in CI before release. Verify generated `.output/public` on an isolated host with SPA fallback, callback routing and a separate `/backend` proxy.
3. Install Chromium with `npx playwright install chromium` or set `CHROME_CHANNEL=chrome` and run `npm run e2e`. The shell smoke test intercepts backend calls. Extend it for deep links, expired sessions, denied actions, mobile layouts and both themes.
4. Exercise each migrated workflow with isolated Rust services, Auth, workers, database and storage fixtures. Check positive and negative role cases, cross-company isolation, write persistence, actual test mailbox delivery and document version access. Record per-group evidence and rollback results before switching any release entry point.
