# Retention handover for a single installation

The release leaves pg_cron responsible for retention. Staging these files does
not authorize deletion. Keep the timer stopped and disabled, the approval file
absent and all four schedule rows disabled during installation and rehearsal.
No Edge or self-host feature flag is required.

## Prepare offline

1. Build the reviewed `luminovia-maintenance` target with `finance-db`. Verify
   the digest and stage the root-owned executable under
   `/opt/luminovia-portal/finance/`. Stage the service and timer together.
   Use an unprivileged, dedicated system account and group named
   `luminovia-maintenance`. It needs access to a private, host-visible
   PostgreSQL socket directory. The base Compose file does not mount one
   for this service. Leave the timer off if that prerequisite is missing.
2. Provision a separate PostgreSQL login `luminovia_maintenance` with
   NOINHERIT, no memberships, no object ownership, no administrative rights
   and no direct application table grants. Use a new private password. Review
   the SQL printed by `luminovia-maintenance --emit-views` offline. The
   single-use installer requires a superuser in the pg_cron database, the
   existing deletion fence and the correct `private.installation_identity`.
   Confirm all four rows in `maintenance.schedule` are disabled after
   provisioning. Never give the process installer credentials.
3. Keep `/etc/luminovia/maintenance/` root-owned with mode 0700. Store only
   the login password in `database.password` and the settings below in
   `retention.env`. Both files should be root-owned with mode 0600. systemd
   supplies the password via LoadCredential. Substitute the actual UUID,
   database and absolute socket directory on the selected installation.

```dotenv
LUMINOVIA_MAINTENANCE=0
LUMINOVIA_INSTALLATION_ID=REPLACE_INSTALLATION_UUID
LUMINOVIA_INVOICE_DB_SOCKET=/run/REPLACE_PRIVATE_SOCKET_DIRECTORY
LUMINOVIA_INVOICE_DB_DATABASE=REPLACE_DATABASE
```

Rehearse the grants, locking, disabled state, retention windows and rollback
on a disposable copy before approving a cutover. Confirm database and host
clocks are synchronized. The UTC timer fires every five minutes. The database
clock selects eligible slots. Missed slots do not replay.

## Separately approved cutover

Deploy the guarded DB healthcheck and local supervisor before switching
ownership. Remove older bootstraps that could recreate retention schedules.
Keep pg_cron installed and preserve curriculum, job publication and every
unrelated job. Inventory all owners of active entries in `cron.job` in the
selected database. Preserve the exact old schedules and commands for rollback.
Review the following job names and any aliases invoking the same routines.

| Job | Routine in private |
| --- | --- |
| portal-administration-activity-retention | prune_administration_activity |
| portal-chat-retention | prune_chat_messages |
| portal-login-attempt-retention | prune_login_attempt_budget |
| portal-company-course-webhook-retention | prune_company_course_webhook_deliveries |

After independent approval, use a single administrator transaction with
`pg_advisory_xact_lock(hashtextextended('luminovia:retention-cutover',0))`.
Unschedule only the reviewed retention job IDs, verify `maintenance.legacy`
is empty and change all four schedule rows to enabled together. Roll back
on any discrepancy. The service login cannot switch these rows. Once
committed, wait for all in-flight legacy executions to exit and verify no
matching cron job has returned. A mixed state or overlapping job blocks
bootstrap. Active legacy jobs also block the native worker.

Only after that handover, supply `LUMINOVIA_MAINTENANCE=retention-v1`,
create the root-owned `retention-v1.approved` marker beside the environment
file and authorize the timer. Check the first five-minute and quarter-hour
boundaries against `maintenance.schedule.last_slot` and the service journal.
An unavailable job needs investigation. The service never retries a failed
tick automatically.

## Return to pg_cron

Stop and disable the timer. Remove the approval marker, restore the environment
switch to 0 and wait for active service transactions to finish. Under the
same advisory lock, disable all four schedule rows together and restore the
reviewed pg_cron schedules once. Confirm exactly one active job per routine,
its owner and the expected database and socket. The guarded bootstraps resume
legacy scheduling when every row is disabled. Preserve the cursor history.

## Web Push key administration on the internal installation

Use the one-shot Rust operator for initial setup, enablement and public key
rotation. It replaces the former `configure_web_push` service RPC. It does
not run on the maintenance timer. Neither the delivery worker nor a browser
receives this login.

1. Provision a separate `luminovia_push_operator` PostgreSQL login with
   NOINHERIT, no memberships, no administrative rights and no application
   table grants. Restrict its use to the local Unix socket. Keep its password
   file outside the release, accessible only to the local operator.
2. Review the output of `luminovia-maintenance --emit-push-views` and install
   it once with the existing privileged provisioning procedure. It creates
   the isolated `portal_push` schema. The views expose the public key,
   enablement, device IDs, activation and consent versions. They exclude
   device endpoints, encryption keys, message bodies and private VAPID keys.
   Refresh the matching Rust reader/writer and mail projections first.
3. Set `LUMINOVIA_INSTALLATION_ID`, `LUMINOVIA_INVOICE_DB_SOCKET`,
   `LUMINOVIA_INVOICE_DB_DATABASE` and the absolute path
   `LUMINOVIA_PUSH_OPERATOR_DB_PASSWORD_FILE`. Verify that the delivery
   worker has the corresponding key pair. Drain delivery and pause device
   registrations by legacy writers for a rotation. Native registrations
   and rotations share a transactional lock.
4. Send one JSON object on standard input to
   `luminovia-maintenance --configure-web-push`. Replace the placeholder
   below with the actual base64url uncompressed P-256 **public** key.

```json
{
  "expected_public_key": "unconfigured",
  "expected_enabled": false,
  "p_public_key": "<public VAPID key>",
  "p_enabled": true
}
```

Use `unconfigured` only for an empty initial configuration. Subsequently
supply the currently installed public key and enabled state as the expected
values. A different key deactivates every active device and advances consent
versions in the same transaction. Users must opt in on their devices again.
Changing only the enabled state preserves device consent. Repeating an
already applied request reports zero deactivations. A conflicting prior
state aborts the transaction. Only restart delivery with a matching key pair.
