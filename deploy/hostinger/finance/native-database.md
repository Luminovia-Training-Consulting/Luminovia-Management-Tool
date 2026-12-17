# Private PostgreSQL socket on KVM 1

This optional overlay is for an existing, initialized Supabase PostgreSQL 17
installation. It adds a second Unix socket directory to the same database.
The original socket, healthcheck, image, ports and data mounts stay in place.
The Rust clients receive traversal permission on an otherwise empty directory.
They never need Docker membership, the PostgreSQL data or configuration
directories, a server password, or a copy of the self-host environment.

## Prerequisites

* Review the base Compose command and the pinned image against
  `backend/src/bin/maintenance/database_socket/server.rs`. The guard is for the default x86-64 KVM project,
  rootful Docker without user namespace mapping, port 5432, database
  `postgres` and the existing socket at `/var/run/postgresql`. It discovers
  the PostgreSQL UID from the running container. The Linux client group is
  independent of that UID and of any container group. Never add a user to
  the container's PostgreSQL group.
* The same HBA rules apply to **every** local socket. The guard requires
  `local all all scram-sha-256`, rejects any local trust, peer or password
  fallback, accepts an explicit local replication rejection and refuses
  parse errors or additional rule files. Confirm the effective HBA is
  operator-controlled and unchanged since startup. Server and application
  logins need SCRAM verifiers. Confirm database maintenance, backups,
  replication and container health still work with password authentication.
  Require `cron.use_background_workers=on` so cron jobs do not depend on
  passwordless socket authentication. If the current cluster relies on
  local trust or socket-based cron, leave the overlay off. Changing cluster
  authentication or cron mode requires separate database review.
* Use an empty, operator-created Linux system group `luminovia-db-clients`.
  Grant it only via supplementary groups in individual approved systemd
  services. Keep all normal users, the Edge runtime and Docker-facing
  services out of it. Follow the individual Rust provisioning instructions
  for each NOINHERIT login and its private password file.
* Before updating a socket-enabled host, install a separately reviewed Linux
  build of `luminovia-maintenance` (feature `finance-db`) as a regular
  root-owned file, mode 0700, at `/usr/local/libexec/luminovia-native-database`.
  Pin its independently verified lowercase SHA-256 in the private
  `selfhost.env` as `PORTAL_RUST_DB_GUARD_SHA256`. Review the overlay
  comment change against the installed file and reconcile the approved
  overlay before the update. A missing pin or changed overlay blocks updates
  with `PORTAL_RUST_DB_SOCKET=1`. Never promote a staged binary automatically.
  Use PostgreSQL 17 psql in the database container. The Rust guard reads
  selected metadata through the fixed local Docker socket and prints no
  credentials. The guard performs no grants, authentication changes or
  service activation.

## Rehearsal and controlled handover

1. Rehearse on an isolated copy. Preserve the current backup and stop
   writers and native timers under the host maintenance lock. Keep managed
   updates off until the managed update checks below are in place. Obtain a full list
   of dedicated login names, including each configured worker and timer.
   For each guard invocation supply the same space-separated names after
   the option. The following example illustrates two logins.

   ```sh
   /usr/local/libexec/luminovia-native-database --database-socket --prepare luminovia_reader luminovia_command
   ```

   Preparation requires a healthy base container. It creates a closed,
   root-owned gate at `/run/luminovia-postgres` with mode 0700 and a
   PostgreSQL-owned child `socket` with mode 2710. Only the child is
   mounted in the database container. No existing path is reused.
2. After approval, include `deploy/hostinger/finance/native-database.yml`
   after `deploy/hostinger/selfhost/compose.yml` in the same backend Compose
   project with the same private environment and project directory. Keep
   any already approved Edge overlay. Recreate only the database under
   maintenance and wait for its normal healthcheck. Compose replaces command
   arrays, so the overlay repeats the pinned base options and adds only
   `unix_socket_directories`. Inspect the rendered command and mounts
   privately. Never save the full rendered environment in logs.
3. Run the helper with `--verify` behind the closed gate. Confirm original
   health and cron operation. Only after a successful review may the
   operator change the **parent gate only** to mode 0710. Run `--check`
   again. Each failure requires keeping clients stopped and closing the
   parent to mode 0700.
4. Install `native-database.conf` separately for each approved service in
   its systemd drop-in directory. Use individual worker instances. Keep
   the timer units unchanged. Remove conflicting socket values from
   service environment files as those override unit Environment entries.
   For a configured calendar feed, set `LUMINOVIA_CALENDAR_DB_SOCKET` to
   the same host directory in its existing private environment. Verify
   the intended login, application checks and rejection of missing or
   incorrect credentials during rehearsal before enabling any service.

## Managed updates

Use only a controller with explicit socket support and Docker Compose with
`config --no-path-resolution`. Ensure the installed source includes the
approved overlay. After handover, record `PORTAL_RUST_DB_SOCKET=1` alongside
`PORTAL_RUST_RUNTIME=1` in the operator's private `selfhost.env`. Keep both
settings unchanged while managed updates are running. The socket option
defaults to 0 and works independently of the Edge overlay. Include every
dedicated login in the managed runtime inventory. The updater includes
`luminovia_maintenance` and `luminovia_publication` for their enabled timers.

The updater only runs `--check`. It never prepares, opens or repairs the
gate. It checks the helper against the operator pin and the overlay against
the release manifest and blocks automatic database configuration or image changes.
Rehearse those changes under separate operator maintenance behind a closed
gate, then repeat handover. The isolated database image probe strips the
additional socket option and mounts only copies of data and configuration.
After any failed check, stop clients and timers, close the gate and inspect
the host before resuming updates. On rollback to the base database, remove
the socket option under the same maintenance lock.

## Restart, updates and rollback

The gate lives under `/run` and disappears at reboot. Before adopting the
overlay permanently, have the operator provision the following two lines
in a root-owned tmpfiles.d configuration. Replace `POSTGRES_UID` with the
numeric owner of the verified socket directory, obtained from the reviewed
image. Ensure tmpfiles runs before Docker. The gate must return **closed**
at boot. Keep native services stopped until the operator repeats `--verify`,
opens the parent and runs `--check`. The database retains its independent
container socket while the gate is closed.

```text
d /run/luminovia-postgres 0700 root luminovia-db-clients -
d /run/luminovia-postgres/socket 2710 POSTGRES_UID luminovia-db-clients -
```

If the runtime paths are missing, restore the base configuration under
maintenance first and repeat preparation. Never rely on Docker to initialize
the host directory. Disable the tmpfiles configuration on rollback.

Stop clients and close the gate **before** any HBA, login, cron, PostgreSQL
image or command change. Closing traversal permissions does not terminate
established sessions. Recheck UID ownership, startup and SCRAM policy before
reopening access. For rollback, stop dependent services, remove their
drop-ins, close the gate, and restore the previous Compose configuration
under maintenance. Verify the original database socket, service health and
cron activity. Remove only empty, verified runtime directories after the
database releases the mount. Never unlink PostgreSQL lock files or sockets.
