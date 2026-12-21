# Luminovia Portal

<img src="../public/brand/luminovia-logo-full.webp" alt="Luminovia Training &amp; Consulting" width="240">

[![CMS and LMS](https://img.shields.io/badge/CMS%20%2F%20LMS-172b4b)](#what-the-application-covers)
[![Installable PWA](https://img.shields.io/badge/Installable-PWA-172b4b)](#install-the-app)
[![Languages: German and English](https://img.shields.io/badge/Languages-DE%20%2F%20EN-172b4b)](#what-the-application-covers)
[![Self-hosted](https://img.shields.io/badge/Deployment-Self--hosted-172b4b)](#documentation)

A bilingual German/English management application for Luminovia Training & Consulting. The **Nuxt 4** (`frontend/`), **Tailwind CSS v4**, **shadcn-vue**, and **Atomic Design** web application runs on a **100% Rust** (`backend/`) and **Supabase** (PostgreSQL, Auth, Storage, Realtime) backend. It connects teaching offers and atomic whole-block claims with courses, calendars, private collaboration, format-validated private files, and contract/invoice tracking. Format validation is the default. Operators can require private malware scanning for new document uploads. [Configure document scanning](FILE-MALWARE-SCANNING.md)

This repository contains the application and its local/self-hosted tooling. The public [Luminovia website](https://luminovia.org/) is a separate brand reference. Development acceptance does not establish production readiness.

## Run locally

The [browser configuration example](../deploy/local/.env.example) contains public settings only. Keep local overrides in the project root and out of Git.

Use Linux, Rust `1.100.1`, Docker Engine and Docker Compose for the backend and local runtime, plus the Node version in [.node-version](../.node-version) and npm for the Nuxt 4 frontend and Playwright browser tests. Complete acceptance also requires util-linux `flock` and `age`/`age-keygen`. The backend is 100% Rust + Supabase (no Python 3, no Edge Functions, and no Node.js in the backend).

```sh
git clone https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool.git
cd Luminovia-Management-Tool
npm ci && npm --prefix frontend ci
./portal start
```

Open [the local portal](http://127.0.0.1:5173). The launcher delegates to the Rust CLI (`luminovia-ops`), installs locked frontend dependencies when needed, and starts PostgreSQL, Supabase Auth/Storage/Realtime, the Rust backend API and workers, Mailpit, and the Nuxt frontend. It preserves existing data. First initialization seeds fictional accounts; use `./portal credentials` to list the fictional email addresses and verify each available local password. Local authentication emails go to [Mailpit](http://127.0.0.1:54324).

```sh
./portal status
./portal stop          # Stop owned services; retain data
./portal restart
./portal reset         # Confirm deletion and leave the local portal stopped
```

The development API uses port `54321`. Private runtime state and credentials stay in ignored `.local/`; do not share them in issues or screenshots. A persistent volume is not a backup.

## Preview the latest main

```sh
./portal github        # Fetch exact latest main into a separate persistent preview
./portal github status
./portal github stop
```

Open [the separate preview](http://127.0.0.1:5373); its API uses `56321`. It preserves its own accounts and files and leaves normal development data alone. `./portal github test` checks freshly fetched main in a separate QA checkout. Fetch failures and migrations requiring review stop explicitly.

## Install the app

On iPhone or iPad, open the portal in Safari and choose **Share → Add to Home Screen**. If Safari shows **Open as Web App**, leave it on, then tap **Add**. The portal also shows these steps in the browser. [Apple’s Safari guide](https://support.apple.com/guide/iphone/open-as-web-app-iphea86e5236/27/ios/27)

Web Push on iPhone and iPad requires iOS or iPadOS 16.4 or later and a home-screen installation. Open the installed app and enable Push for the device in your account settings. [WebKit guidance](https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/)

Open **More** on mobile or expand the sidebar on desktop to see the version of the loaded frontend. The number advances with the first-parent history of `main` and is embedded in the build. A checkout with incomplete Git history can display the short commit ID instead.

## What the application covers

See the [feature catalogue](FEATURES.md) for the full inventory across editions.

| Workflow                                                                           | Guide                                                                                                                                                                                                                                         |
|------------------------------------------------------------------------------------|-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| Teaching offers, filters, saved views, confirmed claims, cancellation and handover | [Jobs](GUIDE.md#section-job-discovery), [lifecycle](GUIDE.md#section-job-lifecycle), [handover](GUIDE.md#section-assignment-handover)                                                                                                         |
| Templates, customer runs, learning resources, readiness and teaching delivery      | [Courses](GUIDE.md#section-course-building-blocks), [workspace](GUIDE.md#section-course-learning-workspace), [readiness](GUIDE.md#section-course-readiness), [delivery](GUIDE.md#section-teaching-delivery)                                   |
| Personal/global calendar, availability, ICS and read-only connections              | [Calendar](GUIDE.md#section-calendar), [availability](GUIDE.md#section-availability), [connections](GUIDE.md#section-calendar-connections)                                                                                                    |
| Private chat, format-validated files, forum discussions and scoped search          | [Chat](GUIDE.md#section-chat), [files](GUIDE.md#section-files), [knowledge](GUIDE.md#section-user-guide-wiki-and-forum)                                                                                                                       |
| Accounts, qualifications, private compensation, contracts and finance              | [Accounts API](API_REFERENCE.md#account-http-facade), [qualifications](GUIDE.md#section-qualifications), [pricing](GUIDE.md#section-delegated-roles-pricing), [finance](GUIDE.md#section-user-guide-earnings-invoices-and-recorded-payments)  |
| Dashboard, inbox, preferences, announcements and operational tools                 | [Dashboard](GUIDE.md#section-personal-dashboard), [notifications](GUIDE.md#section-notifications), [support](GUIDE.md#section-support-desk), [private enquiries](GUIDE.md#section-website-enquiries), [workbench](GUIDE.md#section-workbench) |

Public `/help` provides searchable bilingual guidance. Start with the [user guide](GUIDE.md#section-user-guide) or complete [project guides](README.md#documentation).

PostgreSQL permissions and current resource membership are authoritative. Claims require online confirmation of all sessions, and accepted terms and compensation remain immutable. Private DMs, calendars and contracts have no blanket administrator read bypass. Files pass format/content validation and quarantine before authorized exact-version access. The browser receives only the public Supabase configuration, never service credentials.

## Develop and verify

```sh
npm ci && npm --prefix frontend ci
./portal check        # Fast Atomic Design conformance, typecheck, unit tests and static build; no service stack
./portal test         # Complete isolated local acceptance of this checkout
```

The complete command uses its own fictional data, credentials, ports and cleanup. Coordinate shared QA ownership; never stop another checkout's services. Unit tests and builds alone do not prove Auth, Storage, concurrency, browser, retained-data or physical-device behavior.

The native merge controller binds all required checks, actual system/browser/native execution, current-source security and independent review before its native merge request. It never rewrites the main ref or bypasses repository rules.

For a frontend build, set the public `NUXT_PUBLIC_SUPABASE_URL` / `NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY` (or compatibility `VITE_SUPABASE_URL` / `VITE_SUPABASE_PUBLISHABLE_KEY`) values. Synthetic values verify compilation only.

The production frontend uses **Nuxt 4**, **Vue 3**, **TypeScript**, **Tailwind CSS v4**, **shadcn-vue** (`reka-ui`), **Atomic Design**, **Zod**, and **Luxon**. The legacy React frontend has been retired; see the [completed Nuxt cutover record](../frontend/MIGRATION.md). Node.js and npm (`.node-version`) are strictly for the Nuxt 4 frontend build, static conformance checks, Vitest unit tests, and Playwright browser tests.

The backend runs **100% Rust `1.100.1`** and Supabase (PostgreSQL, Auth, Storage, Realtime). Check the [migration closeout record](architecture/revamp/migration-closeout.md) and the [Schema 5 cutover runbook](MIGRATION.md) for the installed runtime and release verification steps. The [native gateway](../deploy/hostinger/finance/README.md#native-gateway-without-the-edge-container) and [native deployment](../deploy/hostinger/finance/README.md) run all HTTP endpoints, workers, business commands, and reporting in Rust. The [storage-only profile](architecture/revamp/native-only-preflight.md) and [Hostinger Rust-only migration guide](../deploy/hostinger/MIGRATION_RUST_ONLY.md) document the production cutover.

### Repository layout

- **Frontend (`frontend/`):** Nuxt 4 + Atomic Design + Tailwind CSS v4 + shadcn-vue web application (`app/components/ui`, `atoms`, `molecules`, `organisms`, `templates`, `app/pages`, `app/lib`, `shared/`), static conformance checks (`scripts/conformance.ts`), Vitest unit suites (`tests/`), and Playwright desktop/mobile browser journeys (`e2e/`, `e2e-academy/`, `e2e-live/`).
- **Backend (`backend/`):** Rust `1.100.1` workspace for `luminovia-api`, workers (`luminovia-worker`, `luminovia-notices`, `luminovia-push`, `luminovia-webhook`, `luminovia-website-enquiry`), `luminovia-maintenance`, `luminovia-updater`, `luminovia-ops`, `luminovia-reader`, `luminovia-academy`, and `db`/`api`/`qa_smoke`/`ops_runtime_1` integration suites.
- **Database (`supabase/`):** Archived SQL history in `supabase/migration-history.gz`, forward migrations (when added), service config, and bilingual auth email templates.

## Documentation

- [Product requirements](PRODUCT.md)
- [Production-readiness evidence and implementation backlog](PRODUCTION-READINESS.md)
- [User guide](GUIDE.md) and [feature catalogue](FEATURES.md)
- [Frontend Nuxt 4 cutover record (complete)](../frontend/MIGRATION.md) and [frontend guide](../frontend/README.md)
- [Hosted CMS](../deploy/hostinger/README.md), [Rust-only KVM 1 migration guide](../deploy/hostinger/MIGRATION_RUST_ONLY.md), [Schema 5 cutover runbook](MIGRATION.md), and [customer Academy](../deploy/academy/README.md)
- [API reference](API_REFERENCE.md)

## Scope, contribution and operation

The [product specification](PRODUCT.md#section-product-spec) describes the target. Feature guides describe source behavior. Acceptance evidence applies to the revision tested.

Read [CONTRIBUTING](CONTRIBUTING.md) before opening an English issue or pull request. Application UI changes need German and English. See the [Security Policy](../SECURITY.md) or [report vulnerabilities privately](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/security/advisories/new). Use fictional data and customer-neutral examples throughout.

A merge does not publish a hosted PR deployment record. A push to `main` can trigger an automatic release to **cms.luminovia.org on KVM 1** only after the exact-main application and security runs pass; a separate manual exact-SHA dispatch is also available. See the [hosted CMS guide](../deploy/hostinger/README.md). Production, hosting/DNS changes, risky data operations and real-message delivery need their own authorization.

The current release is under the proprietary source-available terms in [LICENSE](../LICENSE).
