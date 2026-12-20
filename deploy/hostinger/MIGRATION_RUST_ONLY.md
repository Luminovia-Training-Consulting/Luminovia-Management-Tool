# Handbuch zur manuellen Migration auf das reine Rust-+Supabase-Backend (Hostinger KVM 1)

Dieses Betriebshandbuch beschreibt die manuelle Überführung der Produktivinstanz auf Hostinger **KVM 1** (`https://cms.luminovia.org`, Hostname `srv2163645.hstgr.cloud`, VM-ID `2163645`, Installationswurzel `/opt/luminovia-portal`) auf das reine **Rust- + Supabase-Backend (Schema 5 / `native-compose-v1`)** ohne Deno/Edge-Runtime, Python- oder Node.js-Backend-Dienste.

> **Wichtiger Statushinweis (`PRÜFEN` — Stand vor der ersten Live-Umschaltung)**
> Das Repository befindet sich am Ende der Rust-Migration. Alle Kommandos in diesem Leitfaden stammen direkt aus dem geprüften Quellcode. Wo zwischen Zielzustand, CI-Skripten und der konkreten KVM-1-Abnahme noch Prüfhinweise bestehen, sind diese explizit mit **`PRÜFEN`** markiert (insbesondere der reale Flag-Name `--edge-retirement`, die Monitor-Unit-Zuordnung sowie die noch ausstehende Live-KVM-1-Abnahme laut [Migrationsabschluss](../../docs/architecture/revamp/migration-closeout.md)).
> **Beleg-Konvention:** Mit `[Verifiziert: <Pfad>]` gekennzeichnete Angaben wurden direkt im Quellcode bzw. den Unit-/Compose-Dateien geprüft.

---

## Inhaltsverzeichnis

- [0. Voraussetzungen & Überblick](#0-voraussetzungen--überblick)
- [1. Pre-flight-Checkliste](#1-pre-flight-checkliste)
- [2. Backup & Restore-Rehearsal](#2-backup--restore-rehearsal)
- [3. Wartungsfenster & Gateway-Fence](#3-wartungsfenster--gateway-fence)
- [4. Binaries installieren/ersetzen & Systemd-Units umstellen](#4-binaries-installierenersetzen--systemd-units-umstellen)
- [5. Datenbank-Migrationen, Baseline & Reader-Projektionen](#5-datenbank-migrationen-baseline--reader-projektionen)
- [6. Edge-Functions-Stilllegung (`--edge-retirement` & Schema 5)](#6-edge-functions-stilllegung---edge-retirement--schema-5)
- [7. Konfiguration, Env-Änderungen & Secrets-Rotation](#7-konfiguration-env-änderungen--secrets-rotation)
- [8. Startreihenfolge, Health-Checks & Smoke-Tests](#8-startreihenfolge-health-checks--smoke-tests)
- [9. Rollback-Prozedur](#9-rollback-prozedur)
- [10. Post-Migration: Bereinigung, Monitoring, Timer & CI](#10-post-migration-bereinigung-monitoring-timer--ci)
- [11. Troubleshooting-Tabelle](#11-troubleshooting-tabelle)
- [12. Finale Abnahme-Checkliste](#12-finale-abnahme-checkliste)

---

## 0. Voraussetzungen & Überblick

### Was sich architektonisch ändert

1. **Entfallene Laufzeiten & Backend-Skripte `[Verifiziert: deploy/hostinger/selfhost/compose.yml, backend/src/bin/updater/compose.rs, backend/src/bin/updater/gateway.rs]`**
   - **Edge-Runtime (`functions` / Deno)** entfällt vollständig aus Docker Compose (Schema 5 `native-compose-v1`): kein `functions`-Container, kein `deno-cache`-Volume, keine TypeScript-Adapter mehr unter `supabase/functions/**`. Eingebettete PDF-Schriftlizenzhinweise bleiben unter `deploy/hostinger/licenses/DejaVu/{LICENSE-DejaVu.txt,README.md}`.
   - **Python- und Node.js-Backend-Helfer** sind durch kompilierte Rust-Binaries ersetzt:
     - `updater.py`, `package.mjs` → `luminovia-updater` + `scripts/revamp/migration-history` + `luminovia-release-check`
     - `deployment_monitor.py` → `luminovia-maintenance --deployment-monitor`
     - `pg_preflight.py`, `native-database.py` → `luminovia-maintenance --postgres-preflight` / `--database-socket` (Root-Guard `/usr/local/libexec/luminovia-native-database`)
     - `complete_backup.py`, `restore_complete.mjs` → `luminovia-maintenance --complete-backup` / `--restore-ops` + `migration-history recovery-reader`
     - `reset-live.py` → `luminovia-maintenance --reset-live` (im `PORTAL_RUST_STORAGE_ONLY=1`-Betrieb gesperrt; Caddy nutzt in Schema 5 `PORTAL_CADDY_RESET_PROFILE=portal_no_reset`)
     - `worker.py` (Mail), `worker.mjs` (Push/Webhook), `mail-relay.py`, `migrate-mail-relay-env.mjs` → `luminovia-notices`, `luminovia-push`, `luminovia-webhook`, `luminovia-worker --mail-relay`
     - `clamav`-Container → vollständig stillgelegt (`retired_runtime_service`); Formatvalidierung ist Standard, optionaler Virenscan läuft nur gegen einen lokalen Host-`clamd` auf `127.0.0.1:3310`.
     - Supabase-Init-Dateien `logs.sql` (Logflare), `pooler.sql` (Supavisor) und `webhooks.sql` (`pg_net`-Webhook-Trigger) entfallen in Schema 5; es bleiben 4 Initialisierer (`_supabase.sql`, `jwt.sql`, `realtime.sql`, `roles.sql`) `[Verifiziert: scripts/revamp/migration-history/src/runtime/owners.rs]`.
2. **Neue Rust-Binaries auf KVM 1 (`x86_64-unknown-linux-gnu`) `[Verifiziert: backend/Cargo.toml, scripts/revamp/migration-history/src/artifacts.rs]`**
   - **`deploy/hostinger/rust/`** (`--features finance-db,calendar-api`): `luminovia-academy`, `luminovia-api`, `luminovia-maintenance`, `luminovia-reader`, `luminovia-updater`, `luminovia-worker` (+ Build-Inventar `build.json` `[Verifiziert: scripts/revamp/migration-history/src/artifacts.rs]`).
   - **`deploy/hostinger/finance/`** (`--features finance-db,calendar-api`): `luminovia-removal-auth`, `luminovia-website-enquiry`, `luminovia-notices`, `luminovia-push`, `luminovia-webhook`; zusätzlich separat gebaut: `luminovia-h5p` (`--features h5p-runtime`).
   - **`deploy/hostinger/updates/`** (`--features revamp-tools`): `luminovia-release-check`.
   - **`/usr/local/libexec/luminovia-native-database`**: separat geprüfter Root-Build (`0700`) von `luminovia-maintenance` (`finance-db`) für `--runtime-checkpoint`, `--update-backup`, `--postgres-preflight` und `--database-socket`, gepinnt über `PORTAL_RUST_CHECKPOINT_SHA256` und `PORTAL_RUST_DB_GUARD_SHA256`.
   - **Distroless-Container `mail-relay`**: `gcr.io/distroless/cc-debian13:nonroot` mit Readonly-Bind-Mount von `../rust/luminovia-worker` (`--mail-relay`, `--mail-relay-health`), im Network-Namespace von `auth` `[Verifiziert: backend/src/bin/maintenance/native-relay.yml]`.
3. **Verbleibendes Node.js (ausschließlich Frontend-Build, Frontend-Statikchecks & Playwright-Browsertests in CI)** `[Verifiziert: .github/workflows/ci.yml, .github/workflows/automatic-cms-release.yml]`
   - Auf KVM 1 und in allen Backend-/Ops-Tools läuft **kein Node.js mehr**.
   - Das Vite/TypeScript-Frontend (`npm run build` bzw. `npx vite build` mit Node `26.13.1` aus `.node-version`) wird weiterhin in GitHub Actions (oder auf einer separaten Build-Maschine) gebaut und als statische Assets unter `site/` ausgeliefert; Node/npm dient darüber hinaus ausschließlich für `tests/frontend-checks/` und Playwright-Browsertests (`tests/e2e/`).
4. **Neue CI-, Test- und Release-Gates `[Verifiziert: .github/workflows/ci.yml, .github/workflows/auto-merge.yml, backend/Cargo.toml]`**
   - `luminovia-ci` (`--features ci-tools`): Subcommands `change-scope`, `pr-check`, `pr-auto-merge`, `pr-metadata`, `pr-previews`, `security-inventory`, `security-source-scan`.
   - `luminovia-ops` (`--features finance-db`): Subcommands `--runtime-test`, `--caddy-check`, `--local-seed`, `--local-api-check`, `--local-invite-check`, `--worker-dispatch`, `--memory-pressure`, `--validate-portal-registry`, etc.
   - `backend/tests/*` (`db`, `api`, `qa_smoke`, `ops_runtime_1`, `ops_local_runtime`, `cms_release_reconciliation`, etc.) ersetzen die alten Node-Test-Skripte.

### Offene Vorab-Prüfpunkte (`PRÜFEN`) im aktuellen Repo-Stand

1. **`PRÜFEN` (behoben) — `luminovia-updater` in `artifacts.rs` & Ablösung der `updater.py`-Verweise:**
   `deploy/hostinger/updates/luminovia-update.service` ruft `/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --once` auf `[Verifiziert: deploy/hostinger/updates/luminovia-update.service]`. `luminovia-updater` ist nun regulär in `SERVICES` in `scripts/revamp/migration-history/src/artifacts.rs` enthalten, alle Legacy-Verweise auf das gelöschte `updater.py` (`control/updater.py`) wurden in `backend/src/bin/updater/{config.rs,orchestrator.rs,packer.rs}`, `activation.rs` und `scripts/revamp/migration-history/src/runtime/{inputs.rs,retirement.rs}` entfernt, `packer.rs`/`tarball.rs` bewahren Modus `0755` für native Binaries und `UpdateController::install_controller()` ersetzt `deploy/hostinger/rust/luminovia-updater` nativ und atomar mit Modus `0755`. Lediglich beim manuellen Erst-Cutover auf KVM 1 muss `luminovia-updater` vorab mitgebaut/platziert werden (Abschnitt 4.2).
2. **`PRÜFEN` (behoben, Live-Abnahme offen) — `orchestrator.rs` Laufzeitverdrahtung für Schema 5 (`storage_only` / `no_edge` / `--plan-activation-v2`):**
   In `backend/src/bin/updater/orchestrator.rs` leiten `UpdateController::new()` und `apply()` nun `storage_only`, `no_edge`, `removal_accounts` und das `ComposeProfile` direkt aus `PORTAL_RUST_STORAGE_ONLY` und `PORTAL_RUST_NO_EDGE` in `private/selfhost.env` (konsistent gegen `private/web.env` geprüft) ab. Außerhalb von Tests ruft `activation_verifier_bytes()` den sandboxed Kandidaten `deploy/hostinger/rust/luminovia-maintenance --plan-activation-v2` auf (zusammen mit `--plan-runtime-images`, `--emit-database-probes`, `--check-database-collations`, `--verify-storage-routes`, `--render-native-clusters`, `--verify-native-compose`, `--verify-storage-history`, `--verify-monitor-unit` und `--edge-retirement`) und schreibt Schema-5-Ownership-Marker (`nativeComposeOwner`, `nativeRelayOwner`, `nativeFunctionOwner`) in `state.json`. Den ersten Schema-5-Cutover samt anschließendem `luminovia-update.service`-Lauf dennoch auf KVM 1 einmal kontrolliert prüfen.
3. **`PRÜFEN` — Flag-Name für Edge-Stilllegung:**
   Der reale Schalter heißt `luminovia-maintenance --edge-retirement` `[Verifiziert: backend/src/bin/luminovia-maintenance.rs]`, **nicht** `--edition-retirement`.
4. **`PRÜFEN` — Zwei Monitor-Unit-Dateien im Repo:**
   Sowohl `deploy/hostinger/maintenance/luminovia-deployment-monitor.service` (`TimeoutStartSec=5min`) als auch `deploy/hostinger/maintenance/luminovia-deployment-monitor-native.service` (`TimeoutStartSec=6min`) rufen identisch `luminovia-maintenance --deployment-monitor --once --recover-stateless` auf. `compose.rs` erwartet als Manifestpfad `deploy/hostinger/maintenance/luminovia-deployment-monitor.service` (während `packer.rs` in nativen Releases die `-native.service`-Variante unter diesem Manifestpfad verpackt) `[Verifiziert: backend/src/bin/updater/compose.rs, backend/src/bin/updater/packer.rs]`.
5. **`PRÜFEN` — Abgeschlossene Node→Rust-Testmigration & ausstehende Live-KVM-1-Abnahme:**
   Die früheren Node-/Python-Skripte (`scripts/*.mjs`, `*.py`) sind vollständig entfernt und durch `luminovia-ci`, `luminovia-ops` sowie `backend/tests/*` (z. B. `ops_runtime_1` mit `docs_and_policy`, `qa_smoke`) abgelöst; unter `scripts/` verbleiben neben den Rust-Werkzeugen (`scripts/revamp/migration-history`) nur noch gezielte Shell-Hilfsskripte (`scripts/verify-cms-release.sh`, `scripts/reconcile-cms-release.sh`, `scripts/db-test.sh`). Unabhängig von lokalen grünen Docker-Tests steht die reale Live-Abnahme auf KVM 1 laut [Migrationsabschluss](../../docs/architecture/revamp/migration-closeout.md) noch aus.

---

## 1. Pre-flight-Checkliste

Alle folgenden Prüfungen erfolgen **rein lesend** auf KVM 1 (als `root`) bzw. auf der separaten Build-Maschine, bevor Änderungen vorgenommen werden.

### 1.1 Ziel-Versionen & gepinnte Images abgleichen

| Komponente | Soll-Wert / Pin | Quelle im Repo |
| --- | --- | --- |
| **KVM 1 Kapazität** | 4 GB RAM, 1 vCPU, 50 GB Disk; Quota 10 GiB gesamt / 1 GiB je Owner | [instance.json](instance.json) |
| **Rust Toolchain (Builder)** | `1.100.1`, Target `x86_64-unknown-linux-gnu` (`ubuntu-22.04` / OpenSSL 3) | [Cargo.toml](../../backend/Cargo.toml), [artifacts.rs](../../scripts/revamp/migration-history/src/artifacts.rs) |
| **Node.js (nur CI-Frontend)** | `26.13.1` | [.node-version](../../.node-version) |
| **PostgreSQL** | `supabase/postgres:17.12.0.000@sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de` (`384m`) | [compose.yml](selfhost/compose.yml) |
| **Supabase Auth (GoTrue)** | `supabase/gotrue:v2.197.0@sha256:1736a63078f5922b198c4cbe50f80ab9a2d3b54fe8b7b6cfb2e9dc5dbbc12c6b` (`128m`) | [compose.yml](selfhost/compose.yml) |
| **PostgREST** | `postgrest/postgrest:v16.5@sha256:1347d7552b88f17832912c06afbf7c43209af6eeeb60834b04aae12c9bd9d5cc` (`128m`) | [compose.yml](selfhost/compose.yml) |
| **Realtime** | `supabase/realtime:v2.161.0@sha256:f5c0e0f330b8eb4d0d74b2f795d1f8e4bc9523fc9dc7ceb684a1968fc57cf414` (`256m`) | [compose.yml](selfhost/compose.yml) |
| **Storage API** | `supabase/storage-api:v1.95.0@sha256:833558845aafcfd493c33a4258cc8def1a7c6b3c20dd3b35aacfd2d89aa79558` (`256m`) | [compose.yml](selfhost/compose.yml) |
| **Envoy (`api-gw`)** | `envoyproxy/envoy:v1.40.2@sha256:8de97e654644827d62afdbf7e1d3dc9fee01a8690d410dd1c63a30dc6b6cecbb` (`128m`) | [compose.yml](selfhost/compose.yml) |
| **Mailpit (Dev-Sink)** | `axllent/mailpit:v1.33.1@sha256:aef2aacc11f075ec0fb6874275ee4a421e688e11a96ebb296134d1735c7761ce` (`64m`) | [compose.yml](selfhost/compose.yml) |
| **Caddy (`web`)** | `caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0` (`128m`) | [compose.yml](compose.yml) |
| **Mail-Relay (`mail-relay`)** | `gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd` (`96m`) | [native-relay.yml](../../backend/src/bin/maintenance/native-relay.yml) |
| **Host-Tools auf KVM 1** | Docker Engine + Compose v2, `systemd`, `flock`, `age`, `psql` im DB-Container; optional `clamd` (`127.0.0.1:3310`) | [backups/README.md](backups/README.md) |

### 1.2 Speicherplatz, Zeitsynchronisation, DNS & Dateisystem auf KVM 1 prüfen

Auf KVM 1 als `root` ausführen `[Verifiziert: orchestrator.rs, complete_backup.rs, maintenance/README.md, native-only-preflight.md]`:

```bash
# 1. Plattenplatz prüfen: mindestens 5 GiB frei für Complete-Backup, sowie Staging-Puffer (2*DB + 2*Release + 2 GiB)
df -h /opt/luminovia-portal /var/backups /var/lib/docker

# 2. Same-device-Layout zwischen /opt/luminovia-portal und Docker-Volumes prüfen (für renameat2 / runtime-checkpoint-v2)
stat -c '%d %m' /opt/luminovia-portal /opt/luminovia-portal/data /var/lib/docker/volumes

# 3. UTC-Synchronisation & Systemzeit prüfen (Pflicht wegen JWT, Leases, Einladungsfristen, UTC-Timern)
timedatectl status

# 4. Docker-Netzwerk, laufende Container & vorhandene age-Installation prüfen
docker network inspect luminovia-portal-backend >/dev/null && echo "network ok"
docker ps --format 'table {{.Names}}\t{{.Image}}\t{{.Status}}'
which age && age --version
which flock && systemctl --version | head -n 1

# 5. DNS & öffentliche TLS-Erreichbarkeit von außen / lokal gegenprüfen
dig +short cms.luminovia.org A
# Optional (nur falls H5P aktiviert): Wildcard-DNS für PORTAL_H5P_RUNTIME_DOMAIN prüfen
```

### 1.3 Inventar aller Geheimnisse, Env-Dateien & Pfade

Vor Beginn sicherstellen, dass der Bestand auf KVM 1 vollständig erfasst ist (niemals Klartext-Werte in Protokolle drucken!) `[Verifiziert: selfhost/README.md, finance/README.md, native-only-preflight.md]`:

```bash
# Bestehenden Zustand, Release-Commit und Dateistruktur (ohne Secrets auszugeben) prüfen
ls -ld /opt/luminovia-portal /opt/luminovia-portal/private /opt/luminovia-portal/www /etc/luminovia
ls -la /opt/luminovia-portal/private/
cat /opt/luminovia-portal/private/updates/state.json
readlink -f /opt/luminovia-portal/www/current

# Falls das alte oder neue Prüftool bereits installiert ist:
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --installed --root /opt/luminovia-portal || true
/opt/luminovia-portal/source/deploy/hostinger/updates/luminovia-release-check --installed-profile --root /opt/luminovia-portal || true
/opt/luminovia-portal/source/deploy/hostinger/updates/luminovia-release-check --installed-residuals --root /opt/luminovia-portal || true
```

Inventar der Konfigurations- und Schlüsseldateien (Zielstruktur nach Migration):

- `/opt/luminovia-portal/private/selfhost.env` (`0600`, `root:root`): zentrale Supabase-/Backend-Secrets + Host-Schalter (`PORTAL_RUST_*`).
- `/opt/luminovia-portal/private/web.env` (`0600`, `root:root`): `PORTAL_DOMAIN` und Gateway-Schalter für Caddy.
- `/opt/luminovia-portal/private/selfhost.env.notification.env` & `selfhost.env.public.env` (`0600`): beim initialen `--generate-env` angelegt.
- `/opt/luminovia-portal/private/backups/recipient.txt` (`0600`): **nur** öffentlicher X25519-Empfänger-Schlüssel (`recovery.agekey` liegt **ausschließlich off-host**!).
- `/opt/luminovia-portal/private/updates/state.json` (`0600`): Updater-Status, Baseline, `currentCommit`, `installedRuntimeFiles`.
- `/usr/local/libexec/luminovia-native-database` (`0700`, `root:root`): gepinnter Root-Guard (`PORTAL_RUST_CHECKPOINT_SHA256`, `PORTAL_RUST_DB_GUARD_SHA256`).
- `/etc/luminovia/`:
  - `finance.env` (`0600`, `root:root`)
  - `workers/<family>.env` (`0600`, `root:root`) und `<family>.key` (`0600`, jeweils `64` Hex-Zeichen) für `entry`, `files`, `identity`, `integration`, `launch`, `platform`, `mail`, `webhook` (optional `removal`)
  - `edge-keys/<family>.key` (in Schema 5 **obsolet**, da `functions`-Container entfällt; bis `no_edge=1` noch für Edge benötigt)
  - `documents/{storage.key,ingress.approved,uploads.approved,branding.approved}`
  - `human-login/ingress.approved`
  - `invite-http/{service-role.key,ingress.approved,accounts.approved,creation.approved}`
  - `lti/{signing.key,ingress.approved,full.approved}`
  - `integration/ingress.approved`
  - `deletions-http/ingress.approved`, optional `removal/{reader.password,review.password,executor.password,storage.jwt,auth.key}` & `removal-auth/{auth.key,auth.jwt}`
  - `website-enquiry/{ingress.env,integration-token,entry-ipc.key,ingress.approved}`
  - `mail-relay/{ipc.key,control.token}` (`ipc.key` Besitzer UID `10001`, Modus `0600`)
  - `notices/{notices.env,mail-worker.key,smtp-password,mail.approved}`
  - `push/{delivery.env,mail-worker.key,vapid-private,delivery.approved}`
  - `webhook/{delivery.env,worker.key,delivery.approved}`
  - `maintenance/{retention.env,database.password,retention-v1.approved}`
  - `publication/{scheduled.env,database.password,scheduled-v1.approved}`
  - `alerts/{scheduled.env,database.password,starts-v1.approved}`
  - `auth-events/{scheduled.env,database.password,auth-audit-v1.approved}`
  - `h5p/runtime.env` (falls H5P genutzt)

### 1.4 Welche Env-Variablen und Pfade sich geändert haben

- **Neu / verpflichtend für reines Rust + Schema 5** `[Verifiziert: gateway.rs, native-only-preflight.md, finance/README.md]`:
  - `selfhost.env`: `PORTAL_RUST_PACKAGE=1`, `PORTAL_RUST_RUNTIME=1`, `PORTAL_RUST_STORAGE_ONLY=1`, `PORTAL_RUST_NATIVE_ONLY=1`, `PORTAL_RUST_NO_EDGE=1`, `PORTAL_RUST_DB_SOCKET=1`, `PORTAL_RUST_DB_GUARD_SHA256`, `PORTAL_RUST_CHECKPOINT_SHA256`, `PORTAL_RUST_READER_LOGIN`, `PORTAL_RUST_COMMAND_LOGIN`, `PORTAL_RUST_MAIL_WRITER_LOGIN`, `PORTAL_RUST_CHAT_LOGIN`, `PORTAL_RUST_CALENDAR_LOGIN`, `PORTAL_RUST_XAPI_LOGIN`, `PORTAL_RUST_DELETION_LOGIN`, `PORTAL_RUST_<FAMILY>_WORKER=1` + `PORTAL_RUST_<FAMILY>_LOGIN` (außer `PLATFORM`), `PORTAL_RUST_MAIL_WORKER=1`, `PORTAL_RUST_MAIL_GID`, `PORTAL_RUST_WEBHOOK_WORKER=1`, `PORTAL_RUST_WEBHOOK_LOGIN`, `PORTAL_RUST_NOTICE_DELIVERY=1`, `PORTAL_RUST_PUSH_DELIVERY=1`, `PORTAL_RUST_WEBHOOK_DELIVERY=1`, `PORTAL_RUST_MAINTENANCE=1`, `PORTAL_RUST_PUBLICATION=1`, `PORTAL_RUST_ALERTS=1`, `PORTAL_RUST_AUTH_EVENTS=1`, `PORTAL_RUST_RESERVED_PROFILES=1`, plus alle 14 `PORTAL_RUST_*_INGRESS=1`-Flags synchron mit `web.env`.
  - `web.env`: `PORTAL_RUST_STORAGE_ONLY=1`, `PORTAL_RUST_NATIVE_ONLY=1`, `PORTAL_RUST_NO_EDGE=1`, `PORTAL_RUST_FINANCE=1`, `PORTAL_RUST_PRICING=1`, `PORTAL_RUST_CHAT=1`, `PORTAL_RUST_XAPI=1`, `PORTAL_RUST_MAIL=1`, `PORTAL_RUST_DELETION=1`, `PORTAL_RUST_PLANS=1`, `PORTAL_RUST_CALENDAR=1`, sowie `PORTAL_RUST_{WEBSITE,INTEGRATION,PORTAL,LOGIN,INVITE,ACCOUNT_INVITES,ACCOUNT_CREATE,DELETIONS,LTI,LTI_FULL,DOCUMENTS,UPLOADS,BRANDING,MAIL_ADMIN}_INGRESS=1` (`PORTAL_RUST_RECOVERY_INGRESS` wird durch `STORAGE_ONLY=1` auf Caddy-Seite mit HTTP `410` abgelöst).
- **Pfad-Änderung Binaries vs. Drop-in `[Verifiziert: artifacts.rs, managed-runtime.conf, website-enquiry.md]`**:
  - Die 5 Kern-Executables liegen in `deploy/hostinger/rust/` (durch `deploy/hostinger/finance/managed-runtime.conf` read-only nach `/opt/luminovia-portal/finance` eingeblendet).
  - Die 5 Tool-Binaries (`luminovia-website-enquiry`, `luminovia-notices`, `luminovia-push`, `luminovia-webhook`, `luminovia-removal-auth`) liegen dagegen im Release unter `deploy/hostinger/finance/` (und ihre 4 `*.service.d/managed-runtime.conf` binden genau diesen Pfad nach `/opt/luminovia-portal/finance`).
- **Entfernte / verbotene Env-Variablen in Rust-Prozessen `[Verifiziert: compose.rs]`**:
  - `LUMINOVIA_CALENDAR_SERVICE_ROLE_KEY`, `LUMINOVIA_CALENDAR_SUPABASE_URL`, `SUPABASE_SERVICE_ROLE_KEY`, `SERVICE_ROLE_KEY` dürfen in `/etc/luminovia/finance.env` und Worker-Umgebungen **nicht** mehr existieren (`compose.rs` bricht mit `native_only_configuration_mismatch` ab!).
  - Inline-Secret-Variablen `PORTAL_NOTIFICATION_SERVICE_KEY`, `PORTAL_NOTIFICATION_SMTP_PASSWORD` entfallen zugunsten geschützter Key-Dateien.

---

## 2. Backup & Restore-Rehearsal

Kein Cutover ohne vollständiges, frisch verifiziertes verschlüsseltes Backup **und** erfolgreiche Off-Host-Wiederherstellungsprobe `[Verifiziert: deploy/hostinger/backups/README.md, complete_backup.rs, restore_ops/mod.rs]`.

### 2.1 Recovery-Key (einmalig auf dem Operator-Desktop, falls nicht vorhanden)

```bash
# Auf dem vertrauenswürdigen Operator-Desktop (NICHT als root, NICHT auf KVM 1!):
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --create-recovery-key --directory .local/hostinger/complete-backup-key
```

- Nur den öffentlichen Empfänger `recipient.txt` nach `/opt/luminovia-portal/private/backups/recipient.txt` (Modus `0600`, `root:root`) auf KVM 1 kopieren.
- `recovery.agekey` **niemals** auf KVM 1, in Git oder in ein Release-Archiv kopieren; zusätzlich physisch/offline sichern.

### 2.2 Vollständiges verschlüsseltes Backup auf KVM 1 erstellen

Voraussetzungen auf KVM 1 (`0700` root-owned): `/var/backups/luminovia-complete`, `/opt/luminovia-portal/private/backups`, `/opt/luminovia-portal/private/updates`.

```bash
# Auf KVM 1 als root:
# Hinweis: --complete-backup --run hält Writer, Mailpit & Caddy kurz quieszierend an (180s Capture-Fenster),
# während PostgreSQL für logische Dumps läuft, und fährt danach exakt die zuvor laufenden Dienste wieder hoch.
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup --run

# Verzeichnis-ID des erzeugten Sets ermitteln:
SET_ID="$(ls -1 /var/backups/luminovia-complete | tail -n 1)"
echo "SET_ID=$SET_ID"

# Checksumme des Quell-Manifests extern notieren (für Replica-/Desktop-Pinning!):
sha256sum "/var/backups/luminovia-complete/$SET_ID/manifest.json"

# Serverseitige Chiffretext- und Aktualitätsprüfung (entschlüsselt auf dem VPS nichts):
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup \
  --verify-ciphertext "/var/backups/luminovia-complete/$SET_ID"

/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup \
  --check-fresh --max-age-hours 26
```

### 2.3 Off-Host-Kopie & Checksummen-/Restore-Rehearsal auf dem Desktop / Reader

```bash
# Auf dem Operator-Desktop: verschlüsseltes Set vollständig herunterladen
mkdir -p -m 0700 .local/hostinger/complete-backups
rsync -av --chmod=D700,F600 "root@srv2163645.hstgr.cloud:/var/backups/luminovia-complete/$SET_ID/" \
  ".local/hostinger/complete-backups/$SET_ID/"

# 1) Manifest-SHA-256 mit der auf dem VPS notierten Summe vergleichen:
sha256sum ".local/hostinger/complete-backups/$SET_ID/manifest.json"

# 2) Optional auf unabhängigem Replica-Reader ohne Schlüssel prüfen:
cargo run --locked --manifest-path scripts/revamp/migration-history/Cargo.toml -- \
  recovery-reader verify \
  --backup ".local/hostinger/complete-backups/$SET_ID" \
  --manifest-sha256 "<NOTIERTE_MANIFEST_SHA256>" \
  --max-age-hours 26

# 3) Vollständiger isolierter Restore-Drill auf dem Desktop (Docker + age + exaktes PG-17.12-Image erforderlich):
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops complete \
  --backup ".local/hostinger/complete-backups/$SET_ID" \
  --identity .local/hostinger/complete-backup-key/recovery.agekey

# Optional zusätzlich: Schema-/Image-Check & isolierte PITR-Übung:
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops check --backup ".local/hostinger/complete-backups/$SET_ID"

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops pitr-rehearsal
```

Erst fortfahren, wenn `PASS complete encrypted recovery: ...` ausgegeben wurde!

---

## 3. Wartungsfenster & Gateway-Fence

Während des manuellen Umbaus müssen **alle** eingehenden API-Schreibzugriffe über Caddy geblockt und laufende Hintergrund-Timer/Schreiber gestoppt werden `[Verifiziert: deploy/hostinger/Caddyfile, backend/src/bin/updater/gateway.rs]`.

### 3.1 Timer pausieren & Gateway schließen

```bash
# Auf KVM 1 als root:
# 1. Automatik-Timer pausieren, damit kein paralleler Updater-/Monitor-/Backup-Lauf dazwischenfunkt:
systemctl stop luminovia-update.timer luminovia-deployment-monitor.timer
systemctl stop luminovia-maintenance.timer luminovia-publication.timer \
  luminovia-alerts.timer luminovia-auth-events.timer luminovia-notices.timer luminovia-push.timer 2>/dev/null || true

# Eventuell noch aktive Legacy-Timer stoppen & deaktivieren:
systemctl stop luminovia-notification-mail.timer luminovia-notification-push.timer 2>/dev/null || true

# 2. Gateway-Maintenance-Fence atomar unter /opt/luminovia-portal/www setzen (kein Symlink!):
#    Caddy prüft in handle_path /backend/* zuerst /srv/maintenance.enabled -> HTTP 503 + Retry-After: 60.
install -d -m 0755 /opt/luminovia-portal/www
printf 'Operator recovery required.\n' > /opt/luminovia-portal/www/.maintenance.enabled.tmp
chmod 0644 /opt/luminovia-portal/www/.maintenance.enabled.tmp
mv -fT /opt/luminovia-portal/www/.maintenance.enabled.tmp /opt/luminovia-portal/www/maintenance.enabled

# 3. Verifizieren, dass öffentlicher API-Zugriff geschlossen ist (erwartet HTTP 503):
curl -sS -o /dev/null -w '%{http_code}\n' https://cms.luminovia.org/backend/rest/v1/rpc/installation_capabilities
```

### 3.2 Laufende Worker & Writer sauber drainen

```bash
# Vorher alle offenen Lösch-/Mail-/Push-/Webhook-Jobs abwarten bzw. Zustand prüfen,
# dann Alt-Writer und bisherige Backend-Container anhalten:
cd /opt/luminovia-portal/source/deploy/hostinger/selfhost
docker compose --project-name luminovia-supabase \
  --project-directory /opt/luminovia-portal/source/deploy/hostinger/selfhost \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml \
  stop auth rest realtime storage api-gw functions 2>/dev/null || true
```

---

## 4. Binaries installieren/ersetzen & Systemd-Units umstellen

### 4.1 Wie der Packager Release-Artefakte baut und anwendet

In der regulären CI (`automatic-cms-release.yml` bzw. `ci.yml`) erzeugt `luminovia-updater` auf `ubuntu-22.04` das unveränderliche Paket `[Verifiziert: automatic-cms-release.yml, backend/src/bin/updater/packer.rs, scripts/revamp/migration-history/src/artifacts.rs]`:

```bash
# Auf dem Linux-Builder (x86_64-unknown-linux-gnu, Rust 1.100.1, Node 26.13.1):
export RUSTUP_TOOLCHAIN=1.100.1
export PORTAL_RUST_PACKAGE=1
export PORTAL_RUST_STORAGE_ONLY=1
export PORTAL_RUST_DELIVERY_ONLY=1
export PORTAL_RUST_NO_EDGE=1
export PORTAL_RUST_NATIVE_COMPOSE=1
export PORTAL_KVM_BASELINE=d9d0bed6
export VITE_SUPABASE_URL="https://cms.luminovia.org/backend"
export VITE_SUPABASE_PUBLISHABLE_KEY="sb_publishable_..."

npm ci
npx vite build
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-updater -- \
  --package-release --commit "$(git rev-parse HEAD)" --output /tmp/cms-release
```

Was `luminovia-updater --once` bei regulären Updates tut `[Verifiziert: backend/src/bin/updater/orchestrator.rs]`:
1. Prüft `reboot_pending`, sperrt `/run/lock/luminovia-maintenance.lock` und `private/updates/updater.lock`.
2. Lädt `cms-release.json` und `cms-release.tar.gz`, validiert SHA-256, Pfade und `publicBuild`.
3. Entpackt verifiziert nach `private/updates/staging/<commit>-...`, prüft `postgres-preflight`, `update-backup` (`runtime-checkpoint-v2`), sichert ersetzte/entfallende Dateien nach `runtime-before/` (`runtime-original-map.json`), kopiert neue Dateien atomar (`atomic_replace_file`), startet Compose & Dienste, prüft interne Health, entsperrt `maintenance.enabled`, prüft externe Health, schreibt `private/updates/state.json`.

### 4.2 Manuelle Erst-Erstellung & Installation der Binaries (für den Cutover auf KVM 1)

> Für den manuellen Migrationsschnitt vor dem ersten automatischen Schema-5-Update bauen und stagen wir alle Executables auf einer kompatiblen **Linux x86_64 (`ubuntu-22.04` / OpenSSL 3)**-Build-Maschine direkt mit dem gesperrten Cargo-Lockfile und prüfen jede SHA-256-Summe vor der Aktivierung auf KVM 1 (danach verpackt die CI `luminovia-updater` regulär via `artifacts.rs` mit und ersetzt ihn selbst atomar). **Niemals direkt auf der 1-vCPU-/4-GB-KVM-1-Maschine kompilieren!**

```bash
# Auf dem Linux-x86_64-Builder im ausgecheckten, verifizierten main-Commit:
cd backend
rustup toolchain install 1.100.1 --profile minimal --no-self-update

# 1) Kern-Services (nach deploy/hostinger/rust/):
cargo +1.100.1 build --release --locked --features calendar-api,finance-db \
  --bin luminovia-academy \
  --bin luminovia-api \
  --bin luminovia-maintenance \
  --bin luminovia-reader \
  --bin luminovia-worker \
  --bin luminovia-updater

# 2) Spezial-Tools (nach deploy/hostinger/finance/):
cargo +1.100.1 build --release --locked --features calendar-api,finance-db \
  --bin luminovia-removal-auth \
  --bin luminovia-website-enquiry \
  --bin luminovia-notices \
  --bin luminovia-push \
  --bin luminovia-webhook

# 3) Isolierter H5P-Server (nach deploy/hostinger/finance/, falls H5P aktiv):
cargo +1.100.1 build --release --locked --features h5p-runtime --bin luminovia-h5p

# 4) Offline-Release-Checker (nach deploy/hostinger/updates/):
cargo +1.100.1 build --release --locked --features revamp-tools --bin luminovia-release-check

# 5) Optional: Independent Recovery Planner (nur für Off-Site-Reader, nicht KVM 1):
cargo +1.100.1 build --release --locked --manifest-path ../scripts/revamp/migration-history/Cargo.toml --bin migration-history

# Prüfsummen für den Host-Abgleich erzeugen:
sha256sum target/release/luminovia-*
```

Auf KVM 1 die Zielverzeichnisse (`root:root`) anlegen, Binaries kopieren, Prüfsummen gegen die Builder-Ausgabe vergleichen und Dateimodi explizit setzen `[Verifiziert: finance/README.md, maintenance/README.md]`:

```bash
# Auf KVM 1 als root:
install -d -m 0755 -o root -g root \
  /opt/luminovia-portal/source/deploy/hostinger/rust \
  /opt/luminovia-portal/source/deploy/hostinger/finance \
  /opt/luminovia-portal/source/deploy/hostinger/updates

# Nach Übertragung der überprüften Binaries + Abgleich mit sha256sum:
chmod 0755 /opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-{academy,api,maintenance,reader,worker,updater}
chmod 0755 /opt/luminovia-portal/source/deploy/hostinger/finance/luminovia-{removal-auth,website-enquiry,notices,push,webhook,h5p}
chmod 0755 /opt/luminovia-portal/source/deploy/hostinger/updates/luminovia-release-check
chown root:root /opt/luminovia-portal/source/deploy/hostinger/{rust,finance,updates}/luminovia-*

# Separat geprüfter Root-Guard für DB-Socket, Checkpoint & Update-Backup:
install -o root -g root -m 0700 \
  /opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance \
  /usr/local/libexec/luminovia-native-database

# Guard-Protokolle und SHA-256 für private/selfhost.env prüfen:
/usr/local/libexec/luminovia-native-database --runtime-checkpoint-version  # muss "runtime-checkpoint-v2" ausgeben
/usr/local/libexec/luminovia-native-database --update-backup-version       # muss "update-backup-v1" ausgeben
sha256sum /usr/local/libexec/luminovia-native-database
# Ergebnis in PORTAL_RUST_CHECKPOINT_SHA256 und PORTAL_RUST_DB_GUARD_SHA256 eintragen!
```

Ebenso `deploy/hostinger/backups/database-queries.json` auf dem Builder gegen `504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f` prüfen und nach `/opt/luminovia-portal/source/deploy/hostinger/backups/database-queries.json` kopieren `[Verifiziert: backups/README.md]`.

### 4.3 Systemkonten, Gruppen & Systemd-Units einrichten / alte deaktivieren

```bash
# 1. Obsolete Python-/Node-/Reset-Units stoppen und deaktivieren (sofern vorhanden):
for unit in \
  luminovia-notification-mail.timer luminovia-notification-mail.service \
  luminovia-notification-push.timer luminovia-notification-push.service \
  luminovia-web-reset.socket; do
  systemctl stop "$unit" 2>/dev/null || true
  systemctl disable "$unit" 2>/dev/null || true
done

# 2. Dedizierte Systemgruppen & -konten anlegen (ohne Login-Shell):
getent group luminovia-db-clients >/dev/null || groupadd --system luminovia-db-clients
getent group luminovia-website-gateway >/dev/null || groupadd --system luminovia-website-gateway

for svc in entry files identity integration launch platform mail webhook removal \
           maintenance publication alerts auth-events notices push \
           website-enquiry invite-http deletions-http h5p; do
  getent group "luminovia-$svc" >/dev/null || groupadd --system "luminovia-$svc"
  id "luminovia-$svc" >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin \
    -g "luminovia-$svc" "luminovia-$svc"
done
# Webhook-Relay nutzt eigenen Account mit primärer Gruppe luminovia-webhook:
id luminovia-webhook-relay >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin \
  -g luminovia-webhook luminovia-webhook-relay
# notices/push teilen sich Gruppe luminovia-mail (für /run/luminovia-mail/mail.sock):
usermod -g luminovia-mail luminovia-notices
usermod -g luminovia-mail luminovia-push
usermod -g luminovia-website-gateway luminovia-website-enquiry
```

Unit-Dateien, Sockets und Drop-ins aus dem geprüften Checkout nach `/etc/systemd/system/` kopieren `[Verifiziert: deploy/hostinger/{finance,maintenance,backups,updates}/, deploy/lms-content/h5p/]`:

```bash
SRC=/opt/luminovia-portal/source/deploy/hostinger

# Kern-Units (API, Worker-Template, HTTP-Adapter, Delivery, Timer, Sockets):
install -m 0644 "$SRC"/finance/*.service "$SRC"/finance/*.timer "$SRC"/finance/*.socket /etc/systemd/system/
install -m 0644 "$SRC"/updates/luminovia-update.{service,timer} /etc/systemd/system/
install -m 0644 "$SRC"/backups/luminovia-complete-backup.{service,timer} /etc/systemd/system/
# PRÜFEN: luminovia-deployment-monitor.service verwenden (Pfad stimmt mit compose.rs MONITOR_SERVICE überein):
install -m 0644 "$SRC"/maintenance/luminovia-deployment-monitor.{service,timer} /etc/systemd/system/
# Optional H5P:
install -m 0644 /opt/luminovia-portal/source/deploy/lms-content/h5p/luminovia-h5p.service /etc/systemd/system/

# Drop-ins für schreibgeschützte Binary-Mounts (achtung: Rust vs. Finance!):
# A) Units mit Executables aus deploy/hostinger/rust/ (nutzen finance/managed-runtime.conf):
for u in luminovia-finance.service \
         luminovia-worker@.service \
         luminovia-invite-http.service \
         luminovia-deletions-http.service \
         luminovia-maintenance.service \
         luminovia-publication.service \
         luminovia-alerts.service \
         luminovia-auth-events.service; do
  install -d -m 0755 "/etc/systemd/system/${u}.d"
  install -m 0644 "$SRC/finance/managed-runtime.conf" "/etc/systemd/system/${u}.d/managed-runtime.conf"
done

# B) Tool-Units mit Executables aus deploy/hostinger/finance/ (haben eigene managed-runtime.conf!):
for u in luminovia-website-enquiry luminovia-notices luminovia-push luminovia-webhook; do
  install -d -m 0755 "/etc/systemd/system/${u}.service.d"
  install -m 0644 "$SRC/finance/${u}.service.d/managed-runtime.conf" \
    "/etc/systemd/system/${u}.service.d/managed-runtime.conf"
done

# C) Funktions-/Isolations-Drop-ins:
install -m 0644 "$SRC/finance/luminovia-finance.service.d/mail-admin.conf" /etc/systemd/system/luminovia-finance.service.d/
install -m 0644 "$SRC/finance/luminovia-invite-http.service.d/creation.conf" /etc/systemd/system/luminovia-invite-http.service.d/
for dir in \
  luminovia-worker@entry.service.d \
  luminovia-worker@files.service.d \
  luminovia-worker@launch.service.d \
  luminovia-worker@mail.service.d \
  luminovia-worker@platform.service.d \
  luminovia-worker@webhook.service.d \
  luminovia-worker@removal.service.d; do
  install -d -m 0755 "/etc/systemd/system/$dir"
  install -m 0644 "$SRC/finance/$dir/"*.conf "/etc/systemd/system/$dir/"
done

# D) native-database.conf Drop-in nur für DB-berechtigte Services (NICHT luminovia-website-enquiry, notices, push, webhook, h5p!):
for u in luminovia-finance.service \
         luminovia-worker@entry.service \
         luminovia-worker@files.service \
         luminovia-worker@identity.service \
         luminovia-worker@integration.service \
         luminovia-worker@launch.service \
         luminovia-worker@platform.service \
         luminovia-worker@mail.service \
         luminovia-worker@webhook.service \
         luminovia-maintenance.service \
         luminovia-publication.service \
         luminovia-alerts.service \
         luminovia-auth-events.service; do
  install -d -m 0755 "/etc/systemd/system/${u}.d"
  install -m 0644 "$SRC/finance/native-database.conf" "/etc/systemd/system/${u}.d/native-database.conf"
done
# Hinweis: luminovia-worker@removal nutzt bei aktiviertem Removal-Executor keinen Socket über native-database.conf,
# da database_socket RLS-Bypass-Logins ablehnt — falls Removal-Executor aktiv, siehe docs/architecture/revamp/edge-removal.md.

systemctl daemon-reload
```

---

## 5. Datenbank-Migrationen, Baseline & Reader-Projektionen

### 5.1 Wie SQL-Migrationen angewendet werden & Prüfung auf ausstehende Migrationen

Der Rust-Updater wendet Migrationen (`backend/src/bin/updater/migration.rs`) streng atomar und zeitlich begrenzt an `[Verifiziert: backend/src/bin/updater/migration.rs]`:

- Jede SQL-Datei muss genau in `BEGIN;` ... `COMMIT;` (eigene Zeilen) gekapselt sein.
- Pro Datei setzt `migration_sql()` vor Ausführung in PostgreSQL:
  - `SET LOCAL lock_timeout = 5000;` (5 Sekunden)
  - `SET LOCAL statement_timeout = 180000;` (3 Minuten)
  - `SET LOCAL transaction_timeout = 240000;` (4 Minuten)
  - `SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtext('luminovia.schema_migrations'));`
  - Gesamtbudget für den Batch: `900` Sekunden (`15` Minuten).
  - Jede erfolgreiche Datei wird exakt mit Original-SQL-Bytes in `supabase_migrations.schema_migrations` (`version`, `name`, `statements`) protokolliert.
- Nicht-additive Statements (`DROP`, `TRUNCATE`, `DELETE`, `UPDATE`, `MERGE`, `EXECUTE`, `DO`, `CALL`, `COPY`, `VACUUM`, `REINDEX`, `CLUSTER`, `ALTER ... DROP/RENAME/SYSTEM/ALTER COLUMN`) verweigern die automatische Ausführung (`migration_requires_operator_review`) und erfordern vor `STORAGE_ONLY=1` einen signierten geprüften Plan via `luminovia-updater --plan-migrations` + `--once --package ... --manifest ... --reviewed-migration-plan ...`.

**Wichtig für den Cutover auf Schema 5 / `PORTAL_RUST_STORAGE_ONLY=1`:**
- Der Zustand auf KVM 1 **muss** vor dem Umschalten auf `PORTAL_RUST_STORAGE_ONLY=1` alle **784 Migrationen** bis einschließlich `20261213161000` installiert haben (`KVM_PREFIX_SHA256 = c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110`) `[Verifiziert: migration.rs, native-only-preflight.md]`.
- Sobald `PORTAL_RUST_STORAGE_ONLY=1` aktiv ist, **blockiert der Updater jegliche neue Migration** (`storage_only_disallows_migration_plan`). Prüfe also vor der Umschaltung den exakten Stand gegen `supabase_migrations.schema_migrations`:

```bash
# 1. Sicherstellen, dass db kurz allein läuft und alle 784 Migrationen eingespielt sind:
cd /opt/luminovia-portal/source/deploy/hostinger/selfhost
docker compose --project-name luminovia-supabase --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/selfhost.env -f compose.yml up -d --wait db

# Anzahl und höchste Version in supabase_migrations.schema_migrations prüfen:
docker exec -i luminovia-supabase-db-1 psql -U supabase_admin -d postgres -X -qAt \
  -c "select count(*), min(version), max(version) from supabase_migrations.schema_migrations;"
# Soll vor Storage-Only-Cutover: >= 784 Migrationen, mindestens bis 20261213161000!

# Optional: Ausstehende Migrationen gegen ein entpacktes Release-Paket offline planen:
# luminovia-updater --plan-migrations --package cms-release.tar.gz --manifest cms-release.json --root /opt/luminovia-portal
# Optional: Basis-Katalogprüfung der 4 Schema-5-Startskripte (auf Builder gegen PG-Verbindung):
# migration-history bootstrap-inventory postgres 3600
```

Falls noch nicht alle Migrationen bis `20261213161000` (oder offene spätere Releases vor Storage-Only-Freeze) installiert sind, diese **zuerst** im noch-gemischten Zustand (`PORTAL_RUST_STORAGE_ONLY=0`) einspielen, bevor das Storage-Only-Flag gesetzt wird!

### 5.2 Privaten PostgreSQL-Unix-Socket & `NOINHERIT`-Logins einrichten

Die Rust-Dienste greifen niemals als `postgres`, `supabase_admin` oder `service_role` auf die Datenbank zu, sondern über eigene `LOGIN NOINHERIT`-Rollen ohne Superuser-/BypassRLS-Rechte via `/run/luminovia-postgres/socket` `[Verifiziert: finance/native-database.md, database_socket/roles.rs]`.

1. Alle benötigten `NOINHERIT`-Logins in PostgreSQL anlegen (SCRAM-SHA-256 Passwörter, `CONNECT` auf `postgres`, keine `rolsuper`/`rolcreatedb`/`rolcreaterole`/`rolreplication`/`rolinherit`/`rolbypassrls`, bei Bedarf nur `GRANT authenticated, service_role TO <login> WITH INHERIT FALSE, SET TRUE`):
   - `luminovia_reader`, `luminovia_command`, `luminovia_chat`, `luminovia_calendar`, `luminovia_xapi`, `luminovia_deletion`
   - Worker-Logins: `luminovia_entry_worker`, `luminovia_files_worker`, `luminovia_identity_worker`, `luminovia_integration_worker`, `luminovia_launch_worker`, `luminovia_mail_worker`, `luminovia_webhook_worker` (optional `luminovia_billing_worker`)
   - Timer-/Operator-Logins: `luminovia_maintenance`, `luminovia_publication`, `luminovia_alerts`, `luminovia_auth_events`, `luminovia_push_operator`
2. Socket-Verzeichnis vorbereiten, `native-database.yml` aktivieren und prüfen `[Verifiziert: finance/native-database.md]`:

```bash
# Vollständige Raumliste aller Logins an --prepare übergeben (nur eine zusammenhängende Zeile):
LOGINS="luminovia_reader luminovia_command luminovia_chat luminovia_calendar luminovia_xapi luminovia_deletion luminovia_entry_worker luminovia_files_worker luminovia_identity_worker luminovia_integration_worker luminovia_launch_worker luminovia_mail_worker luminovia_webhook_worker luminovia_maintenance luminovia_publication luminovia_alerts luminovia_auth_events luminovia_push_operator"

/usr/local/libexec/luminovia-native-database --database-socket --prepare $LOGINS

# PostgreSQL-Container mit native-database.yml Overlay neu erstellen (Socket-Bindung einhängen):
cd /opt/luminovia-portal/source/deploy/hostinger/selfhost
docker compose --project-name luminovia-supabase --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml \
  -f ../finance/native-database.yml \
  up -d --wait --force-recreate db

# Hinter geschlossenem Gate (0700) verifizieren, danach Gate auf 0710 öffnen und gegenprüfen:
/usr/local/libexec/luminovia-native-database --database-socket --verify $LOGINS
chmod 0710 /run/luminovia-postgres
/usr/local/libexec/luminovia-native-database --database-socket --check $LOGINS

# Persistenten Reboot-Schutz in /etc/tmpfiles.d anlegen (Gate startet beim Boot geschlossen als 0700!):
POSTGRES_UID="$(stat -c '%u' /run/luminovia-postgres/socket)"
cat > /etc/tmpfiles.d/luminovia-postgres.conf <<EOF
d /run/luminovia-postgres 0700 root luminovia-db-clients -
d /run/luminovia-postgres/socket 2710 ${POSTGRES_UID} luminovia-db-clients -
EOF
```

### 5.3 `luminovia-reader`-Projektionen in strikter Reihenfolge einspielen

Als Datenbank-/Schema-Eigentümer (`supabase_admin` / `postgres`) **während alle Rust-Clients gestoppt sind** in exakt dieser Reihenfolge per Pipe in `psql -X -v ON_ERROR_STOP=1` installieren `[Verifiziert: docs/architecture/revamp/projection-releases.md, finance/README.md]`:

```bash
READER_BIN=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-reader
PSQL="docker exec -i luminovia-supabase-db-1 psql -U postgres -d postgres -X -v ON_ERROR_STOP=1"

set -euo pipefail
# Schritt 1: Gemeinsame Reader- & Command-Projektionen (Basis für alles Weitere):
"$READER_BIN" luminovia_reader luminovia_command | $PSQL

# Schritt 2: Chat-Schlüssel & Kalender-Feed:
"$READER_BIN" --chat-keys luminovia_chat | $PSQL
"$READER_BIN" --calendar luminovia_calendar | $PSQL

# Schritt 3: Lösch-Inspektion (bei Nutzung des nativen Removal-Executors statt --deletion-all das separate Removal-Verfahren nutzen!):
"$READER_BIN" --deletion-all luminovia_deletion | $PSQL

# Schritt 4: Mail-Schreibpfad (gleicher Command-Login wie Schritt 1!):
"$READER_BIN" --mail-writer luminovia_command | $PSQL

# Schritt 5: Edge-Worker-Familien (platform nutzt Reader+Command und hat keinen eigenen Selector):
"$READER_BIN" --entry-worker luminovia_entry_worker | $PSQL
"$READER_BIN" --files-worker luminovia_files_worker | $PSQL
# Falls Identitäts-Worker fehlende Profile initialisieren soll, stattdessen einmalig --identity-worker-profiles nutzen:
"$READER_BIN" --identity-worker luminovia_identity_worker | $PSQL
"$READER_BIN" --integration-worker luminovia_integration_worker | $PSQL
"$READER_BIN" --launch-worker luminovia_launch_worker | $PSQL

# Schritt 6: Mail- & Webhook-Zustellung:
"$READER_BIN" --mail-worker luminovia_mail_worker | $PSQL
"$READER_BIN" --webhook-worker luminovia_webhook_worker | $PSQL

# Optional xAPI-Export (einmalig separat geprüft):
"$READER_BIN" --xapi-key luminovia_xapi | $PSQL
```

#### Folgeupdates mit geänderten Reader-Projektionen

**Der aktuelle Rust-Updater installiert die Reader-Projektionen nicht selbst.** Das Release enthält das Inventar `projectionPlan: native-projections-v1` (siehe `scripts/revamp/migration-history/src/artifacts.rs`). Im Pfad für Laufzeitupdates startet `UpdateController::apply` in `backend/src/bin/updater/orchestrator.rs` nach dem Datenbankstart, gegebenenfalls ausstehenden Migrationen und dem PostgREST-Schema-Reload die schreibenden Dienste. Der Reload erzeugt keine Views. Auch ein erfolgreiches GitHub-Release bestätigt den Projektionsstand auf dem Host nicht.

`luminovia-reader --refresh-plan` erzeugt pro Schritt ein eigenes SQL-Skript mit abschließendem Nullbyte. Jedes Skript hat seine eigenen Transaktionsgrenzen (siehe `backend/src/bin/reader/refresh_plan.rs`). Die Ausgabe darf nicht direkt an `psql` gehen. Für die manuelle Installation die einzelnen Aufrufe oben verwenden.

1. Vor dem Update den tatsächlich installierten Controller und mögliche hostseitige Zusatzschritte prüfen. Den Ablauf mit dem bisherigen Datenbankstand auf einem isolierten Klon testen. Bei geänderten Projektionen die automatische Aktivierung bis zur koordinierten Umstellung pausieren. Einen bereits laufenden Updater kontrolliert abschließen lassen. Backup und Wiederherstellung gemäß Abschnitt 2 prüfen und die Wartungssperre gemäß Abschnitt 3 setzen.
2. Solange der öffentliche Zugriff gesperrt ist und die Rust-Clients gestoppt sind, die Datenbankbasis gemäß Abschnitt 5.1 prüfen. Reader, API und Webpaket aus demselben geprüften Commit bereitstellen. Mit dem **Reader dieses Releases** zuerst Schritt 1 mit beiden eingerichteten Logins und danach die für die Installation vorgesehenen Schritte in der obigen Reihenfolge ausführen. Bei Fehlern gesperrt bleiben und bereits abgeschlossene Schritte berücksichtigen.
3. Vor dem API-Start die benötigten Spalten ohne Nutzdaten prüfen. Mit der oben definierten Variable `PSQL` bricht der folgende Test bei fehlenden Views oder Spalten ab.

```bash
$PSQL <<'SQL'
BEGIN READ ONLY;
SELECT user_id, confirmed_after_invite FROM private.people_readiness LIMIT 0;
SELECT actor, offer, lms_enabled FROM private.course_room_creator LIMIT 0;
SELECT id, job_id, owner_id FROM private.course_room_insert LIMIT 0;
COMMIT;
SQL
```

4. Nach Abschnitt 5.4 die passenden Dienste gemäß Abschnitt 8 starten. Vor der Freigabe mit einem berechtigten Testkonto das Dozentenverzeichnis abrufen. Auf dem isolierten Klon je eine neue Kurszuweisung mit deaktiviertem und aktiviertem LMS prüfen. Bei deaktiviertem LMS muss die Zuweisung ohne neuen Dozentenchat gelingen. Bei aktiviertem Plattform- und Firmen-LMS darf für denselben Auftrag nur ein Raum entstehen. Bestehende Räume müssen erhalten bleiben.

Veraltete Views separat mit `luminovia-reader --retire-aggregates` und `RESTRICT` prüfen. Die Bereinigung gehört nicht zum Projektionswechsel.

### 5.4 Maintenance-/Timer-/Push-Schemas & PostgREST-Reload

```bash
MAINT_BIN=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance
PSQL="docker exec -i luminovia-supabase-db-1 psql -U supabase_admin -d postgres -X -v ON_ERROR_STOP=1"

# 1. Retention-, Publication-, Alerts-, Auth-Events- & Push-Views vorab inspizieren und anlegen:
"$MAINT_BIN" --emit-views | $PSQL
"$MAINT_BIN" --emit-publication-views | $PSQL
"$MAINT_BIN" --emit-alerts-views | $PSQL
"$MAINT_BIN" --emit-auth-events-views | $PSQL
"$MAINT_BIN" --emit-push-views | $PSQL

# 2. Bestehende pg_cron-Jobs für Retention und Publication unter Advisory-Lock sauber übergeben
#    (Details zu Einzel-SQL-Transaktionen: deploy/hostinger/finance/luminovia-maintenance.md,
#     luminovia-publication.md, course-start-alerts.md, docs/architecture/revamp/auth-event-projection.md):
#    - Retention: pg_advisory_xact_lock(hashtextextended('luminovia:retention-cutover',0))
#      unschedule alte cron.job IDs -> maintenance.schedule enabled=true setzen -> maintenance.legacy leer prüfen.
#    - Publication: pg_advisory_xact_lock(hashtextextended('luminovia:publication-cutover',0))
#      unschedule portal-course-curriculum-publication & portal-job-publication -> beide schedule-Zeilen enabled=true.
#    - Alerts: alten Cron-Job portal-course-start-alerts stoppen -> portal_alerts.schedule aktivieren.
#    - Auth-Events: "$MAINT_BIN" --emit-auth-events-handoff prüfen & mit -v installation=<UUID> -v command_login=luminovia_command -v confirm=handoff-auth-events-v1 einspielen.

# 3. PostgREST Schema-Cache neu laden:
docker exec -i luminovia-supabase-db-1 psql -U postgres -d postgres -X -qAt \
  -c "NOTIFY pgrst, 'reload schema';"
```

---

## 6. Edge-Functions-Stilllegung (`--edge-retirement` & Schema 5)

> **`PRÜFEN`:** In den Projektanforderungen war teils die Rede von `--edition-retirement`. Im gesamten Code existiert ausschließlich das Flag **`--edge-retirement`** (`backend/src/bin/luminovia-maintenance.rs:95`, `backend/src/bin/maintenance/edge_groups.rs`)!

### 6.1 Wie `--edge-retirement` arbeitet

`luminovia-maintenance --edge-retirement` liest eine JSON-Liste freigegebener Übergabegruppen über `stdin`, validiert alle Gruppenabhängigkeiten (`lti_full` setzt `lti` voraus, `branding` → `documents`, `direct_accounts` → `portal` + `invite`, `no_edge` → `all_edge_handlers_native`, `relay` → `delivery` + `no_edge`) und gibt ein JSON-Objekt mit den sortierten Modulpfaden je Gruppe aus. Der Updater prüft jede Gruppe gegen `EDGE_GROUP_DIGESTS` in `backend/src/bin/updater/config.rs`, bevor Legacy-TypeScript-Adapter weggelassen oder stillgelegt werden `[Verifiziert: edge_groups.rs, updates/README.md]`.

```bash
# Trockenlauf der Gruppenauflösung (Vollübergabe für Schema 4/5):
printf '["portal","login","invite","documents","branding","lti","lti_full","integration","website","mail_admin","direct_accounts","all_edge_handlers_native","delivery","no_edge"]' \
  | /opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --edge-retirement \
  | jq .
```

### 6.2 Umschaltung auf `PORTAL_RUST_NO_EDGE=1` und Compose Schema 5 (`native-compose-v1`)

Sobald alle 11 Edge-Funktionsfamilien nativ laufen (und `human-recovery` über Caddy `410` + GoTrue E-Mail-Recovery läuft):

1. `PORTAL_RUST_NO_EDGE=1` in **beiden** Dateien (`/opt/luminovia-portal/private/selfhost.env` und `/opt/luminovia-portal/private/web.env`) setzen.
2. In `/opt/luminovia-portal/private/web.env` zusätzlich `PORTAL_CADDY_RESET_PROFILE=portal_no_reset` setzen (Schema-5-`web`-Compose schaltet `/__portal/hosted-reset` ab).
3. In Docker Compose **Schema 5** verwenden `[Verifiziert: selfhost/compose.yml, selfhost/compose.native.yml, finance/README.md]`:
   - `selfhost/compose.yml` (ohne `functions`-Service)
   - `finance/native-mail.yml` (oder die in Schema 5 von `owners.rs` direkt eingebettete `native-relay.yml`-Definition)
   - `finance/native-mail-admin.yml` (Loopback-Port `127.0.0.1:18768:8080` auf `auth` für Control-API)
   - `finance/native-database.yml` (privater PostgreSQL-Unix-Socket)
   - `selfhost/compose.native.yml` (bindet `./envoy/cds.native.yaml:/etc/envoy/cds.yaml:ro` ohne `functions`-Cluster in Envoy `api-gw`)
   - optional `finance/native-removal-auth.yml` (nur falls Account-Removal-Bridge UID `10002` explizit aktiviert ist)
   - **Hinweis:** `finance/native-compose.yml` entfällt in Schema 5 komplett!
4. Alten `functions`-Container explizit stoppen und entfernen, dann Schema-5-Checks lokal ausführen:

```bash
cd /opt/luminovia-portal/source/deploy/hostinger/selfhost

# Eventuell noch vorhandenen Edge-Container entfernen (Datenvolumes bleiben erhalten):
docker compose --project-name luminovia-supabase --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml rm --force --stop functions 2>/dev/null || true

# Envoy-Konfiguration (cds.native.yaml) und Schema-5-Compose-Struktur prüfen:
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --verify-native-compose
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --verify-native-relay

# Caddy-Routing gegen alle Register-Pfade validieren:
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --render-storage-routes \
  < /opt/luminovia-portal/source/deploy/hostinger/Caddyfile >/dev/null && echo "Caddyfile OK"
```

---

## 7. Konfiguration, Env-Änderungen & Secrets-Rotation

### 7.1 Konfigurationsmatrix für KVM 1

#### `/opt/luminovia-portal/private/web.env` (`0600`, `root:root`) `[Verifiziert: .env.example, Caddyfile, gateway.rs]`

```dotenv
PORTAL_DOMAIN=cms.luminovia.org
PORTAL_LTI_TOOL_ORIGINS='self'
PORTAL_SCORM_RUNTIME_DOMAIN=scorm-disabled.invalid
PORTAL_H5P_RUNTIME_DOMAIN=h5p-disabled.invalid   # Falls H5P aktiv: echte Launch-Domain setzen!
PORTAL_CADDY_RESET_PROFILE=portal_no_reset

PORTAL_RUST_STORAGE_ONLY=1
PORTAL_RUST_NATIVE_ONLY=1
PORTAL_RUST_NO_EDGE=1
PORTAL_RUST_FINANCE=1
PORTAL_RUST_PRICING=1
PORTAL_RUST_CHAT=1
PORTAL_RUST_XAPI=1
PORTAL_RUST_MAIL=1
PORTAL_RUST_DELETION=1
PORTAL_RUST_PLANS=1
PORTAL_RUST_CALENDAR=1

PORTAL_RUST_WEBSITE_INGRESS=1
PORTAL_RUST_INTEGRATION_INGRESS=1
PORTAL_RUST_PORTAL_INGRESS=1
PORTAL_RUST_LOGIN_INGRESS=1
PORTAL_RUST_INVITE_INGRESS=1
PORTAL_RUST_ACCOUNT_INVITES_INGRESS=1
PORTAL_RUST_ACCOUNT_CREATE_INGRESS=1
PORTAL_RUST_DELETIONS_INGRESS=1
PORTAL_RUST_LTI_INGRESS=1
PORTAL_RUST_LTI_FULL_INGRESS=1
PORTAL_RUST_DOCUMENTS_INGRESS=1
PORTAL_RUST_UPLOADS_INGRESS=1
PORTAL_RUST_BRANDING_INGRESS=1
PORTAL_RUST_MAIL_ADMIN_INGRESS=1
```

#### `/opt/luminovia-portal/private/selfhost.env` (`0600`, `root:root`) `[Verifiziert: selfhost/.env.example, finance/README.md, native-only-preflight.md]`

Bestehende Keys (`POSTGRES_PASSWORD`, `JWT_SECRET`, `JWT_KEYS`, `JWT_JWKS`, `ANON_KEY`, `SERVICE_ROLE_KEY`, `SUPABASE_PUBLISHABLE_KEY`, `SUPABASE_SECRET_KEY`, `S3_PROTOCOL_*`, `SECRET_KEY_BASE`, `REALTIME_DB_ENC_KEY`) **unverändert beibehalten**. Folgende Werte ergänzen bzw. angleichen:

```dotenv
PORTAL_APP_ORIGIN="https://cms.luminovia.org"
PORTAL_MAIL_TEMPLATE_ORIGIN="https://cms.luminovia.org"
PORTAL_WEBSITE_ENQUIRIES_ENABLED="false"
PORTAL_WEBSITE_INTEGRATION_TOKEN=""

PORTAL_RUST_RUNTIME="1"
PORTAL_RUST_STORAGE_ONLY="1"
PORTAL_RUST_NATIVE_ONLY="1"
PORTAL_RUST_NO_EDGE="1"
PORTAL_RUST_DB_SOCKET="1"
PORTAL_RUST_DB_GUARD_SHA256="<64-HEX_AUS_4.2>"
PORTAL_RUST_CHECKPOINT_SHA256="<64-HEX_AUS_4.2>"

# Alle 14 Ingress-Flags exakt wie in web.env auf "1" setzen (PORTAL_RUST_WEBSITE_INGRESS ... PORTAL_RUST_MAIL_ADMIN_INGRESS)
PORTAL_RUST_EDGE_USERS="1"
PORTAL_RUST_FINANCE="1"

# Logins (Namen ohne Passwörter!):
PORTAL_RUST_READER_LOGIN="luminovia_reader"
PORTAL_RUST_COMMAND_LOGIN="luminovia_command"
PORTAL_RUST_MAIL_WRITER_LOGIN="luminovia_command"
PORTAL_RUST_CHAT_LOGIN="luminovia_chat"
PORTAL_RUST_CALENDAR_LOGIN="luminovia_calendar"
PORTAL_RUST_XAPI_LOGIN="luminovia_xapi"
PORTAL_RUST_DELETION_LOGIN="luminovia_deletion"

# Worker-Familien & Mail-Relay:
PORTAL_RUST_ENTRY_WORKER="1"
PORTAL_RUST_ENTRY_LOGIN="luminovia_entry_worker"
PORTAL_RUST_FILES_WORKER="1"
PORTAL_RUST_FILES_LOGIN="luminovia_files_worker"
PORTAL_RUST_IDENTITY_WORKER="1"
PORTAL_RUST_IDENTITY_LOGIN="luminovia_identity_worker"
PORTAL_RUST_INTEGRATION_WORKER="1"
PORTAL_RUST_INTEGRATION_LOGIN="luminovia_integration_worker"
PORTAL_RUST_LAUNCH_WORKER="1"
PORTAL_RUST_LAUNCH_LOGIN="luminovia_launch_worker"
PORTAL_RUST_PLATFORM_WORKER="1"

PORTAL_RUST_MAIL_WORKER="1"
PORTAL_RUST_MAIL_LOGIN="luminovia_mail_worker"
PORTAL_RUST_MAIL_GID="<UID/GID_DER_GRUPPE_luminovia-mail>"
PORTAL_RUST_WEBHOOK_WORKER="1"
PORTAL_RUST_WEBHOOK_LOGIN="luminovia_webhook_worker"

# Delivery & Scheduler-Ownership:
PORTAL_RUST_NOTICE_DELIVERY="1"
PORTAL_RUST_PUSH_DELIVERY="1"
PORTAL_RUST_WEBHOOK_DELIVERY="1"
PORTAL_RUST_MAINTENANCE="1"
PORTAL_RUST_PUBLICATION="1"
PORTAL_RUST_ALERTS="1"
PORTAL_RUST_AUTH_EVENTS="1"
PORTAL_RUST_RESERVED_PROFILES="1"
```

#### Service-Envs & Schlüssel unter `/etc/luminovia/` `[Verifiziert: native-only-preflight.md, finance/README.md, native-notices.md, native-push.md, website-enquiry.md, webhook-delivery.md]`

Alle Verzeichnisse unter `/etc/luminovia/` mit Modus `0700` anlegen; Passwort-/Key-Dateien mit `0600` (oder `0400`) und dem jeweils in den `.service`-Units dokumentierten Besitzer versehen:

- **`/etc/luminovia/finance.env`**:
  - `LUMINOVIA_FINANCE_SUPABASE_URL=https://cms.luminovia.org/backend`
  - `LUMINOVIA_FINANCE_PUBLISHABLE_KEY=sb_publishable_...`
  - `LUMINOVIA_PORTAL_ORIGIN=https://cms.luminovia.org`
  - `LUMINOVIA_PORTAL_INSTALLATION_ID=<INSTALLATION_UUID>`
  - `LUMINOVIA_DASHBOARD_SQLX=1`
  - `LUMINOVIA_MAIL_ADMIN_INVITES=true` (exakt gleich `PORTAL_INVITES_ENABLED`)
  - `LUMINOVIA_INVOICE_DB_DATABASE=postgres` (`LUMINOVIA_INVOICE_DB_SOCKET` kommt über `native-database.conf`)
  - `LUMINOVIA_CALENDAR_DB_SOCKET=/run/luminovia-postgres/socket`, `LUMINOVIA_CALENDAR_DB_DATABASE=postgres`
  - `LUMINOVIA_{INVOICE,COMMAND,CHAT,CALENDAR,XAPI,DELETION}_DB_LOGIN` + passende `_DB_PASSWORD_FILE`
  - **Wichtig:** keine `SERVICE_ROLE_KEY`- oder alten `LUMINOVIA_CALENDAR_SERVICE_ROLE_KEY` / `LUMINOVIA_CALENDAR_SUPABASE_URL` belassen!
- **`/etc/luminovia/workers/<family>.env` & `<family>.key`** (`entry`, `files`, `identity`, `integration`, `launch`, `platform`, `mail`, `webhook`):
  - Je ein eigener 64-Zeichen-Hex-IPC-Key (`openssl rand -hex 32`) in `<family>.key` (`0600`).
  - `LUMINOVIA_INSTALLATION_ID=<INSTALLATION_UUID>`, `LUMINOVIA_INVOICE_DB_DATABASE=postgres`, `LUMINOVIA_WORKER_DB_LOGIN`, `LUMINOVIA_WORKER_DB_PASSWORD_FILE` (für `platform`: Reader- + Command-Credentials; für `mail`: Reader- + Mail-Worker-Credentials).
- **Genehmigungsmarker & Spezialdateien anlegen** (nur nach jeweiliger Freigabe):
  - `/etc/luminovia/mail-relay/ipc.key` (`chown 10001:root`, `chmod 0600`, identisch zu `/etc/luminovia/workers/mail.key`) + `/etc/luminovia/mail-relay/control.token` (`root:root`, `0600`).
  - `/etc/luminovia/documents/{storage.key,ingress.approved,uploads.approved,branding.approved}`
  - `/etc/luminovia/human-login/ingress.approved`
  - `/etc/luminovia/invite-http/{service-role.key,ingress.approved,accounts.approved,creation.approved}`
  - `/etc/luminovia/lti/{signing.key,ingress.approved,full.approved}`
  - `/etc/luminovia/integration/ingress.approved`
  - `/etc/luminovia/deletions-http/ingress.approved`
  - `/etc/luminovia/website-enquiry/{ingress.env,integration-token,entry-ipc.key,ingress.approved}` (Owner der Schlüssel: `luminovia-website-enquiry`)
  - `/etc/luminovia/notices/{notices.env,mail-worker.key,smtp-password,mail.approved}` (Owner der Schlüssel: `luminovia-notices`)
  - `/etc/luminovia/push/{delivery.env,mail-worker.key,vapid-private,delivery.approved}` (Owner der Schlüssel: `luminovia-push`)
  - `/etc/luminovia/webhook/{delivery.env,worker.key,delivery.approved}` (Owner der Schlüssel: `luminovia-webhook-relay`)
  - `/etc/luminovia/maintenance/{retention.env,database.password,retention-v1.approved}` (`LUMINOVIA_MAINTENANCE=retention-v1`)
  - `/etc/luminovia/publication/{scheduled.env,database.password,scheduled-v1.approved}` (`LUMINOVIA_PUBLICATION=scheduled-v1`)
  - `/etc/luminovia/alerts/{scheduled.env,database.password,starts-v1.approved}` (`LUMINOVIA_ALERTS=starts-v1`)
  - `/etc/luminovia/auth-events/{scheduled.env,database.password,auth-audit-v1.approved}` (`LUMINOVIA_AUTH_EVENTS=auth-audit-v1`)
  - Optional H5P: `/etc/luminovia/h5p/runtime.env` (`LUMINOVIA_H5P_PORTAL_ORIGIN`, `LUMINOVIA_H5P_CONTENT_HOST_SUFFIX`) + statischer Build unter `/opt/luminovia-h5p/dist`.

### 7.2 Regeln zur Secrets-Rotation

1. **Nicht automatisch oder blind rotieren `[Verifiziert: selfhost/README.md]`:**
   - **Supabase Vault Chat-Schlüssel** (versionierte Verschlüsselung für Chat-Nachrichten/Anhänge) dürfen niemals gelöscht oder unkoordiniert rotiert werden (nur im verschlüsselten Recovery-Backup mitnehmen; `VAULT_ENC_KEY` gehört zu Supavisor, nicht zum Chat).
   - **`JWT_SECRET`, `JWT_KEYS`, `JWT_JWKS`**: Beibehalten, sonst werden alle laufenden Sitzungen und Service-JWTs ungültig.
   - **Off-host `recovery.agekey`**: Bei Rotation immer den alten Key behalten, bis alle drei lokalen / Off-Site-Backups unter dem neuen Empfänger neu geschrieben wurden.
2. **Gezielt erneuern / konfigurieren beim Umstieg:**
   - Alle **IPC-Keys** (`workers/*.key`, `mail-relay/ipc.key`, `website-enquiry/integration-token`) neu und streng getrennt pro Dienst (`openssl rand -hex 32`) erzeugen — niemals Edge-Keys für `mail`, `webhook` oder `removal-auth` wiederverwenden.
   - Für den nativen Mail-Relay in `selfhost.env`: `luminovia-maintenance --configure-mail-relay /opt/luminovia-portal/private/selfhost.env` prüfen und ggf. `--apply` ausführen `[Verifiziert: selfhost/README.md]`.
   - Falls Web-Push-VAPID neu gesetzt oder rotiert wird: `luminovia-maintenance --configure-web-push` über stdin nutzen (Achtung: neuer Public Key deaktiviert alle aktiven Push-Geräte bis zur Neuzustimmung!).
   - Falls das optionale `removal-auth`-Profil aktiv ist: `auth.jwt` hat maximal 24 Stunden Gültigkeit, muss vor Ablauf atomar ersetzt und der Container `removal-auth` danach neu erstellt werden `[Verifiziert: edge-removal.md]`.

---

## 8. Startreihenfolge, Health-Checks & Smoke-Tests

### 8.1 Verbindliche Startreihenfolge

```bash
set -euo pipefail
cd /opt/luminovia-portal/source/deploy/hostinger/selfhost

# 1. Datenbank & Mailpit prüfen/sicherstellen + Socket-Gate öffnen (falls noch nicht in Schritt 5.2 offen):
docker compose --project-name luminovia-supabase --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml -f ../finance/native-database.yml \
  up -d --wait db mailpit

/usr/local/libexec/luminovia-native-database --database-socket --check $LOGINS

# 2. Systemd-Units vor Start statisch prüfen:
systemd-analyze verify /etc/systemd/system/luminovia-*.service /etc/systemd/system/luminovia-*.socket

# 3. Private Worker-Familien starten (erzeugen /run/luminovia-edge/*, /run/luminovia-mail, /run/luminovia-webhook):
systemctl enable --now \
  luminovia-worker@entry.service \
  luminovia-worker@files.service \
  luminovia-worker@identity.service \
  luminovia-worker@integration.service \
  luminovia-worker@launch.service \
  luminovia-worker@platform.service \
  luminovia-worker@mail.service \
  luminovia-worker@webhook.service
# (Falls Account-Removal aktiviert: zusätzlich luminovia-worker@removal.service)

# 4. Vorbereitende Konfig-Checks für Delivery-Daemons offline ausführen:
sudo -u luminovia-notices -- /opt/luminovia-portal/finance/luminovia-notices --check
sudo -u luminovia-push -- /opt/luminovia-portal/finance/luminovia-push --check
sudo -u luminovia-webhook-relay -- /opt/luminovia-portal/finance/luminovia-webhook --check

# 5. Supabase Backend + Mail-Relay + Native Envoy (Schema 5) hochfahren:
# Hinweis: Prüfe, ob native-relay.yml in deinem compose.yml bereits enthalten ist oder als Overlay angehängt wird!
docker compose --project-name luminovia-supabase --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml \
  -f ../finance/native-mail.yml \
  -f ../finance/native-mail-admin.yml \
  -f ../finance/native-database.yml \
  -f compose.native.yml \
  up -d --wait --remove-orphans

# 6. Host-APIs & dedizierte HTTP-Adapter starten:
systemctl enable --now \
  luminovia-finance.service \
  luminovia-invite-http.service \
  luminovia-deletions-http.service \
  luminovia-website-enquiry.service \
  luminovia-webhook.service
# Optional falls genutzt:
# systemctl enable --now luminovia-h5p.service

# 7. Caddy-Proxy-Sockets unter /opt/luminovia-portal/www/.*.sock aktivieren:
systemctl enable --now \
  luminovia-finance-proxy.socket \
  luminovia-login-proxy.socket \
  luminovia-invite-proxy.socket \
  luminovia-documents-proxy.socket \
  luminovia-branding-proxy.socket \
  luminovia-lti-proxy.socket \
  luminovia-integration-proxy.socket \
  luminovia-deletions-proxy.socket \
  luminovia-website-proxy.socket

# 8. Caddy Web-Ingress mit web.env neu erstellen:
cd /opt/luminovia-portal/source/deploy/hostinger
docker compose --project-name luminovia-portal --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/web.env \
  -f compose.yml up -d --wait --force-recreate --remove-orphans web
```

### 8.2 Interne Health-Checks (vor Öffnung des Gateway-Fence!)

```bash
# 1. Lokale Rust Finance-API (127.0.0.1:18765):
curl -fsS http://127.0.0.1:18765/health/live   # Erwartung: "ok"
curl -sS -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:18765/rest/v1/rpc/dashboard_financial_summary \
  -H 'Content-Type: application/json' -d '{}'   # Erwartung: 401
curl -sS -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:18765/rest/v1/rpc/finance_forecast \
  -H 'Content-Type: application/json' -d '{}'   # Erwartung: 401
curl -sS -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:18765/rest/v1/rpc/invoice_history_overview \
  -H 'Content-Type: application/json' -d '{}'   # Erwartung: 401

# 2. Capabilities direkt über Finance-API (muss {"edition":"internal",...} liefern):
PUB_KEY="$(grep '^SUPABASE_PUBLISHABLE_KEY=' /opt/luminovia-portal/private/selfhost.env | cut -d= -f2- | tr -d "'\"")"
curl -fsS -X POST http://127.0.0.1:18765/rest/v1/rpc/installation_capabilities \
  -H "apikey: $PUB_KEY" -H 'Content-Type: application/json' -d '{}'

# 3. Container-Status & Mail-Relay-Health prüfen (kein functions-Container mehr!):
docker ps --format 'table {{.Names}}\t{{.Status}}'
docker exec luminovia-supabase-mail-relay-1 /app/luminovia-worker --mail-relay-health

# 4. Caddy-Sockets unter /opt/luminovia-portal/www prüfen (0600, keine Symlinks):
ls -l /opt/luminovia-portal/www/.*.sock
systemctl --no-pager --failed
```

### 8.3 Maintenance-Fence öffnen, Timer aktivieren & öffentliche Health-Checks

```bash
# 1. Gateway-Fence entfernen (nur wenn alle internen Checks grün waren!):
rm -f /opt/luminovia-portal/www/maintenance.enabled

# 2. Öffentliche Endpunkte über Caddy HTTPS prüfen (wie backend/src/bin/updater/compose.rs & monitoring/src/main.rs):
curl -fsS -I https://cms.luminovia.org/ | head -n 10
curl -fsS https://cms.luminovia.org/backend/auth/v1/health
curl -fsS https://cms.luminovia.org/backend/auth/v1/.well-known/jwks.json | head -c 300
curl -fsS -X POST https://cms.luminovia.org/backend/rest/v1/rpc/installation_capabilities \
  -H "apikey: $PUB_KEY" -H 'Content-Type: application/json' -d '{}'
# Erwartung: retired Edge-Pfade liefern 404; human-recovery liefert 410 {"error":"email_recovery_required"}:
curl -sS -o /dev/null -w 'human-recovery=%{http_code}\n' -X POST https://cms.luminovia.org/backend/functions/v1/human-recovery
curl -sS -o /dev/null -w 'hosted-reset=%{http_code}\n' https://cms.luminovia.org/__portal/hosted-reset

# 3. Genehmigte Rust-Timer + Monitoring + Backup aktivieren:
systemctl enable --now \
  luminovia-maintenance.timer \
  luminovia-publication.timer \
  luminovia-alerts.timer \
  luminovia-auth-events.timer \
  luminovia-notices.timer \
  luminovia-push.timer \
  luminovia-complete-backup.timer \
  luminovia-deployment-monitor.timer

# Erst wenn der Host Projektionswechsel gemäß Abschnitt 5.3 vor dem
# Dienststart sicherstellt, die automatische Aktivierung separat einschalten.
# systemctl enable --now luminovia-update.timer

# OS-Updates + 03:30-UTC-Reboot-Timer einrichten (prüft --check-fresh vor Ausführung!):
bash /opt/luminovia-portal/source/deploy/hostinger/maintenance/configure-os-daily.sh --apply

# 4. Systemd-Journal auf Fehler prüfen:
journalctl -u 'luminovia-*' --since "15 min ago" --no-pager | grep -Ei 'error|fail|panic|denied|refused' || echo "Keine kritischen Journal-Fehler"
```

### 8.4 Smoke-Test-Liste für jeden einzelnen Dienst

Nach der Öffnung des Systems einen echten autorisierten Smoke-Test-Durchlauf mit Test-/Admin-Konto (ohne produktive Kundendaten zu beschädigen) pro Dienst durchführen:

| Dienst | Konkrete Smoke-Prüfung & erwartetes Ergebnis |
| --- | --- |
| **Portal (`web` + `luminovia-api`)** | Startseite `https://cms.luminovia.org/` (200), Login per `/backend/functions/v1/human-login` (kein `apikey`-Leak), Dashboard/Finanzen (`/rest/v1/rpc/dashboard_financial_summary`), Kalender-Feed (`/backend/functions/v1/calendar-feed`), Branding (`GET /rest/v1/rpc/academy_public_branding`), direkter `POST /rest/v1/<tabelle>` wird von Caddy mit `405` abgewiesen. |
| **Academy (`luminovia-academy`)** | Offline-Health- & Lizenz-Prüfung: `/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-academy --health-report` bzw. `--validate-terms`; für statische Assets `/api/client.*` & PWA-Manifest über Caddy prüfen. |
| **Worker (`luminovia-worker@*`)** | Alle 8 Sockets aktiv (`entry`, `files`, `identity`, `integration`, `launch`, `platform`, `mail`, `webhook`); Datei-Reservierung & Download über `/backend/functions/v1/files`, Einladungs-HTTP-Fassade über `luminovia-invite-http` (`.invite-lecturer.sock`), Löschvorschau via `luminovia-deletions-http` (`.deletions.sock`). |
| **Relay (`mail-relay`)** | `docker exec luminovia-supabase-mail-relay-1 /app/luminovia-worker --mail-relay-health` = Exit 0; im Portal unter *Administration > Mail* `mail-admin` Status (`GET /backend/functions/v1/mail-admin`) und kontrollierten Verbindungstest für eigenen bestätigten Admin-Account ausführen. |
| **Push (`luminovia-push`)** | `sudo -u luminovia-push -- /opt/luminovia-portal/finance/luminovia-push --check`; einmaligen Testlauf via `systemctl start luminovia-push.service` prüfen und Journal (`journalctl -u luminovia-push.service -n 30`) kontrollieren (`PRÜFEN`: reales Endgerät separat verifizieren). |
| **Notices (`luminovia-notices`)** | `sudo -u luminovia-notices -- /opt/luminovia-portal/finance/luminovia-notices --check`; `systemctl start luminovia-notices.service` prüfen — verifiziert IPC-Auth gegen `/run/luminovia-mail/mail.sock` + SMTP-Einlieferung über `127.0.0.1:2526`. |
| **Website-Enquiry (`luminovia-website-enquiry`)** | Socket `/opt/luminovia-portal/www/.website-enquiry.sock` aktiv; `POST` ohne bzw. mit ungültigem Website-Token liefert `401`/`403`; autorisierter Test-Request mit `PORTAL_WEBSITE_ORIGIN` + gültigem Token über `/backend/functions/v1/website-enquiries` landet im Enquiry-Eingang. |
| **H5P (`luminovia-h5p`)** | Falls aktiviert: `systemctl status luminovia-h5p.service`; `curl -i -H "Host: test-launch.<H5P_SUFFIX>" http://127.0.0.1:6212/h5p/` liefert HTTP `200` + strenge Header, fremder Host liefert `404`; echtes `.h5p`-Paket im Kurs öffnen (`PRÜFEN`: Browser-Playback mit Wildcard-Zertifikat separat testen). |
| **Mail (`auth` + `luminovia-auth-events`)** | Passwort-Reset-/Einladungs-Mail über GoTrue an einen Test-Account auslösen; bei `luminovia-auth-events.timer` im Journal prüfen, dass Minutenticks ohne Backlog (`< 1024`) sauber durchlaufen. |
| **Backups & Wartungs-Timer** | `systemctl list-timers 'luminovia-*' 'apt-daily*'` zeigt alle erwarteten UTC-Nächstläufe; einmalig `systemctl start luminovia-complete-backup.service` testen und neues verschlüsseltes Set mit `--check-fresh --max-age-hours 26` bestätigen. |

---

## 9. Rollback-Prozedur

### 9.1 Entscheidungsmatrix: Wann wie zurückrollen?

| Situation | Maßnahme |
| --- | --- |
| **Fehler im Update-Lauf *vor* Öffnung des Gateway-Fence (`public_unblocked == false`)** | **Physisches Checkpoint-Rollback** (`runtime-checkpoint-v2` via `--atomic-recovery --restore-checkpoint`) + Rückspielung der gesicherten Quelldateien (`runtime-before/`). Fehlerhafte Kandidaten-Daten bleiben in `failed-state/` erhalten. |
| **Fehler *nach* Öffnung des Gateway-Fence (`public_unblocked == true`)** | **KEIN** automatisches Datenbank-/Storage-Rollback (`automatic_data_restore_forbidden_after_public_unblock`)! Gateway-Fence sofort wieder schließen und **Forward-Retry** (`luminovia-updater --once --retry-failed`) nutzen, um bereits zugelassene Schreibvorgänge nicht zu verlieren. |
| **Reines API-/Gateway-Routing-Problem (ohne Schema-/Daten-Änderung)** | Betreffende `PORTAL_RUST_*`-Schalter in `web.env` (und ggf. `selfhost.env`) auf `0` setzen, `web` neu erstellen (`force-recreate`). **Achtung:** Bei Schema 5 fehlt `functions`! Für echtes Edge-Fallback muss das vorherige Compose-Layout (mit `functions`) wiederhergestellt werden. |
| **Timer-/Scheduler-Störung (`maintenance`, `publication`, `alerts`)** | Betreffenden Timer stoppen/deaktivieren, `.approved`-Marker entfernen und unter dem exakten Advisory-Lock die zugehörigen `pg_cron`-Jobs einmalig restaurieren. |
| **Partieller Datenschaden / fehlgeschlagener Mount-Swap / Host-Ausfall** | **Komplett-Restore** aus dem verifizierten verschlüsselten Backup (`--restore-ops complete` auf sauberem Recovery-Cluster/Host, danach geordneter Neuaufbau). |

### 9.2 Exakte Rollback-Kommandos

```bash
# 1. Sofortige Schadensbegrenzung: Gateway schließen & DB-Socket-Gate sperren!
install -d -m 0755 /opt/luminovia-portal/www
printf 'Operator recovery required.\n' > /opt/luminovia-portal/www/maintenance.enabled
chmod 0644 /opt/luminovia-portal/www/maintenance.enabled
chmod 0700 /run/luminovia-postgres

# 2A. Physischer Checkpoint-Rollback (NUR wenn noch keine öffentlichen Schreibzugriffe nach dem Cutover erfolgten!):
# Prüfe zuerst: /opt/luminovia-portal/private/update-backups/<SET>/rollback-state/manifest.json
CHECKPOINT_DIR="/opt/luminovia-portal/private/update-backups/<DEIN_UPDATE_BACKUP_DIR>/rollback-state"
/usr/local/libexec/luminovia-native-database --atomic-recovery \
  --restore-checkpoint \
  --checkpoint "$CHECKPOINT_DIR" \
  --root /opt/luminovia-portal
# Optional bei vorherigem Schema-5-Zustand ergänzen: --no-edge --all-edge-handlers-native

# 2B. Forward-Retry (wenn public_unblocked == true und manualRecoveryRequired == true):
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --once \
  --retry-failed \
  --package /path/to/cms-release.tar.gz \
  --manifest /path/to/cms-release.json \
  --root /opt/luminovia-portal

# 3. Timer-zu-pg_cron-Rollback (Beispiel Retention & Publication):
systemctl stop luminovia-maintenance.timer luminovia-maintenance.service
rm -f /etc/luminovia/maintenance/retention-v1.approved
# In /etc/luminovia/maintenance/retention.env LUMINOVIA_MAINTENANCE=0 setzen,
# dann in PostgreSQL unter pg_advisory_xact_lock(hashtextextended('luminovia:retention-cutover',0))
# maintenance.schedule auf enabled=false setzen und die zuvor gesicherten cron.job-Befehle erneut anlegen.

# 4. Vollständige Datenwiederherstellung aus dem verschlüsselten Off-Host-Backup (auf isoliertem Recovery-Host / Desktop):
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops complete \
  --backup .local/hostinger/complete-backups/<VERIFIZIERTES_SET_ID> \
  --identity .local/hostinger/complete-backup-key/recovery.agekey
# Anschließend die rekonstruierten PGDATA/Storage/Configs kontrolliert in eine frische VM übernehmen und
# erst nach Health-Checks (Abschnitt 8.2) das Gateway entsperren.
```

---

## 10. Post-Migration: Bereinigung, Monitoring, Timer & CI

### 10.1 Veraltete Dateien und Units auf dem Server bereinigen

**Grundregel:** Nichts blind löschen, bevor das erste frische verschlüsselte `complete-backup` nach erfolgreicher Migration vorliegt und alle Smoke-Tests bestanden sind `[Verifiziert: compose.rs, config.rs, updates/README.md, native-only-preflight.md]`.

Zuerst den tatsächlichen Altbestand im Quellbaum von `/opt/luminovia-portal/source` nur-lesend inventarisieren:

```bash
/opt/luminovia-portal/source/deploy/hostinger/updates/luminovia-release-check \
  --installed-residuals --root /opt/luminovia-portal
```

Verifizierte Altdateien & Alt-Units (im Git-Repository bereits entfernt/ersetzt, auf KVM 1 nach erfolgreicher Übergabe bzw. durch die digestgeprüfte Updater-Bereinigung zu entfernen):

1. **Entfallene Python-/Node-Controller & Host-Skripte (Altbestand auf KVM 1):**
   - `deploy/hostinger/updates/updater.py`, `deploy/hostinger/updates/package.mjs` (und veraltete Kopien unter `/opt/luminovia-portal/control/updater.py` nach dem ersten erfolgreichen Cutover auf `deploy/hostinger/rust/luminovia-updater` entfernen)
   - `deploy/hostinger/maintenance/deployment_monitor.py`, `pg_preflight.py`, `atomic_recovery.py`
   - `deploy/hostinger/finance/native-database.py`
   - `deploy/hostinger/backups/complete_backup.py`, `restore_complete.mjs`, `database-summary.sql`
   - `deploy/hostinger/reset-live.py`
   - `scripts/mail-relay.py`, `deploy/hostinger/selfhost/migrate-mail-relay-env.mjs`
2. **Entfallene Delivery-/Edge-Adapter & Runtime-Reste:**
   - `deploy/hostinger/selfhost/runtime/` (`edge-runtime.d.ts`, `index.ts`, `memory-pressure.ts`, `safe-log.ts`, `worker-dispatch.mjs`)
   - `deploy/hostinger/company-course-webhook/worker.mjs`
   - `deploy/hostinger/notification-mail/` (`worker.py`, `worker.env.example`, `luminovia-notification-mail.{service,timer}`)
   - `deploy/hostinger/notification-push/` (`worker.mjs`, `worker.env.example`, `provenance.json`, `luminovia-notification-push.{service,timer}`)
   - Alle 43 Edge-Module (`RETIRED_EDGE_MODULES` in `compose.rs`) sowie alte Deno-Dateien (`deno.jsonc`, `deno.lock`, alte `course-documents/assets/{DejaVuSans.ttf,LICENSE-DejaVu.txt,README.md}`)
3. **Entfallene Schema-5-Compose-Dateien & Docker-Reste:**
   - `deploy/hostinger/finance/native-compose.yml`
   - `deploy/hostinger/supabase/upstream/volumes/db/{logs.sql,pooler.sql,webhooks.sql}`
   - `/etc/luminovia/edge-keys/*` (sofern Edge dauerhaft abgeschaltet bleibt)
   - Docker-Volume `deno-cache` (erst nach stabiler Schema-5-Laufzeit prüfen & entfernen: `docker volume rm luminovia-supabase_deno-cache`)
   - Veraltete Systemd-Dateien in `/etc/systemd/system/`: `luminovia-notification-mail.*`, `luminovia-notification-push.*`, `luminovia-web-reset.*` (danach `systemctl daemon-reload`).

### 10.2 Monitoring & Timer-Prüfung

```bash
# 1. Lokalen Deployment-Monitor-Status abfragen (kein Secret-Leak):
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --deployment-monitor --status

# 2. Alle aktiven Timer & nächste UTC-Ausführungszeiten kontrollieren:
systemctl list-timers --all 'luminovia-*' 'apt-daily*'

# Erwartete Soll-Taktung (UTC):
# - luminovia-complete-backup.timer   : täglich 02:00 UTC
# - apt-daily-upgrade.timer           : täglich 03:00 UTC (prüft Backup-Freshness <= 26h!)
# - luminovia-required-reboot.timer   : täglich 03:30 UTC (nur bei /run/reboot-required)
# - luminovia-update.timer            : bei freigegebener Automatik stündlich (Abschnitt 5.3)
# - luminovia-deployment-monitor.timer: alle 5 Minuten (OnUnitInactiveSec=5min)
# - luminovia-maintenance.timer       : alle 5 Minuten UTC (*:00/5:00)
# - luminovia-notices.timer           : alle 5 Minuten UTC (*:00/5:00 + 30s Jitter)
# - luminovia-push.timer              : alle 5 Minuten UTC (*:00/5:00 + 30s Jitter)
# - luminovia-publication.timer       : jede Minute UTC (*:*:00)
# - luminovia-auth-events.timer       : jede Minute UTC (*:*:00)
# - luminovia-alerts.timer          : alle 10 Minuten UTC (*:00/10:00)
```

### 10.3 GitHub Repository Variables, Secrets & CI-Einstellungen

Im GitHub-Repository `Luminovia-Training-Consulting/Luminovia-Management-Tool` prüfen und setzen `[Verifiziert: automatic-cms-release.yml, ci.yml, auto-merge.yml, cms-uptime.yml, daily-maintenance.yml]`:

| Typ | Name | Soll-Wert / Zweck |
| --- | --- | --- |
| **Repo Variable** | `PORTAL_RUST_PACKAGE` | `1` (baut x86_64-GNU-Binaries auf `ubuntu-22.04`) |
| **Repo Variable** | `PORTAL_RUST_STORAGE_ONLY` | `1` (striktes Schema ohne Vorwärts-Migrationen) |
| **Repo Variable** | `PORTAL_RUST_DELIVERY_ONLY` | `1` (ohne alte Node/Python Delivery-Worker) |
| **Repo Variable** | `PORTAL_RUST_NO_EDGE` | `1` (Schema 4+ ohne Deno/Edge-Adapter) |
| **Repo Variable** | `PORTAL_RUST_NATIVE_COMPOSE` | `1` (Schema 5 `native-compose-v1`, ohne `functions`-Service) |
| **Repo Variable** | `CMS_INSTALLED_BASELINE` | `d9d0bed6` (erst nach Bestätigung der 784 Migrationen bis `20261213161000` setzen!) |
| **Repo Variable** | `CMS_SUPABASE_URL` | `https://cms.luminovia.org/backend` (öffentliche Build-Variable für Vite) |
| **Repo Variable** | `CMS_SUPABASE_PUBLISHABLE_KEY` | `sb_publishable_...` (öffentlicher Schlüssel, passend zum Host!) |
| **Repo Variable** | `CMS_UPTIME_ORIGIN` | `https://cms.luminovia.org` (für `cms-uptime.yml`) |
| **Repo Variable** | `CMS_UPTIME_ALERTS_ENABLED` | `true` (optional, für Slack-Alarm bei Ausfall) |
| **Repo Secret** | `CMS_UPTIME_ALERT_WEBHOOK` | Slack Incoming Webhook auf `hooks.slack.com` (optional) |
| **Repo Variable** | `MAINTENANCE_APP_ID` | `5776881` (App-Slug `luminovia-portal-maintenance` für `daily-maintenance.yml` / `auto-merge.yml`) |
| **Environment Secret** | `MAINTENANCE_APP_PRIVATE_KEY` | Private Key im geschützten Environment `maintenance-signing` |

Hinweis zu den neuen **Rust-CI-Gates**: `Portal checks` (`ci.yml`) führt `luminovia-ci change-scope`, `luminovia-ci pr-check`, `luminovia-ops --runtime-test`, `cargo test` über `backend/` (inklusive `backend/tests/*`, z. B. `ops_runtime_1` mit `docs_and_policy`, `qa_smoke`, etc.) sowie `luminovia-maintenance --daily-updates candidate-check` aus `[Verifiziert: .github/workflows/ci.yml]`.

---

## 11. Troubleshooting-Tabelle

| Fehlercode / Symptom | Verifizierte Ursache | Lösung |
| --- | --- | --- |
| `storage_only_disallows_migration_plan` | `PORTAL_RUST_STORAGE_ONLY=1` mit verbleibenden `migrations` im Manifest, `--reviewed-migration-plan` oder inkonsistenter Aktivierungsanfrage | Vor Umschaltung fehlende Migrationen einspielen; Schema-5-Flags und Release-Manifest ohne Migrationen prüfen (`PRÜFEN`: ersten Live-Lauf von `luminovia-updater --once` verifizieren). |
| `installed_migration_prefix_mismatch` | Die 784 Basis-Migrationen bis `20261213161000` fehlen oder weichen im SHA-256 von `KVM_PREFIX_SHA256` ab | `supabase_migrations.schema_migrations` prüfen (`count`, `max(version)`), erst nach vollständigem Abgleich `CMS_INSTALLED_BASELINE=d9d0bed6` setzen. |
| `native_only_configuration_mismatch` | Verbotene Alt-Variablen in `/proc/<pid>/environ` (z. B. `SERVICE_ROLE_KEY`, `LUMINOVIA_CALENDAR_SERVICE_ROLE_KEY`) oder Diskrepanz zu `selfhost.env` | Alt-Variablen aus `/etc/luminovia/finance.env` & `workers/*.env` restlos entfernen, Systemd neu laden/starten. |
| `native_service_binary_mismatch` | `/proc/<pid>/exe` eines laufenden Dienstes verweist nicht auf dieselbe Datei-Inode wie die freigegebene Binary | Prüfen, ob `managed-runtime.conf` auf den richtigen Quellpfad (`rust/` vs. `finance/`) zeigt, Dienst neu starten. |
| `unsupported_native_host` | `PORTAL_RUST_RUNTIME=1` mit abweichendem `--root` (ungleich `/opt/luminovia-portal`) | Immer Standardpfad `/opt/luminovia-portal` verwenden. |
| `Database socket preflight failed` | `/run/luminovia-postgres` nach Reboot noch `0700`, HBA nicht `scram-sha-256`, fehlendes `NOINHERIT`-Login oder `cron.use_background_workers != on` | DB starten, `--database-socket --verify $LOGINS`, `chmod 0710 /run/luminovia-postgres`, `--check $LOGINS`. |
| `legacy_mail_delivery_not_drained` / `legacy_push_delivery_not_drained` | Alter Python-/Node-Timer `luminovia-notification-{mail,push}.{service,timer}` ist noch aktiv oder `enabled` | `systemctl stop` + `disable` auf die Legacy-Units anwenden und Warteschlange vorher leeren. |
| `operator_recovery_required` | Vorheriger Update-Versuch fehlgeschlagen (`manualRecoveryRequired=true` in `state.json`) | Fence belassen, Ursache im Journal klären; bei `forwardRetryAvailable=true` mit `--once --retry-failed --package ... --manifest ...` fortsetzen oder Checkpoint wiederherstellen. |
| `postgres_preflight_program_required` / `unsafe_native_database_guard` | `/usr/local/libexec/luminovia-native-database` fehlt, falscher Owner/Modus (`!= 0700` root) oder SHA-256 passt nicht zu `PORTAL_RUST_DB_GUARD_SHA256` | Binary prüfen (`chmod 0700`, `chown root:root`), korrekte SHA-256 in `selfhost.env` eintragen. |
| `retired_runtime_service` | Ein Manifest listet noch den stillgelegten `clamav`-Dienst | `clamav` aus Compose/Manifest entfernen (nur optionalen Host-`clamd` auf `127.0.0.1:3310` nutzen). |
| HTTP `404` / `405` / `503` an Caddy (`/backend/*`) | `maintenance.enabled` liegt in `/opt/luminovia-portal/www`, Flag-Mismatch zwischen `web.env` und `selfhost.env` (`invalidStorageProfile`) oder direkter Table-POST in `STORAGE_ONLY=1` | `maintenance.enabled` prüfen, Flags in `web.env` und `selfhost.env` exakt synchronisieren, Aufrufer auf `/rest/v1/rpc/*` prüfen. |
| `fresh_complete_backup_required` | Letztes verifiziertes Complete-Backup ist älter als 26 Stunden (blockiert auch OS-Updates!) | `--complete-backup --run` manuell anstoßen und Festplattenplatz (`>= 5 GiB`) prüfen. |

---

## 12. Finale Abnahme-Checkliste

Erst wenn **alle** Punkte abgehakt sind, gilt der Umstieg als abgeschlossen:

- [ ] **Vorab & Backups:** Vollständiges verschlüsseltes Backup unter `/var/backups/luminovia-complete` erstellt (`--check-fresh` grün), off-host kopiert, `manifest.json`-SHA-256 verglichen und `--restore-ops complete` erfolgreich auf dem Desktop durchgelaufen.
- [ ] **Binaries & Guard:** Alle Rust-Binaries aus dem exakt geprüften `main`-Commit auf dem `ubuntu-22.04`-Builder erstellt (`luminovia-{academy,api,maintenance,reader,updater,worker}`, `luminovia-{removal-auth,website-enquiry,notices,push,webhook,h5p}`, `luminovia-release-check`), Prüfsummen auf KVM 1 verifiziert, `/usr/local/libexec/luminovia-native-database` (`0700`) installiert und in `selfhost.env` gepinnt.
- [ ] **Datenbank & Logins:** Alle 784 Migrationen (bis `20261213161000`) bestätigt; sämtliche `NOINHERIT`-Logins aktiv; `/run/luminovia-postgres` über `--verify` + `0710` + `--check` aktiv und über `/etc/tmpfiles.d/luminovia-postgres.conf` boot-sicher konfiguriert; `luminovia-reader`-Projektionen in Schritt 1–6 fehlerfrei eingespielt und `NOTIFY pgrst, 'reload schema'` abgesetzt.
- [ ] **Schema 5 (`native-compose-v1`) & Edge-Stilllegung:** `PORTAL_RUST_STORAGE_ONLY=1`, `PORTAL_RUST_NATIVE_ONLY=1`, `PORTAL_RUST_NO_EDGE=1`, alle 14 Ingress-Flags synchron in `web.env` und `selfhost.env`; `compose.native.yml` aktiv; kein `functions`-Container; `--edge-retirement` und `--verify-native-compose` / `--verify-native-relay` grün.
- [ ] **Alle Kern-Dienste & Smoke-Tests grün:** `web`, `db`, `auth`, `mail-relay`, `rest`, `realtime`, `storage`, `api-gw`, `mailpit`, `luminovia-finance` (`127.0.0.1:18765`), alle 8 `luminovia-worker@*`-Instanzen, `invite-http`, `deletions-http`, `website-enquiry`, `notices`, `push`, `webhook`, (optional `h5p`), `luminovia-academy` sowie alle 9 Caddy-Proxy-Sockets getestet.
- [ ] **Gateway-Fence & Sicherheit:** `/opt/luminovia-portal/www/maintenance.enabled` entfernt; `/backend/functions/v1/human-recovery` liefert `410`; `/__portal/hosted-reset` liefert `404`; keine Service-Keys in `finance.env`/Worker-Envs/Frontend.
- [ ] **Timer & OS-Maintenance:** `luminovia-{maintenance,publication,alerts,auth-events,notices,push,complete-backup,deployment-monitor,update}.timer` sowie `apt-daily-upgrade.timer` und `luminovia-required-reboot.timer` aktiv (`systemctl list-timers`); `luminovia-deployment-monitor --status` meldet keinen Vorfall.
- [ ] **Altlasten & GitHub CI:** Gelöschte Python-/Node-Units gestoppt/deaktiviert, Altdateien nach inventarisierter Prüfung bereinigt (`--installed-residuals`); GitHub-Variablen (`PORTAL_RUST_PACKAGE=1`, `PORTAL_RUST_STORAGE_ONLY=1`, `PORTAL_RUST_DELIVERY_ONLY=1`, `PORTAL_RUST_NO_EDGE=1`, `PORTAL_RUST_NATIVE_COMPOSE=1`, `CMS_INSTALLED_BASELINE=d9d0bed6`, `CMS_UPTIME_ORIGIN`, `MAINTENANCE_APP_ID=5776881`) gesetzt.
- [ ] **Verifizierte Live-Abnahme (`PRÜFEN`):** Erster unbeaufsichtigter Schema-5-Lauf (`luminovia-updater --once`), `--edge-retirement` und KVM-1-Abnahmekriterien im Betriebslog vermerkt.

---

### Weiterführende verifizierte Dokumente im Repository

- [Hostinger Deployment Übersicht](README.md)
- [Instanz- & Wartungshandbuch](maintenance/README.md)
- [Backup- & Recovery-Handbuch](backups/README.md)
- [Selfhost Compose & Konfiguration](selfhost/README.md)
- [Native Finance-, Worker- & Ingress-Referenz](finance/README.md)
- [Privater PostgreSQL-Socket auf KVM 1](finance/native-database.md)
- [Native-Only Preflight](../../docs/architecture/revamp/native-only-preflight.md)
- [Projektions-Release-Gates](../../docs/architecture/revamp/projection-releases.md)
- [Edge-Removal & Account-Profil](../../docs/architecture/revamp/edge-removal.md)
- [Migrationsabschluss & offene Abnahmepunkte](../../docs/architecture/revamp/migration-closeout.md)
- [Betriebs- & Support-Handbuch (Deutsch)](../../docs/customer-handoff/OPERATIONS-AND-SUPPORT.de.md)
