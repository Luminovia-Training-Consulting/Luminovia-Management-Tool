# Managed KVM 1 native-only preflight

Use the [Rust migration guide](../../../deploy/hostinger/MIGRATION_RUST_ONLY.md) for a Schema 5 cutover. The compatibility checks below for legacy Edge services and JavaScript workers apply only to profiles that retain those components. Keep them out of the native deployment. Complete the [projection installation](projection-releases.md) before API startup.

The updater checks an existing installation. It never switches traffic, provisions credentials, grants access or enables workers to satisfy these checks. Prepare and verify the host and current release under a separately approved cutover before enabling this profile. A site-only update also checks the running containers. Recovery can start with services stopped and must pass the post-start checks before the maintenance fence opens.

The switch lives in `private/web.env`. An absent `PORTAL_RUST_NATIVE_ONLY` or value `0` keeps compatibility mode, including packages without native executables. Use literal `0` or `1`. A conflicting ambient switch or conflicting copy in `private/selfhost.env` is refused. In strict mode keep all configuration files root-owned, regular, without group or public write permission and with simple, unique assignments. Changes during an update stop activation. Never put passwords, service keys or credential contents in the update plan.

## Required when the web switch is 1

Provision the [dedicated xAPI login](../../../deploy/hostinger/finance/README.md#optional-native-xapi-statement-export) first. It must be distinct from the application reader, chat, command and deletion logins. The explicit key view is operator-managed. The normal projection refresh leaves its grants untouched. Upgrade the controller together with the API before enabling strict routing. A missing key or a failed identity query cannot be retried via PostgREST by the Rust handler.

* In `web.env` set every routing flag with prefix `PORTAL_RUST_` to 1. The names are `FINANCE`, `PRICING`, `CHAT`, `XAPI`, `MAIL`, `DELETION`, `PLANS` and `CALENDAR`. Keep the editor and exchange version headers in the gateway. The editor uses the command login.
* In `selfhost.env` enable `PORTAL_RUST_RUNTIME`, `PORTAL_RUST_EDGE_USERS` and `PORTAL_RUST_FINANCE` for direct document requests. Enable all six Edge switches named `PORTAL_RUST_<FAMILY>_WORKER` for entry, files, identity, integration, launch and platform. The nested socket and key mounts must be available to Edge read-only. Keep mail and webhook credentials outside those mounts.
* Provide separate `PORTAL_RUST_<FAMILY>_LOGIN` values for reader, command, chat, calendar, deletion and each enabled worker except platform. Platform uses reader and command. Set `PORTAL_RUST_MAIL_WRITER_LOGIN` to the command login. Mail and webhook workers remain separate opt-ins. Enable their isolated services first, and configure the native relay overlay and mail group for mail. Timers retain their own approvals.
* Use the exact HTTPS origin derived from `PORTAL_DOMAIN`, the matching `/backend` public URL and one publishable key throughout the installation. The direct application database is `postgres` on port 5432. The updater accepts a separately provisioned absolute private socket directory. The managed database overlay additionally requires `PORTAL_RUST_DB_SOCKET=1`, the reviewed guard and `/run/luminovia-postgres/socket`.
* In `/etc/luminovia/finance.env` provide `LUMINOVIA_FINANCE_SUPABASE_URL`, `LUMINOVIA_FINANCE_PUBLISHABLE_KEY` and `LUMINOVIA_DASHBOARD_SQLX=1`. Use matching `LUMINOVIA_<FAMILY>_DB_LOGIN` and absolute `_DB_PASSWORD_FILE` settings for invoice (reader), command, chat, calendar and deletion. Set `_DB_SOCKET` and `_DB_DATABASE` for invoice and calendar. The unit binds to `127.0.0.1:18765`. Remove both calendar HTTP adapter variables, even empty ones, and all service-role keys from Rust services.
* Each enabled worker's `/etc/luminovia/workers/<family>.env` must specify the same lowercase `LUMINOVIA_INSTALLATION_ID` UUID, invoice socket and database. Set `LUMINOVIA_WORKER_DB_LOGIN` and `LUMINOVIA_WORKER_DB_PASSWORD_FILE` for dedicated workers, invoice credentials additionally for mail and invoice plus command credentials for platform. Keep the systemd worker identity and per-unit IPC credential path from the template.

The updater checks the current and staged Compose models, effective container switches, active Rust process configuration and selected release binaries. The optional account bridge checks that its HMAC copies match and differ from the Edge key. It never prints them. Review the [projection release gates](projection-releases.md) before a binary upgrade. Runtime authentication and the normal application health checks remain necessary. The strict profile covers the browser gateway and the listed native Edge paths. Other internal clients and separately approved workers need independent review. This profile authorizes no RPC or trigger retirement.

## Read the installed profile

Use a trusted local build of the Rust release checker on the Linux host.
Set `CMS_ROOT` to the absolute physical installation directory containing
`private/updates` and `www`. Run as the owner of the update state.

```sh
luminovia-release-check --installed-profile --root "${CMS_ROOT:?}"
```

The probe holds the updater lock in shared mode and checks the active site
link against the recorded commit. It prints the commit and three recorded
handoff flags for Functions, mail relay and Compose. An absent marker means
the updater has no handoff record. A null inventory means legacy file counts
are unknown. A non-null inventory counts Edge inputs and legacy delivery
workers and reports whether the Python relay was packaged. A handoff marker
that conflicts with these files fails with `installation_profile_mismatch`.

To compare the recorded release with actual legacy files under `source`,
run the read-only residual check under the same account.

```sh
luminovia-release-check --installed-residuals --root "${CMS_ROOT:?}"
```

The report groups known paths by feature. It includes old Edge adapters,
delivery workers, relay inputs and PDF assets. A path shared by a historical
list and a feature counts once under that feature. The checker holds the
shared updater lock, rejects symlinks and hard-linked files and reads only
metadata from the source tree. No names or hashes from the journal appear
in the result.

* Compare `recordedPresent` with `recordedMissing` to identify incomplete installations.
* `deferredPresent` counts files kept for a later review. `deferredAbsent` counts
  deferred entries already absent. `unknownDeferred` counts journal entries
  outside the catalogue. The checker never opens those paths.
* `unrecordedPresent` counts additional files at known paths. Without a runtime
  inventory, these appear under `inventoryUnknownPresent` instead.

Presence alone cannot establish that a service is active or that a file
is safe to delete. The check neither changes source files nor starts workers.

For releases with notices under `deploy/hostinger/licenses/DejaVu/`,
the Rust package builder, activation planner and profile probe use the same
backend path rules. They require the Supabase initialization mounts and
maintenance inventory, and reject unexpected SQL, Edge, JavaScript and
TypeScript runtime inputs. The builder pins the SQL bytes. The activation
planner checks the incoming path set, leaving the previous inventory usable
for retirement. The profile probe reads recorded paths only. Older layouts
remain subject to their existing handoff checks.

This describes the last recorded installation. Check running services and
the [database routine inventory](rpc-retirement.md) separately before
retiring any compatibility code. Keep private state files on the host.

## Transitional storage-only releases

For packages that retain Edge ingress, the Rust release planner checks the
collected non-browser paths, including generated delivery artifacts. It
requires the reviewed Edge runtime, active adapters, lockfiles, PDF assets
and distribution notices. Historical modules may already be absent. The
updater's historical list must agree with the Rust catalogue before the
builder can omit any of those modules.

With native delivery enabled, the planner rejects legacy delivery workers
and their unit files. With legacy delivery enabled, it requires the complete
worker set. Both profiles still include the relay until its separate handoff.
These checks do not authorize any removal on an installed host.

All storage-only builds verify the seven mounted initialization files and
the database inventory query against the same digests. The unused empty
development seed is excluded. No migration replay is required.

## Schema 5 Compose

Before enabling `PORTAL_RUST_NATIVE_COMPOSE=1` in the release workflow, install
the schema-5-aware controller and complete the native Function and relay
handoffs described in the [release instructions](../../../deploy/hostinger/finance/README.md).
Keep all schema 4 build flags enabled. Confirm `PORTAL_RUST_STORAGE_ONLY=1`
in `private/selfhost.env` and provision the
[Rust maintenance timers](../../../deploy/hostinger/finance/luminovia-maintenance.md).
The database health check requires that flag and no longer bootstraps
the legacy SQL scheduler. The generated Compose omits the Edge service.
After successful activation, the controller records `native-compose-v1`
and requires schema 5 on future updates.

## Application clocks and random IDs

Synchronize the API host, worker hosts and Supabase host to a common UTC
time source. Check host synchronization and clock drift before enabling
traffic. The Rust services use the host clock for login windows, invitation
expiry, course readiness, reminder scans and delivery leases. Database
guards independently enforce expiry on sensitive reads and writes. Clock
drift can cause early retries or denied access. A timezone setting alone
does not synchronize a clock.

The API and workers need OS randomness for UUIDv4 request IDs. A failure
to obtain random bytes aborts the operation. Preserve caller-provided
idempotency keys when retrying a request.

## Disable legacy business transports

Use `PORTAL_RUST_STORAGE_ONLY=1` in **both** web.env and selfhost.env only
after the native-only gateway, all native Edge workers, the isolated removal
service with its separate Auth issuer, the mail relay and the webhook worker
have been provisioned, reviewed and activated. Keep `PORTAL_RUST_NATIVE_ONLY=1`
and the other switches above. The updater compares flags on disk, in rendered
Compose and in running services. It never turns the profile on automatically.

Refresh the command projections and the API together, including
`save_own_expertise`. Update all active clients first. In this mode only
GET and HEAD reach PostgREST tables from the browser. The gateway rejects
unhandled writes. A strict Edge isolate refuses incomplete switches before
starting. Calendar subscriptions terminate in the Rust service. The internal
calendar Edge endpoint no longer processes subscription tokens.

Pass `PORTAL_RUST_STORAGE_ONLY=1` to separately managed push, notification
mail, xAPI and webhook dispatchers as well. Set their respective native
transports first and remove all superseded notification, push and webhook
service credentials. Keep the xAPI operator login and destination
credentials separate. The updater cannot assert the environment of
independently managed consumers.

This switch selects transports. It does not remove database routines, change
row policies, revoke other database clients, disable scheduled jobs, or prove
that every integration has migrated. Reconcile the live catalogue and all
consumers before any retirement.

### Scheduler ownership in storage-only mode

Before enabling storage-only mode, provision and approve the four native
timer families on the installed release. Enable `PORTAL_RUST_MAINTENANCE=1`,
`PORTAL_RUST_PUBLICATION=1`, `PORTAL_RUST_ALERTS=1` and
`PORTAL_RUST_AUTH_EVENTS=1` with their individual handoffs. Refresh older
publication views while their timers are disabled. Recreate the database
container with the paired storage-only setting and its existing volume.
Its readiness probe now checks connectivity only, so it cannot reinstall
retired jobs. The local legacy CLI launcher refuses this mode.

The updater passes a consistent read-only snapshot of schedule identifiers,
activation states, auth audit trigger status and publication columns to
`luminovia-maintenance --verify-schedule-owners` before each update and
before restarting timers. Missing, stale or concurrent ownership stops the
update. Correct the affected handoff under operator supervision.

### Fixed storage baseline

Use a verified build with `PORTAL_RUST_PACKAGE=1` and
`CMS_INSTALLED_BASELINE=d9d0bed6` before enabling storage-only operation.
The installed updater must already understand the storage-only contract.
Set repository variable `PORTAL_RUST_STORAGE_ONLY=1` to enforce the same
requirement when packaging on GitHub. Existing deployments default to 0.
The manifest must include the exact installed prefix and zero migration
files. The updater rejects ordinary SQL additions, reviewed SQL plans and
packages intended for a fresh installation.

The approved candidate's isolated `luminovia-maintenance` executable reads
one history record at a time over stdin. It verifies the 784 version and
source fingerprints ending at 20261213161000. No statements are executed
from that history. Missing versions, duplicate versions, changed sources
or extra versions prevent promotion. Existing access projections, database
policies and data must be preserved. The history hash identifies an
installation baseline and does not prove the absence of database functions.

The CLI launchers and hosted reset endpoint also refuse storage-only mode.
This prevents a reset or local preview from replaying the historical
bootstrap on an installation that already uses native workers.

### Profile ownership for internal KVM installations

Finish the [reserved identity handoff](profile-handoff.md) and enable
`PORTAL_RUST_RESERVED_PROFILES=1` before enabling storage-only mode.
Keep signup closed. The v2 ownership protocol verifies the absence of the
old signup trigger and function. It checks the password setup trigger,
its pinned definition and the profile creation privileges of the configured
identity worker. The probe uses a read-only serializable transaction and
switches to that worker's own login to read its effective scope. It does
not create test users or access password values. A conflicting writer,
missing permission or stale installation identity prevents activation.
The updater cannot enable a handoff on its own.

### Gateway coverage

Storage-only promotion uses the verified candidate maintenance executable
to read the staged Caddyfile over stdin. The HTTP router, verifier and RPC
retirement catalogue share the same Rust path registry. The verifier checks
the request method, feature switches, dedicated command headers and socket
target of each managed matcher. It requires every path exactly once within
its intended group. Public startup reads and the mail failure GET endpoint
have explicit additional method mappings. The verifier also pins the managed backend
route from the initial profile and maintenance checks through the socket
proxies and final Supabase proxy. It rejects interleaved handlers, missing
header filters or misplaced denial rules. In storage-only mode unmatched
RPCs return 404 and direct table mutations return 405 before the proxy.
Existing Caddy configuration checks still apply to the rest of the file.

When adding an endpoint, declare its transaction mode in the Rust request
module. From the repository root on Unix, regenerate all three managed
files in a single Cargo invocation.

```sh
(cd backend && cargo run --locked --features finance-db,calendar-api,revamp-tools --bin luminovia-maintenance -- --sync-storage-routes)
```

The development command renders the Caddyfile, native API reference and
native Envoy cluster configuration before replacing any file. It checks the
source files for concurrent edits and skips unchanged outputs. Each changed
file is replaced by a rename in its own directory. Review the full diff and
commit the generated files with the handler. Generation requires no database
connection and leaves host switches unchanged. The packaged service omits
the development command. Its read-only `--render-storage-routes` mode still
accepts a Caddyfile on stdin and prints a validated candidate.

Both route generation and storage-only packaging check the GET, PUT,
PATCH and DELETE aliases from the Edge HTTP facade against the native
POST matchers. A missing mapping stops generation before file replacement
and packaging before a release archive is created. The isolated Rust package tool and the host verifier parse the same
gateway blocks, including switch expressions, proxy headers and the final
storage boundary. A route restricted to a versioned editor or import does
not satisfy an unversioned portal alias. The host also compares every
handler group against the compiled API inventory.

Special-purpose endpoint groups also require a corresponding change to the fixed route inventory. No
unregistered path is forwarded to PostgreSQL to compensate for a mismatch.


### Native package evidence

The isolated Rust build tool selects Cargo feature groups and service files
with `release-targets`. Each selected service file must be a regular Git blob
from the release commit. The builder keeps the verified bytes through staging.
The standalone profile omits the transitional Compose and mail overlays.
The Rust planner embeds the relay, health, gateway and mail templates from
the same backend sources as the installed verifier. It also checks the
embedded PDF font and licence digests before emitting distribution notices.
It builds the release checker separately from the services. After compilation,
`release-artifacts` validates the executable headers and writes the file inventory
and `build.json` metadata using the same ownership declarations as `release-runtime`.
The packager checks the planner digest before reuse and matches every staged file
against its size and SHA-256 digest. It never starts a candidate service.

The packager supplies a required `switches` object to the isolated Rust
`release-runtime` command for every native package. It contains only the
allowlisted boolean settings, with the `PORTAL_RUST_` prefix removed.
Rust checks the selected profile against storage, delivery, Edge and Compose
settings. It validates prerequisites for full LTI, documents, branding,
invites, account creation and deletions before producing the runtime plan.
A mismatch stops packaging. This check does not change host configuration
or establish which routes are running.

For Edge-free release schemas 4 and 5, the isolated Rust build tool runs
`release-runtime` against the reviewed Compose fragments, web service and
PostgreSQL image evidence. It derives the service inventory from the rendered
Compose file. Schema 4 keeps the functions image for the transition. Schema 5
requires that image to be absent. Both use the native mail relay.

The tool verifies the installed prefix and the exact inventory digest if a
candidate proof is supplied. A failed candidate proof blocks packaging even
when manual approval exists. The packager compares the reviewed input bytes
with those entering the archive. This step uses no database connection and
does not run SQL. The installed controller still checks its own ledger and
requires a live-data preflight for an image candidate.
