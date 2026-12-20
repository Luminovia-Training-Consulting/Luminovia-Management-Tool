# Rust migration on Hostinger KVM 1

Use this procedure for the first transition from the legacy portal to Schema 5. The [operator checklist](../../docs/MIGRATION.md) covers the order of work. The shell excerpts are separate steps for a prepared Linux host. Run the entire procedure on an isolated recovery copy first. Stop at any failed check. Keep an independent console open and record each transition in the operator log.

## 0. Release boundary

Use the same reviewed commit for the browser bundle, API, worker executables, Reader, systemd units, generated Compose and gateway. The development release workflow packages a candidate after both push suites succeed. Publishing a package does not install native prerequisites. A legacy Python controller cannot be assumed to implement a native handoff.

* Preserve the Supabase database, authentication identities, storage bytes, encryption keys, mail queues and existing contract history.
* Replace application endpoints and scheduled jobs with their Rust owners. Preserve the public route names, including the compatibility paths under `/functions/v1/`.
* Confirm that the native Compose, relay, application, delivery and storage handoffs are complete before retiring any legacy owner. Never run two writers for the same queue.
* Keep the update timer disabled until a rehearsed host controller handles projection updates before startup. The repository updater alone does not do this.

## 1. Preflight

### 1.1 Release inputs

Check the versions in the selected commit's toolchain files, lockfiles, release manifest and generated Compose. Use the reviewed Linux build from the exact release, including its checksums and provenance. Reject a source archive, a partial transfer, an unexpected executable, an unknown manifest or a mixed revision.

### 1.2 Capacity and networking

Allow at least 5 GiB for backup plus separate space for staging, database recovery, image layers and a rollback checkpoint. Confirm UTC synchronisation, DNS, gateway reachability, mount boundaries and a working Docker engine. Keep atomic renames on one filesystem.

```bash
df -h /opt/luminovia-portal /var/backups /var/lib/docker

stat -c '%d %m' /opt/luminovia-portal /opt/luminovia-portal/data /var/lib/docker/volumes

timedatectl status

docker network inspect luminovia-portal-backend >/dev/null && echo "network ok"
docker ps --format 'table {{.Names}}\t{{.Image}}\t{{.Status}}'
which age && age --version
which flock && systemctl --version | head -n 1

dig +short cms.luminovia.org A
```

### 1.3 Existing ownership

Record current release identifiers and timer states privately. Check paths, owners and modes without printing secret contents. On a legacy host the native tools may be absent. Their absence means the native installation is still pending.

```bash
ls -ld /opt/luminovia-portal /opt/luminovia-portal/private /opt/luminovia-portal/www /etc/luminovia
readlink -f /opt/luminovia-portal/www/current

/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --installed --root /opt/luminovia-portal || true
/opt/luminovia-portal/source/deploy/hostinger/updates/luminovia-release-check --installed-profile --root /opt/luminovia-portal || true
/opt/luminovia-portal/source/deploy/hostinger/updates/luminovia-release-check --installed-residuals --root /opt/luminovia-portal || true
```

### 1.4 Configuration inventory

Inventory the private web and selfhost environments, systemd credentials, database socket roles, application signing and encryption keys, TLS, origins, notification credentials and backup recipient. Keep a recoverable encrypted copy. Do not copy secret files into a release package. Verify the [native database protocol](finance/native-database.md) and [maintenance requirements](maintenance/README.md).

## 2. Backup and restore rehearsal

### 2.1 Recovery identity

Use the existing off-host private identity matching the installed recipient. Only provision a new identity for a new backup setup. Keep the private key off the VPS and outside Git. Store only the public recipient on the host.

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --create-recovery-key --directory .local/hostinger/complete-backup-key
```

### 2.2 Encrypted backup

A full backup interrupts application writers, Mailpit and Caddy. Schedule the interruption. On a legacy host use its installed backup implementation before replacing anything. Check the recipient, destination, disk space and retention rules first. The freshness check is read-only. Running the backup is a separate maintenance operation.

```bash
set -euo pipefail
legacy=/opt/luminovia-portal/source/deploy/hostinger/backups/complete_backup.py
python3 -B "$legacy" --check-fresh --max-age-hours 26
```

During the approved window, use `python3 -B "$legacy" --run` on the legacy installation. Record the completed set ID, verify the specific directory with `--verify-ciphertext` and repeat the freshness check. Confirm all previously running services recovered. On an already native installation use the following equivalent steps, setting the actual set ID after the run.

```bash
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup --run

: "${SET_ID:?Set SET_ID to the completed backup ID reported by the backup job}"
echo "SET_ID=$SET_ID"

sha256sum "/var/backups/luminovia-complete/$SET_ID/manifest.json"

/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup \
  --verify-ciphertext "/var/backups/luminovia-complete/$SET_ID"

/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup \
  --check-fresh --max-age-hours 26
```

### 2.3 Off-host verification

Record the manifest digest through a trusted channel. On the isolated recovery machine, set `SET_ID` and `MANIFEST_SHA256` for this exact set. Verify the copy before decrypting. Keep outbound mail, webhooks, production domains and production volumes disconnected. Inspect the database, roles, storage and configuration after recovery. Record the recovery time and reconcile files against both document versions and course source digests.

```bash
set -euo pipefail
: "${SET_ID:?Set the exact completed backup ID}"
: "${MANIFEST_SHA256:?Set the independently recorded manifest digest}"
mkdir -p -m 0700 .local/hostinger/complete-backups
rsync -av --chmod=D700,F600 "root@srv2163645.hstgr.cloud:/var/backups/luminovia-complete/$SET_ID/" \
  ".local/hostinger/complete-backups/$SET_ID/"

sha256sum ".local/hostinger/complete-backups/$SET_ID/manifest.json"

cargo run --locked --manifest-path scripts/revamp/migration-history/Cargo.toml -- \
  recovery-reader verify \
  --backup ".local/hostinger/complete-backups/$SET_ID" \
  --manifest-sha256 "${MANIFEST_SHA256:?Use the independently recorded manifest digest}" \
  --max-age-hours 26

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops complete \
  --backup ".local/hostinger/complete-backups/$SET_ID" \
  --manifest-sha256 "$MANIFEST_SHA256" \
  --identity .local/hostinger/complete-backup-key/recovery.agekey

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops pitr-rehearsal
```

The separate `--restore-ops check` command expects a plaintext dump layout. Use `complete` for the encrypted set. The PITR exercise uses synthetic data. A provider snapshot supplements the application backup. A successful verification of ciphertext alone does not establish a working restore.

## 3. Maintenance and traffic control

### 3.1 Hold automation and close the gateway

Disable automatic updates before publishing a candidate that could reach the legacy controller. Wait for any running update to finish. Record which units existed so rollback can restore their previous state.

```bash
systemctl disable --now luminovia-update.timer
systemctl show luminovia-update.timer luminovia-update.service -p Id -p ActiveState -p UnitFileState
```

Both units must be inactive. Only during the actual cutover, pause installed schedulers and create the maintenance marker. Confirm the public gateway returns the expected maintenance response. Verify all timer and service states explicitly, including any optional units skipped by the commands.

```bash
systemctl stop luminovia-update.timer
systemctl stop luminovia-deployment-monitor.timer 2>/dev/null || true
systemctl stop luminovia-maintenance.timer luminovia-publication.timer \
  luminovia-alerts.timer luminovia-auth-events.timer luminovia-notices.timer luminovia-push.timer 2>/dev/null || true

systemctl stop luminovia-notification-mail.timer luminovia-notification-push.timer 2>/dev/null || true

install -d -m 0755 /opt/luminovia-portal/www
printf 'Operator recovery required.\n' > /opt/luminovia-portal/www/.maintenance.enabled.tmp
chmod 0644 /opt/luminovia-portal/www/.maintenance.enabled.tmp
mv -fT /opt/luminovia-portal/www/.maintenance.enabled.tmp /opt/luminovia-portal/www/maintenance.enabled

curl -sS -o /dev/null -w '%{http_code}\n' https://cms.luminovia.org/backend/rest/v1/rpc/installation_capabilities
```

Before changing any live files, confirm the rehearsed recovery owner in section 9. Stop if neither a verified controller checkpoint procedure nor an independently tested full recovery is available.

### 3.2 Drain writers

Drain pending operations and stop installed workers, sockets, cron jobs and other database clients. Check for remaining writers in PostgreSQL. The command below applies only to the old Compose project while its service names are still available. Stop on any error and verify the actual container list before proceeding. Keep the database running. Check service status again after stopping.

```bash
cd /opt/luminovia-portal/source/deploy/hostinger/selfhost
docker compose --project-name luminovia-supabase \
  --project-directory /opt/luminovia-portal/source/deploy/hostinger/selfhost \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml \
  stop auth rest realtime storage api-gw functions
```

## 4. Stage the native release

### 4.1 Package on a trusted Linux builder

Prefer the published `cms-dev-<full commit>` package. Match the exact tag and commit, both uploaded asset digests, the public build settings and every manifest entry before staging. Build on a separate Linux machine only when no matching package is available. The build-only launcher shares the updater's packager and keeps the release build isolated. Its small dependency set avoids compiling the application with the development profile before compiling the native release. A production host receiving the verified archive needs no build container.

Prefer the verified `cms-release.tar.gz` and `cms-release.json` pair from Automatic CMS release. For a reproducible build use the versions in the selected workflow. Use a clean workspace and a new output directory.

```bash
export RUSTUP_TOOLCHAIN=1.100.1
export PORTAL_RUST_PACKAGE=1
export PORTAL_RUST_STORAGE_ONLY=1
export PORTAL_RUST_DELIVERY_ONLY=1
export PORTAL_RUST_NO_EDGE=1
export PORTAL_RUST_NATIVE_COMPOSE=1
export PORTAL_KVM_BASELINE=d9d0bed6
export VITE_SUPABASE_URL="https://cms.luminovia.org/backend"
export VITE_SUPABASE_PUBLISHABLE_KEY="${VITE_SUPABASE_PUBLISHABLE_KEY:?Set the public build key}"

npm ci
npx vite build
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo run --locked --manifest-path backend/Cargo.toml --features release-pack --bin luminovia-package -- \
  --package-release --commit "$(git rev-parse HEAD)" --output /tmp/cms-release
```

### 4.2 First installation

The following build commands document binary ownership. Match the feature flags and target ABI to the release. Transfer the reviewed files to an isolated staging path, verify all digests, retain rollback copies and install the matching tree under maintenance. Never copy Windows binaries to the VPS.

```bash
cd backend
rustup toolchain install 1.100.1 --profile minimal --no-self-update

cargo +1.100.1 build --release --locked --features calendar-api,finance-db \
  --bin luminovia-academy \
  --bin luminovia-api \
  --bin luminovia-maintenance \
  --bin luminovia-reader \
  --bin luminovia-worker \
  --bin luminovia-updater

cargo +1.100.1 build --release --locked --features calendar-api,finance-db \
  --bin luminovia-removal-auth \
  --bin luminovia-website-enquiry \
  --bin luminovia-notices \
  --bin luminovia-push \
  --bin luminovia-webhook

cargo +1.100.1 build --release --locked --features revamp-tools --bin luminovia-release-check

cargo +1.100.1 build --release --locked --manifest-path ../scripts/revamp/migration-history/Cargo.toml --bin migration-history

sha256sum target/release/luminovia-*
```

After installing the matching files, check ownership, modes and guard protocols. The checkpoint protocol must report `runtime-checkpoint-v2` and the backup protocol `update-backup-v1`. Record the independently verified guard digest for both settings in section 7.

```bash
install -d -m 0755 -o root -g root \
  /opt/luminovia-portal/source/deploy/hostinger/rust \
  /opt/luminovia-portal/source/deploy/hostinger/finance \
  /opt/luminovia-portal/source/deploy/hostinger/updates

chmod 0755 /opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-{academy,api,maintenance,reader,worker,updater}
chmod 0755 /opt/luminovia-portal/source/deploy/hostinger/finance/luminovia-{removal-auth,website-enquiry,notices,push,webhook}
chmod 0755 /opt/luminovia-portal/source/deploy/hostinger/updates/luminovia-release-check
chown root:root /opt/luminovia-portal/source/deploy/hostinger/{rust,finance,updates}/luminovia-*

install -o root -g root -m 0700 \
  /opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance \
  /usr/local/libexec/luminovia-native-database

/usr/local/libexec/luminovia-native-database --runtime-checkpoint-version
/usr/local/libexec/luminovia-native-database --update-backup-version
sha256sum /usr/local/libexec/luminovia-native-database
```

### 4.3 Service ownership

Review all service identities against the installed units. Preserve existing file access when changing groups. Disable the old mail, push and reset services only during the coordinated switch. Keep their configuration for rollback.

```bash
for unit in \
  luminovia-notification-mail.timer luminovia-notification-mail.service \
  luminovia-notification-push.timer luminovia-notification-push.service \
  luminovia-web-reset.socket; do
  systemctl stop "$unit" 2>/dev/null || true
  systemctl disable "$unit" 2>/dev/null || true
done

getent group luminovia-db-clients >/dev/null || groupadd --system luminovia-db-clients
getent group luminovia-website-gateway >/dev/null || groupadd --system luminovia-website-gateway

for svc in entry files identity integration launch platform mail webhook removal \
           maintenance publication alerts auth-events notices push \
           website-enquiry invite-http deletions-http; do
  getent group "luminovia-$svc" >/dev/null || groupadd --system "luminovia-$svc"
  id "luminovia-$svc" >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin \
    -g "luminovia-$svc" "luminovia-$svc"
done
id luminovia-webhook-relay >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin \
  -g luminovia-webhook luminovia-webhook-relay
usermod -g luminovia-mail luminovia-notices
usermod -g luminovia-mail luminovia-push
usermod -g luminovia-website-gateway luminovia-website-enquiry
```

Install units from the reviewed release. Confirm all source paths exist before replacing any unit. Run systemd verification and inspect any failures before starting services.

```bash
SRC=/opt/luminovia-portal/source/deploy/hostinger

install -m 0644 "$SRC"/finance/*.service "$SRC"/finance/*.timer "$SRC"/finance/*.socket /etc/systemd/system/
install -m 0644 "$SRC"/updates/luminovia-update.{service,timer} /etc/systemd/system/
install -m 0644 "$SRC"/backups/luminovia-complete-backup.{service,timer} /etc/systemd/system/
install -m 0644 "$SRC"/maintenance/luminovia-deployment-monitor.{service,timer} /etc/systemd/system/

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

for u in luminovia-website-enquiry luminovia-notices luminovia-push luminovia-webhook; do
  install -d -m 0755 "/etc/systemd/system/${u}.service.d"
  install -m 0644 "$SRC/finance/${u}.service.d/managed-runtime.conf" \
    "/etc/systemd/system/${u}.service.d/managed-runtime.conf"
done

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

systemctl daemon-reload
```

## 5. Database baseline and projections

### 5.1 Verify the installed migration history

Run this read-only check on PostgreSQL 17 before changing the deployment profile. The canonical inventory contains a single UTF-8 source string per version. The count, shape and digest must match the pinned values in `backend/src/bin/updater/migration.rs`. Failure means stop and investigate the installed journal on a clone.

```bash
set -euo pipefail
docker exec -i luminovia-supabase-db-1 psql -X -v ON_ERROR_STOP=1 -U postgres -d postgres <<'SQL'
BEGIN READ ONLY;
SET LOCAL statement_timeout = '15s';
DO $check$
DECLARE n bigint; bad bigint; fingerprint text;
BEGIN
  SELECT count(*), count(*) FILTER (WHERE cardinality(statements) IS DISTINCT FROM 1 OR statements[1] IS NULL),
         encode(sha256(convert_to('[' || string_agg(
           format('{"sha256":"%s","version":"%s"}', encode(sha256(convert_to(statements[1],'UTF8')),'hex'), version),
           ',' ORDER BY version) || ']', 'UTF8')), 'hex')
  INTO n, bad, fingerprint
  FROM supabase_migrations.schema_migrations;
  IF n <> 784 OR bad <> 0 OR fingerprint IS DISTINCT FROM 'c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110' THEN
    RAISE EXCEPTION 'Installed migration history differs from the pinned baseline';
  END IF;
END
$check$;
ROLLBACK;
SQL
```

The last version is `20261213161000`. Run the [database audit](../../docs/architecture/revamp/database-preflight.md) before and after the rehearsal. Resolve any missing history in the earlier supported deployment mode. Never replay the archive on an installed database. Schema 5 with `PORTAL_RUST_STORAGE_ONLY=1` accepts no pending application migrations. A reviewed migration plan is inappropriate for this zero-migration transition. The local `--once` operation applies changes and can start services. It is not a dry run or a legacy installer.

### 5.2 Private PostgreSQL socket

Create dedicated LOGIN NOINHERIT roles with SCRAM credentials and only the memberships specified by the native database guide. Do not grant superuser, database creation, role creation, replication or BYPASSRLS. Separate Reader and Command logins. Prepare the socket with the pinned guard and verify the mounted path before allowing clients. Preserve the closed gate across reboot until validation succeeds.

```bash
LOGINS="luminovia_reader luminovia_command luminovia_chat luminovia_calendar luminovia_xapi luminovia_deletion luminovia_entry_worker luminovia_files_worker luminovia_identity_worker luminovia_integration_worker luminovia_launch_worker luminovia_mail_worker luminovia_webhook_worker luminovia_maintenance luminovia_publication luminovia_alerts luminovia_auth_events luminovia_push_operator"

/usr/local/libexec/luminovia-native-database --database-socket --prepare $LOGINS

cd /opt/luminovia-portal/source/deploy/hostinger/selfhost
docker compose --project-name luminovia-supabase --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml \
  -f ../finance/native-database.yml \
  up -d --wait --force-recreate db

/usr/local/libexec/luminovia-native-database --database-socket --verify $LOGINS
chmod 0710 /run/luminovia-postgres
/usr/local/libexec/luminovia-native-database --database-socket --check $LOGINS

POSTGRES_UID="$(stat -c '%u' /run/luminovia-postgres/socket)"
cat > /etc/tmpfiles.d/luminovia-postgres.conf <<EOF
d /run/luminovia-postgres 0700 root luminovia-db-clients -
d /run/luminovia-postgres/socket 2710 ${POSTGRES_UID} luminovia-db-clients -
EOF
```

### 5.3 Reader and Command installation

Use the matching Reader as schema owner with all Rust clients stopped. Substitute the actual role names consistently. Use the dedicated removal workflow instead of `--deletion-all` when the native removal executor owns deletion. Use `--identity-worker-profiles` only if that worker is authorised to initialise missing profiles.

```bash
READER_BIN=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-reader
PSQL="docker exec -i luminovia-supabase-db-1 psql -U postgres -d postgres -X -v ON_ERROR_STOP=1"

set -euo pipefail
"$READER_BIN" luminovia_reader luminovia_command | $PSQL
"$READER_BIN" --check-cutover luminovia_reader luminovia_command | $PSQL

"$READER_BIN" --chat-keys luminovia_chat | $PSQL
"$READER_BIN" --calendar luminovia_calendar | $PSQL

"$READER_BIN" --deletion-all luminovia_deletion | $PSQL

"$READER_BIN" --mail-writer luminovia_command | $PSQL

"$READER_BIN" --entry-worker luminovia_entry_worker | $PSQL
"$READER_BIN" --files-worker luminovia_files_worker | $PSQL
"$READER_BIN" --identity-worker luminovia_identity_worker | $PSQL
"$READER_BIN" --integration-worker luminovia_integration_worker | $PSQL
"$READER_BIN" --launch-worker luminovia_launch_worker | $PSQL

"$READER_BIN" --mail-worker luminovia_mail_worker | $PSQL
"$READER_BIN" --webhook-worker luminovia_webhook_worker | $PSQL

# Optional xAPI export only
# "$READER_BIN" --xapi-key luminovia_xapi | $PSQL
```

After installing worker projections and before starting the API, recheck the installed columns, types, privileges and login constraints. The check emits a read-only SQL transaction. Both commands must succeed.

```bash
set -euo pipefail
"$READER_BIN" --check-cutover luminovia_reader luminovia_command | $PSQL
```

If any step fails, keep the gateway closed. Each script has its own transaction. Record completed steps before retrying or restoring the checkpoint. The release inventory `native-projections-v1` does not install projections. The optional `--refresh-plan` renderer emits NUL-separated scripts that require separate sessions. Never pipe its raw output to psql.

### 5.4 Scheduled work and schema cache

Install the matching maintenance projections and reload the PostgREST schema cache. Reloading alone cannot create a missing view. Verify grants and test each worker using its intended login.

```bash
MAINT_BIN=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance
PSQL="docker exec -i luminovia-supabase-db-1 psql -U supabase_admin -d postgres -X -v ON_ERROR_STOP=1"

"$MAINT_BIN" --emit-views | $PSQL
"$MAINT_BIN" --emit-publication-views | $PSQL
"$MAINT_BIN" --emit-alerts-views | $PSQL
"$MAINT_BIN" --emit-auth-events-views | $PSQL
"$MAINT_BIN" --emit-push-views | $PSQL

docker exec -i luminovia-supabase-db-1 psql -U postgres -d postgres -X -qAt \
  -c "NOTIFY pgrst, 'reload schema';"
```

## 6. Edge retirement

Check the proposed routing inventory against the actual deployed services. Only pass capabilities that have been proven on the host. This example represents the complete target.

```bash
printf '["portal","login","invite","documents","branding","lti","lti_full","integration","website","mail_admin","direct_accounts","all_edge_handlers_native","delivery","no_edge"]' \
  | /opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --edge-retirement \
  | jq .
```

Verify the Schema 5 manifest, relay ownership, gateway and generated storage routes on the staged, generated release tree before stopping services. Supply the standalone Compose file on standard input to both verifiers. Repeat the checks against the installed tree. Complete endpoint tests before stopping the old functions runtime. Retain the old image, source and Deno cache through the rollback window. After verifying the switch on the clone and draining writers, remove only the legacy functions container using its original Compose project. Even a stopped functions container blocks acceptance. Verify the service list and volumes before any removal.

```bash
set -euo pipefail
: "${RELEASE_ROOT:?Set the root of the verified release tree}"
host="$RELEASE_ROOT/deploy/hostinger"
"$host/rust/luminovia-maintenance" --verify-native-compose < "$host/selfhost/compose.yml"
"$host/rust/luminovia-maintenance" --verify-native-relay < "$host/selfhost/compose.yml"
"$host/rust/luminovia-maintenance" --render-storage-routes < "$host/Caddyfile" >/dev/null
```

## 7. Configuration and secret rotation

### 7.1 Configuration templates

Merge settings into the existing private files. Never overwrite the entire environment from these excerpts. Substitute real digests, allowed origins, groups and deployment-specific values. Keep optional features disabled unless provisioned. Schema 5 does not bundle the optional H5P executable or service. For installations using H5P, provision and verify the [separate runtime](../lms-content/h5p/README.md), account, service and origin before switching traffic. Keep the disabled placeholder only on installations without H5P. The first excerpt targets `private/web.env`.

```dotenv
PORTAL_DOMAIN=cms.luminovia.org
PORTAL_LTI_TOOL_ORIGINS='self'
PORTAL_SCORM_RUNTIME_DOMAIN=scorm-disabled.invalid
PORTAL_H5P_RUNTIME_DOMAIN=h5p-disabled.invalid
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

The second excerpt targets `private/selfhost.env`. Match the native login names to section 5 and verify the [host profile](../../docs/architecture/revamp/native-only-preflight.md).

```dotenv
PORTAL_APP_ORIGIN="https://cms.luminovia.org"
PORTAL_MAIL_TEMPLATE_ORIGIN="https://cms.luminovia.org"
PORTAL_WEBSITE_ENQUIRIES_ENABLED="false"
PORTAL_WEBSITE_INTEGRATION_TOKEN=""

PORTAL_RUST_MAIL_ADMIN_INGRESS="1"
PORTAL_RUST_RUNTIME="1"
PORTAL_RUST_STORAGE_ONLY="1"
PORTAL_RUST_NATIVE_ONLY="1"
PORTAL_RUST_NO_EDGE="1"
PORTAL_RUST_DB_SOCKET="1"
PORTAL_RUST_DB_GUARD_SHA256="<64-HEX-GUARD-DIGEST>"
PORTAL_RUST_CHECKPOINT_SHA256="<64-HEX-GUARD-DIGEST>"

PORTAL_RUST_EDGE_USERS="1"
PORTAL_RUST_FINANCE="1"

PORTAL_RUST_READER_LOGIN="luminovia_reader"
PORTAL_RUST_COMMAND_LOGIN="luminovia_command"
PORTAL_RUST_MAIL_WRITER_LOGIN="luminovia_command"
PORTAL_RUST_CHAT_LOGIN="luminovia_chat"
PORTAL_RUST_CALENDAR_LOGIN="luminovia_calendar"
PORTAL_RUST_XAPI_LOGIN="luminovia_xapi"
PORTAL_RUST_DELETION_LOGIN="luminovia_deletion"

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
PORTAL_RUST_MAIL_GID="<NUMERIC-GID-luminovia-mail>"
PORTAL_RUST_WEBHOOK_WORKER="1"
PORTAL_RUST_WEBHOOK_LOGIN="luminovia_webhook_worker"

PORTAL_RUST_NOTICE_DELIVERY="1"
PORTAL_RUST_PUSH_DELIVERY="1"
PORTAL_RUST_WEBHOOK_DELIVERY="1"
PORTAL_RUST_MAINTENANCE="1"
PORTAL_RUST_PUBLICATION="1"
PORTAL_RUST_ALERTS="1"
PORTAL_RUST_AUTH_EVENTS="1"
PORTAL_RUST_RESERVED_PROFILES="1"
```

### 7.2 Rotation

Rotate one credential family at a time with an overlap period and rollback copy. Update consumers before revocation. Test tokens, mail and webhook delivery and historical encrypted records. Preserve the keys needed for existing data and older backup sets.

## 8. Start and accept the release

### 8.1 Start order

Keep public traffic fenced. Verify PostgreSQL, socket access, authentication, storage and relay health before starting Rust clients. Check all unit paths and credentials. Enable each queue owner only after its old owner has stopped. Run each delivery checker with its actual unit environment and managed-runtime bind mount. The service path under `/opt/luminovia-portal/finance` exists inside the unit namespace. See [notices](finance/native-notices.md), [push](finance/native-push.md) and [webhooks](finance/webhook-delivery.md). Follow the overlay order in the [controller](../../backend/src/bin/updater/compose.rs). Include the removal overlay before mail when the account-removal profile is active.

```bash
set -euo pipefail
cd /opt/luminovia-portal/source/deploy/hostinger/selfhost

docker compose --project-name luminovia-supabase --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml -f ../finance/native-database.yml \
  up -d --wait db mailpit

/usr/local/libexec/luminovia-native-database --database-socket --check $LOGINS

systemd-analyze verify /etc/systemd/system/luminovia-*.service /etc/systemd/system/luminovia-*.socket

systemctl enable --now \
  luminovia-worker@entry.service \
  luminovia-worker@files.service \
  luminovia-worker@identity.service \
  luminovia-worker@integration.service \
  luminovia-worker@launch.service \
  luminovia-worker@platform.service \
  luminovia-worker@mail.service \
  luminovia-worker@webhook.service

docker compose --project-name luminovia-supabase --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/selfhost.env \
  -f compose.yml \
  -f ../finance/native-mail.yml \
  -f ../finance/native-mail-admin.yml \
  -f compose.native.yml \
  -f ../finance/native-database.yml \
  up -d --wait

systemctl enable --now \
  luminovia-finance.service \
  luminovia-invite-http.service \
  luminovia-deletions-http.service \
  luminovia-website-enquiry.service \
  luminovia-webhook.service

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

cd /opt/luminovia-portal/source/deploy/hostinger
docker compose --project-name luminovia-portal --project-directory "$PWD" \
  --env-file /opt/luminovia-portal/private/web.env \
  -f compose.yml up -d --wait --force-recreate --remove-orphans web
```

### 8.2 Internal checks

Expect a healthy process and rejected unauthenticated protected operations. Investigate timeouts and 5xx responses. Check the status of every unit and timer.

```bash
curl -fsS http://127.0.0.1:18765/health/live
curl -sS -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:18765/rest/v1/rpc/dashboard_financial_summary \
  -H 'Content-Type: application/json' -d '{}'
curl -sS -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:18765/rest/v1/rpc/finance_forecast \
  -H 'Content-Type: application/json' -d '{}'
curl -sS -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:18765/rest/v1/rpc/invoice_history_overview \
  -H 'Content-Type: application/json' -d '{}'

PUB_KEY="$(grep '^SUPABASE_PUBLISHABLE_KEY=' /opt/luminovia-portal/private/selfhost.env | cut -d= -f2- | tr -d "'\"")"
curl -fsS -X POST http://127.0.0.1:18765/rest/v1/rpc/installation_capabilities \
  -H "apikey: $PUB_KEY" -H 'Content-Type: application/json' -d '{}'

docker ps --format 'table {{.Names}}\t{{.Status}}'
docker exec luminovia-supabase-mail-relay-1 /app/luminovia-worker --mail-relay-health

ls -l /opt/luminovia-portal/www/.*.sock
systemctl --no-pager --failed
```

### 8.3 Reopen the gateway

Only reopen after internal checks and rollback verification. Set the public publishable key locally. Verify external health and review logs for errors without copying personal data. Enable only the timers whose work has been handed over. Keep the automatic update timer separate.

```bash
rm -f /opt/luminovia-portal/www/maintenance.enabled

curl -fsS -I https://cms.luminovia.org/ | head -n 10
curl -fsS https://cms.luminovia.org/backend/auth/v1/health
curl -fsS https://cms.luminovia.org/backend/auth/v1/.well-known/jwks.json | head -c 300
curl -fsS -X POST https://cms.luminovia.org/backend/rest/v1/rpc/installation_capabilities \
  -H "apikey: $PUB_KEY" -H 'Content-Type: application/json' -d '{}'
curl -sS -o /dev/null -w 'human-recovery=%{http_code}\n' -X POST https://cms.luminovia.org/backend/functions/v1/human-recovery
curl -sS -o /dev/null -w 'hosted-reset=%{http_code}\n' https://cms.luminovia.org/__portal/hosted-reset

systemctl enable --now \
  luminovia-maintenance.timer \
  luminovia-publication.timer \
  luminovia-alerts.timer \
  luminovia-auth-events.timer \
  luminovia-notices.timer \
  luminovia-push.timer \
  luminovia-complete-backup.timer \
  luminovia-deployment-monitor.timer
```

### 8.4 Acceptance tests

On the isolated clone verify admin, management, lecturer, company and learner access, including rejected cross-organisation operations. Test invitations, suspension and reactivation, profile readiness, calendars, contracts, payments, document access and deletion, chat, notifications, webhook retries and login recovery. Round-trip a representative CBW JSON import and export. Verify that LMS-off assignment creates no new room, LMS-on assignment creates at most one room per job, and existing rooms survive. Compare record counts and file digests with the baseline. Use non-destructive checks on the live site.

## 9. Rollback

Before public writes, use the matching, verified checkpoint and restore the old release, configuration and service ownership as a unit. After public writes, do not overwrite new data. Fence traffic, preserve the current state and reconcile changes before any recovery. A forward retry and checkpoint restoration are alternative procedures. Choose only the path supported by the recorded updater state.

### Identify the recovery owner

1. Read the recorded update state and confirm the exact release, backup and checkpoint owner. A recent encrypted application backup does not create an updater checkpoint.
2. For `checkpointOwner=runtime-checkpoint-v2`, only the updater holding the maintenance lock may drive the [native checkpoint protocol](maintenance/README.md). Preserve the original maintenance marker, including its timestamps and permissions. Do not rewrite it or issue a standalone `--atomic-recovery --restore-checkpoint` command. The controller must stop writers, verify the exchange and confirm private health before marking recovery complete.
3. For a separately rehearsed legacy recovery, match the installed topology to its original procedure. The legacy atomic helper expects a stopped functions container by default. Its `--no-edge --all-edge-handlers-native` profile requires verified native handlers and no functions container. These flags cannot convert a controller-owned checkpoint.
4. If there is no matching recovery owner or a swap was interrupted, keep traffic closed. Preserve the checkpoint, failed state and logs. Recover on an isolated machine using section 2 before deciding how to reconcile or restore the host.

For a forward retry after public writes, only when the recorded updater state requires that recovery path, use the same verified release instead of restoring the checkpoint.

```bash
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --once \
  --retry-failed \
  --package /path/to/cms-release.tar.gz \
  --manifest /path/to/cms-release.json \
  --root /opt/luminovia-portal
```

Confirm database, authentication, file access and queue ownership before reopening. Never start previous cron owners while replacement timers are active.

## 10. Monitoring and cleanup

Inventory residuals after a successful rehearsal and again after the live transition. A residual report is not deletion approval. Keep the rollback checkpoint, server configuration, encryption material, backups, audit records, all referenced storage objects and database volumes.

```bash
/opt/luminovia-portal/source/deploy/hostinger/updates/luminovia-release-check \
  --installed-residuals --root /opt/luminovia-portal
```

Verify scheduling, log rotation, backup age, disk space, queue backlog and recovery alerts. Compare latency and error rates to the preflight measurements. Only retire old installers, disabled services or caches after the rollback window closes and a current restore has succeeded.

```bash
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --deployment-monitor --status

systemctl list-timers --all 'luminovia-*' 'apt-daily*'
```

## 11. Troubleshooting

| Evidence | Action |
| --- | --- |
| Missing native executable or guard | Stage the reviewed Linux package and verify its signatures and digest. |
| Backup older than 26 hours | Schedule a full capture, verify the exact set off-host and rehearse recovery. |
| Prefix mismatch | Halt before touching the database. Compare the installed journal with the pinned archive. |
| Missing view, wrong type or grant | Reinstall the matching projections on the clone and repeat the cutover check. |
| Socket denied | Check group membership, the mount and the closed-gate verification in section 5.2. |
| Missing route or duplicate delivery | Keep traffic fenced and identify the active gateway and queue owner. |
| Maintenance marker present | The normal updater skips work. Complete the controlled procedure before reopening. |
| First native boot fails | Preserve the logs and checkpoint. Follow section 9 according to whether public writes occurred. |

## 12. Release TODO

- [ ] Verify the exact release artifacts and a complete off-host restore within the backup window.
- [ ] Rehearse all installation steps, including socket access, projections and rollback on a clone.
- [ ] Run both browser suites, role tests, import/export and storage reconciliation on the target build.
- [ ] Confirm delivery ownership, scheduled backups, logging and the first post-cutover backup.
- [ ] Re-enable automatic updates only after proving the installed controller refreshes changed projections before API startup.

See the [deployment overview](README.md), [native database guide](finance/native-database.md) and [operator checklist](../../docs/MIGRATION.md).
