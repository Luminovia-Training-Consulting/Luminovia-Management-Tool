# Luminovia Hostinger production deployment

The single live production instance is **https://cms.luminovia.org**, fully self-hosted on the existing **Hostinger KVM 1** (4 GB RAM, 1 vCPU, 50 GB disk). No paid upgrade is authorised. Treat this host, its database, Storage objects, and backups as containing real customer data; use isolated local fixtures for development and load testing. The legacy `development` environment label and `cms-dev-*` release tags are compatibility identifiers for this host.

## Repository layout and stack

- `compose.yml` / `Caddyfile`: static frontend (`/opt/luminovia-portal/www/current` mounted at `/srv`, immutable shared assets at `/srv/assets`), `zstd`/`gzip` HTTP compression (exempting auth and secret-bearing endpoints), and HTTPS/API route allowlist.
- `selfhost/compose.yml`: private official Supabase services (PostgreSQL, Auth, PostgREST, Realtime, Storage, and Caddy `api-gw`) and loopback Mailpit; active PostgreSQL 17.12 is pinned by immutable digest (`supabase/postgres:17.12.0.000@sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de`). Base upstream provenance is recorded in [supabase/upstream-provenance.json](supabase/upstream-provenance.json) and PG 17.12 acceptance in [selfhost/postgres-upgrade-provenance.json](selfhost/postgres-upgrade-provenance.json).
- Schema 5 (`native-compose-v1`) omits the retired Edge Runtime (`functions`), Studio, postgres-meta, Supavisor, imgproxy, Analytics/Vector, and external S3. Native Rust binaries (`luminovia-api`, consolidated `luminovia-worker` with `--mail-relay`, `--mail-relay-health`, `--notices`, `--push`, `--webhook`, and `--website-enquiry` subcommands, separate `luminovia-removal-auth`, `luminovia-h5p`, and `luminovia-storage-export`, plus `luminovia-maintenance`, `luminovia-updater`, and `luminovia-reader`) serve all application APIs, mail relay, PDF rendering (embedded DejaVu Sans; notices in `deploy/hostinger/licenses/DejaVu/`), and scheduled jobs.
- `backups/extension-recovery.json`: reviewed extension-recovery baseline metadata.
- `instance.json`: nonsecret deployment identity and current capacity (10 GiB total storage, 1 GiB per owner; the 100 MiB file limit is not KVM 1 load acceptance for future ~100 GB / 15–25 user sizing).
- `finance/`: systemd units, socket proxies, worker drop-ins, and Compose overlays (`native-mail.yml`, `native-removal-auth.yml`, `native-database.yml`).
- `maintenance/` / `updates/` / `monitoring/`: daily OS update script, deployment monitor units, updater units, and Rust uptime checks.

See the [native route registry](../../docs/NATIVE_API.md) and [API reference](../../docs/API_REFERENCE.md) for route contracts.

## Network and Auth prefix agreement

- External Docker network: `luminovia-portal-backend` (create before starting either Compose project). The edge Caddy joins this network and proxies `/backend/` to `api:8000` (stripping `/backend`). Internal `api-gw` runs Caddy (`caddy:2-alpine`, `selfhost/caddy/Caddyfile`, `mem_limit: 64m`, `nc -z 127.0.0.1 8000` healthcheck, conditional `@ws_apikey` guard), replacing Envoy, carries aliases `api-gw`, `envoy`, `kong`, and `api`, enforces API-key checks (including opaque `sb_*` key translation when configured), allowlists `/auth/v1/*`, `/rest/v1/*`, `/realtime/v1/websocket`, `/storage/v1/*`, and explicit `/functions/v1/*` paths (`503` in native mode where outer Caddy handles Unix sockets), and keeps `/auth/v1/admin` blocked (`404`). (Note: `deploy/academy/compose.override.yml`'s `api-ingress` remains a separate Envoy service.)
- Internal mail relay (`luminovia-worker --mail-relay`) shares the Auth network namespace (`127.0.0.1:2525` inside that namespace, `127.0.0.1:2526` loopback host port for worker SMTP); Mailpit UI stays loopback-only on `127.0.0.1:8025`. Explicit upstream SMTP `4xx`/`5xx` replies normalize to sanitized `451`/`550` without leaking provider text; mid-`DATA` drops are treated as uncertain and never auto-retried. Provider SMTP/IMAP credentials live in Supabase Vault (configured under **Administration → Mail**).
- Required Auth URL settings for the `/backend` prefix (`Auth v2.197.0`):

  ```text
  SUPABASE_PUBLIC_URL=https://cms.luminovia.org/backend
  API_EXTERNAL_URL=https://cms.luminovia.org/backend/auth/v1
  SITE_URL=https://cms.luminovia.org
  MAILER_URLPATHS_INVITE=/backend/auth/v1/verify
  MAILER_URLPATHS_CONFIRMATION=/backend/auth/v1/verify
  MAILER_URLPATHS_RECOVERY=/backend/auth/v1/verify
  MAILER_URLPATHS_EMAIL_CHANGE=/backend/auth/v1/verify
  ```

- Leave `GOTRUE_MAILER_EXTERNAL_HOSTS` unset. Restrict redirects to `/auth/callback` and `/auth/password` without wildcards. Public signup, anonymous accounts, phone signup, and autoconfirm stay disabled. Serve repository templates at `/mail-templates/invite.html` and `/mail-templates/recovery.html`.
- Preserve Supabase Vault chat encryption secrets separately with database recovery material; missing Vault keys fail closed. Never place server env files, JWKS, database dumps, or account handoffs in release artifacts, `www/`, or Git.

## Initial configuration and Compose commands

Generate secrets once into a root-owned mode-`0700` private directory (creates three mode-`0600` files: `selfhost.env`, `selfhost.env.notification.env` disabled by default, and `.public.env` containing only `NUXT_PUBLIC_SUPABASE_URL` and `NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`):

```sh
sudo /opt/luminovia-portal/finance/luminovia-maintenance --generate-env \
  --output /opt/luminovia-portal/private/selfhost.env \
  --portal-origin https://cms.luminovia.org \
  --api-origin https://cms.luminovia.org/backend \
  --data-dir /opt/luminovia-portal/data
```

Inspect or apply mail-relay settings on an existing installation (never overwrites unrelated settings):

```sh
sudo /opt/luminovia-portal/finance/luminovia-maintenance --configure-mail-relay /opt/luminovia-portal/private/selfhost.env
sudo /opt/luminovia-portal/finance/luminovia-maintenance --configure-mail-relay /opt/luminovia-portal/private/selfhost.env --apply
```

Validate or start Compose using explicit paths (never run `down -v`):

```sh
portal_repo=/opt/luminovia-portal/source
portal_env=/opt/luminovia-portal/private/selfhost.env
docker compose \
  --project-name luminovia-supabase \
  --project-directory "$portal_repo/deploy/hostinger/selfhost" \
  --env-file "$portal_env" \
  -f "$portal_repo/deploy/hostinger/selfhost/compose.yml" \
  config --quiet
```

Verify configuration locally (no running containers or cloud contact; append `-- --gateway-routing` to test Caddy gateway routing in a networkless container):

```sh
cargo run --locked --manifest-path backend/Cargo.toml --example selfhost_check
```

## Migration and readiness order

Use `PORTAL_RUST_STORAGE_ONLY=1`, `PORTAL_RUST_PACKAGE=1`, and `PORTAL_KVM_BASELINE=d9d0bed6` for Schema 5 releases. Before opening traffic, confirm `auth.users`, `storage.buckets`, `storage.objects`, private bucket policies, and the `supabase_realtime` publication. Do not replay historical application SQL on the live host.

## Privileged MFA rollout and recovery

GoTrue TOTP transport (`--enable-authenticator` / optional `--enable-authenticator-security-notices`, or `PORTAL_TOTP_ENABLED=true`) is disabled by default; the PostgreSQL policy starts `disabled`.

1. Rehearse on an isolated candidate with two active privileged accounts and Mailpit capture. Transition via the operator-only database functions:

   ```sql
   select private.set_authenticator_policy('enrolment');
   select private.set_authenticator_policy('required');
   ```

2. Verify unpaired accounts are blocked from `required` enforcement and privileged grants, password recovery still demands the enrolled factor, and nonprivileged accounts keep password-only login.
3. For a lost device under `required` mode, verify identity out of band, suspend the account if compromise is suspected, list and delete only the lost factor via the GoTrue admin SDK (`auth.admin.mfa.listFactors` / `auth.admin.mfa.deleteFactor`), revoke sessions, verify old AAL2 tokens fail, and re-enrol a replacement factor. Keep a second independent privileged account enrolled at all times.

## Publishing a release manually

The automatic publisher uses successful `Portal checks` and `Security analysis` push runs for the exact current `main` commit and retries hourly. An authorised operator can publish from a clean `main` checkout with pinned Node, the latest stable Rust toolchain, Docker, and the two public build variables:

```sh
GH_REPO=Luminovia-Training-Consulting/Luminovia-Management-Tool \
TARGET_SHA="$(git rev-parse HEAD)" \
bash scripts/reconcile-cms-release.sh --local
```

This runs `./portal test` first, resumes only a matching workflow-owned draft, and verifies the immutable release tag plus `cms-release.tar.gz` and `cms-release.json` digests. If publishing manually via GitHub UI, save as a draft, attach both files, verify SHA-256 digests, and publish; source archives alone are rejected by the updater.

### Historical source compatibility and image planning

- The 784 baseline migrations through `20261213161000` are sealed in `supabase/migration-history.gz` (`CMS_INSTALLED_BASELINE=d9d0bed6` / `PORTAL_KVM_BASELINE=d9d0bed6`). Storage-only releases reject loose SQL files and verify the full installed prefix digest before planning changes. Forward packages carry only later SQL files and cannot bootstrap fresh installs.
- Because active Schema 5 storage-only releases (`PORTAL_RUST_STORAGE_ONLY=1`, `storage-d9d0bed6-v1`) reject loose files under `supabase/migrations/`, optional read-performance indexes (such as additive `CREATE INDEX CONCURRENTLY IF NOT EXISTS` tuning on `course_runs`, `course_sessions`, `global_events`, `personal_events`, `job_sessions`, `jobs`, `course_templates`, `assignment_sessions`, `job_claims`, `course_enrolments`, `company_participant_memberships`, `academy_course_instructors`, `lecturer_topics`, and `invitation_requests`) must be applied as operator DBA maintenance outside the sealed migration baseline rather than committed as loose SQL files. Generate the idempotent DDL (which must be executed outside a transaction block with `psql -v ON_ERROR_STOP=1 -f <file>`) via `luminovia-maintenance --emit-dba-indexes`.
- During storage-only activation, `luminovia-maintenance --plan-runtime-images` evaluates installed vs. candidate Compose images inside a transient sandbox; `--edge-retirement` returns pinned module-group digests matching `backend/crates/luminovia-domain/src/edge_inputs.rs` to safely remove unmodified retired Edge adapters.
- Immutable asset collisions (`immutable_asset_collision`), missing assets (`missing_index_asset`), or checksum mismatches (`release_file_mismatch`) abort switching before changing `/srv/current`. Full updates require existing `data/storage` (`storage_directory_unavailable` fails closed).

## Native services, timers, and workers

All units and drop-ins live under `deploy/hostinger/finance/` and stay opt-in/disabled until explicitly approved and provisioned with dedicated `NOINHERIT` PostgreSQL logins and private `0600` credential files. Mail, notices, push, webhook, and website-enquiry services share the consolidated `luminovia-worker` binary via subcommands while retaining dedicated OS users, groups, systemd units, and `RuntimeDirectory` separation (`luminovia-removal-auth`, `luminovia-h5p`, and `luminovia-storage-export` remain separate binaries). Queue wakeups use direct session-mode PostgreSQL `PgListener` (`LISTEN/NOTIFY` via transactional `emit_pg_notify`), a 30–60s safety sweep (default 45s), and a dedicated non-starving `wait_queue` IPC semaphore:

- **API/proxy ingress (`luminovia-finance`, `luminovia-*-proxy.{service,socket}`, `luminovia-invite-http`, `luminovia-deletions-http`, `luminovia-website-enquiry.service` running `luminovia-worker --website-enquiry`):** serve direct portal, company, login, invite, deletion, branding, course-document, integration, LTI, and website-enquiry routes over Unix sockets. Controlled in `private/selfhost.env` with `PORTAL_RUST_RUNTIME=1`, `PORTAL_RUST_READER_LOGIN`, `PORTAL_RUST_COMMAND_LOGIN`, and per-family `PORTAL_RUST_<FAMILY>_WORKER=1` / `PORTAL_RUST_<FAMILY>_LOGIN` (`mail`, `webhook`, `removal`, `files`, `platform`, `entry`, `launch`).
- **Mail relay isolation (`native-mail.yml`):** set `PORTAL_RUST_MAIL_WORKER=1`, `PORTAL_RUST_MAIL_GID`, and place the matching IPC key at `/etc/luminovia/mail-relay/ipc.key` (UID `10001`, mode `0600`, under root-owned `0700` dir).
- **Persistent event-driven delivery daemons:** `luminovia-notices.service` (`luminovia-worker --notices --run --watch` email outbox), `luminovia-push.service` (`luminovia-worker --push --run --watch` Web Push; AES128GCM + ES256 VAPID), and `luminovia-webhook.service` (`luminovia-worker --webhook --watch`).
- **Scheduled timers:** `luminovia-maintenance.timer` (retention), `luminovia-publication.timer` (courses/jobs; `PORTAL_RUST_PUBLICATION=1`), and `luminovia-auth-events.timer`.
- **Optional course start alerts (`luminovia-alerts.{service,timer}`):** runs every 10 minutes UTC (max 50 policies/batch). Provision `luminovia-alerts` Linux account and `NOINHERIT` login `luminovia_alerts`, review SQL from `luminovia-maintenance --emit-alerts-views`, store secrets under `/etc/luminovia/alerts/`, stop legacy `pg_cron` job `portal-course-start-alerts`, verify `portal_alerts.legacy` is empty, set `LUMINOVIA_ALERTS=starts-v1` + `starts-v1.approved`, and set `PORTAL_RUST_ALERTS=1` in `selfhost.env`.
- **Optional webhook worker (`luminovia-webhook.service`, running `luminovia-worker --webhook --watch`):** dedicated non-root `luminovia-webhook-relay` account with `/run/luminovia-webhook/webhook.sock`, `PORTAL_RUST_WEBHOOK_WORKER=1`, `PORTAL_RUST_WEBHOOK_LOGIN`, and `LUMINOVIA_WEBHOOK_WORKER_KEY_FILE`. Preflight config with `luminovia-worker --webhook --check` and TLS destination pinning with `luminovia-worker --webhook --check-destination '<organisation-id>/course-sync'`.
- **Optional private PostgreSQL socket (`native-database.yml` / `native-database.conf`):** requires `local all all scram-sha-256` HBA, `cron.use_background_workers=on`, empty group `luminovia-db-clients`, and root-owned mode-`0700` `/usr/local/libexec/luminovia-native-database` pinned by `PORTAL_RUST_DB_GUARD_SHA256`. Prepare closed gate `/run/luminovia-postgres` (`0700`) and child `socket` (`2710`) with `--database-socket --prepare <logins>`, recreate `db` with `native-database.yml`, run `--verify`, open parent to `0710`, run `--check`, and persist closed-at-boot tmpfiles rules. Set `PORTAL_RUST_DB_SOCKET=1` in `selfhost.env`. On failure or reboot, keep clients stopped and parent closed at `0700` until verified.

### Web Push key administration

Use the one-shot operator (separate `luminovia_push_operator` `NOINHERIT` login restricted to the local Unix socket; never exposed to workers or browsers). Review and install `luminovia-maintenance --emit-push-views` (`portal_push` schema), set `LUMINOVIA_INSTALLATION_ID`, `LUMINOVIA_INVOICE_DB_SOCKET`, `LUMINOVIA_INVOICE_DB_DATABASE`, and `LUMINOVIA_PUSH_OPERATOR_DB_PASSWORD_FILE`, then pipe JSON on stdin to `luminovia-maintenance --configure-web-push`:

```json
{
  "expected_public_key": "unconfigured",
  "expected_enabled": false,
  "p_public_key": "<base64url-uncompressed-P-256-public-key>",
  "p_enabled": true
}
```

Use `unconfigured` only on initial setup; subsequent changes pass the currently installed key/state. Rotating the key deactivates all active devices and increments consent versions atomically so users re-consent.

## Daily verified maintenance, checkpoints, and OS updates

- **Candidate PRs:** `.github/workflows/daily-maintenance.yml` runs at `02:41 UTC` (manual dispatch supported; `signature_probe_only` verifies App signing). Only fixed dependency/version/image files change; passing candidates must clear `./portal test` and the retained-data upgrade check, then open one signed PR with `type:dependencies`, `area:devops`, and `risk:high` (no bypass of review or required checks; see [CONTRIBUTING](../../docs/CONTRIBUTING.md)).
- **Retained-data upgrade check (100% Rust, no Node dependency):**

  ```sh
  cargo run --locked --manifest-path backend/Cargo.toml --bin luminovia-maintenance -- \
    --daily-updates candidate-check --run \
    --baseline-root "$BASELINE_ROOT" \
    --baseline-commit 1de544d872706eebc95a942a1956254ed87ae40d
  ```

  Focused unit tests: `cargo test --locked --manifest-path backend/Cargo.toml -p luminovia-ops --lib maintenance::daily_updates::`.
- **Atomic checkpoints and VPS/platform backups:** production recovery relies on VPS/platform-level backups combined with updater-managed `update_backup` and `runtime-checkpoint-v2`. Install the reviewed Linux `luminovia-maintenance` binary at `/usr/local/libexec/luminovia-native-database` (root, `0700`; verify `--runtime-checkpoint-version` = `runtime-checkpoint-v2` and `--update-backup-version` = `update-backup-v1`) and pin its SHA-256 in `PORTAL_RUST_CHECKPOINT_SHA256` (matching `PORTAL_RUST_DB_GUARD_SHA256` when socket/image guard is active). Full updates fence public traffic, export `database.dump`/`roles.sql`/`storage.tar`, capture physical mount checkpoints, and roll back via `renameat2(RENAME_EXCHANGE)` if activation fails before reopening. Interrupted exchanges leave the API closed—inspect `rollback-state/manifest.json`, `copies`, and `failed-state` before manual intervention. Post-reopen failures require `--once --retry-failed --package ... --manifest ...` for the exact failed prerelease.
- **PostgreSQL image preflight:** `--postgres-preflight-plan TREE` and `--postgres-preflight` verify stopped writers, fresh backups, SHA-256 row digests (`backups/database-queries.json`), and collation catalogs in a networkless copy (current cap 1 GiB PGDATA; migrations enforce 5s lock / 3m statement / 4m tx limits, 15m batch budget, and 2 GiB free reserve).
- **Daily OS updates:** `maintenance/configure-os-daily.sh --apply` configures official Ubuntu stable/security/updates packages at `03:00 UTC` under the global maintenance lock; `luminovia-required-reboot.timer` schedules required kernel reboots at `03:30 UTC` (`04:30` Frankfurt winter / `13:30` Brisbane). The paid Hostinger daily full-VM backup requires explicit purchase approval; keep off-host recovery keys independent of the VPS.
- **Installed release diagnostic (offline, root-only):**

  ```sh
  sudo /opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --installed
  systemctl list-timers luminovia-update.timer apt-daily-upgrade.timer luminovia-required-reboot.timer
  ```

  Inspect `private/updates/state.json` and unit journals; never print environment secrets.

## Monitoring, uptime, and capacity measurements

- **Independent HTTPS uptime:** [cms-uptime.yml](../../.github/workflows/cms-uptime.yml) runs at `:07`, `:22`, `:37`, and `:52` UTC when repository variable `CMS_UPTIME_ORIGIN=https://cms.luminovia.org` is set. Optional Slack alerts require `CMS_UPTIME_ALERT_WEBHOOK` (secret, `hooks.slack.com` only) and `CMS_UPTIME_ALERTS_ENABLED=true`.
- **Host deployment monitor:** polls every 5 minutes via `luminovia-maintenance --deployment-monitor --once` (optional `--recover-stateless` restarts an unhealthy `api-gw` at most once per incident with a 6-hour cooldown). Install `maintenance/luminovia-deployment-monitor.{service,timer}` into `/etc/systemd/system/`, enable with `systemctl enable --now luminovia-deployment-monitor.timer`, and inspect with:

  ```sh
  monitor=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance
  sudo "$monitor" --deployment-monitor --once
  sudo "$monitor" --deployment-monitor --status
  sudo "$monitor" --release-status --installed
  sudo "$monitor" --release-status --check
  ```

  Status lives at `/opt/luminovia-portal/private/deployment-monitor/status.json`. Optional incident email uses root-owned mode-`0600` `/opt/luminovia-portal/private/deployment-monitor/smtp.json` (`host`, `username`, `password`, `recipient`; implicit TLS on port 465, at most one attempt per incident).
- **Bounded load & monitoring tests:** run `LUMINOVIA_QA_LOAD_SESSIONS=15 ./portal test --phase system` (or `25`), `cargo test --locked --manifest-path backend/Cargo.toml --example qa_load` ([qa_load](../../backend/examples/qa_load/main.rs)), and `cargo test --locked --manifest-path deploy/hostinger/monitoring/Cargo.toml`.
- For sustained production sizing (~100 GB documents, 15–25 concurrent users), measure p50/p95/p99 latency, peak disk/RAM, quota rejections, observed RPO/RTO from an independent isolated restore, and mail/push queue ages against approved thresholds.
