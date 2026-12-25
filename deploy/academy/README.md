# Dedicated Academy installation

This is the isolated setup for a customer-operated academy and for a dedicated managed academy. Use the exact reviewed source revision for the backend and browser. The private runtime and the public browser package have separate inputs. The provisioning machine needs the latest stable Rust toolchain, Node from `.node-version` with npm for Nuxt 4 SPA builds, repository dependencies, and Docker Compose 2.24.4+ with support for the `!reset` and `!override` tags.

## Review a private customer academy draft

Install the matching `luminovia-academy` binary and operator scripts from the same revision. The offline Rust operator computes draft targets and licence selection, checks registry conflicts and evaluates handover readiness. The CLI continues to hold the registry lock during writes and keeps private signing keys out of the decision payload. An older binary that does not understand these actions rejects the request. Upgrade the operator before retrying.

In the internal portal, an active administrator or owner can open **Administration → White Label** and turn on **Open White Label setup**. Select the company and provide the email of its active company account, the academy brand, target, and licence terms. Choose **Save settings** to store the configuration in the portal. The server checks the account and company membership on every save. The selected email is the initial administrator identity for the separate customer academy. The installation operator provisions that approved address as a separate Auth identity. The internal portal makes no role changes.

An authorised operator can read the saved revision through the internal `academy_customer_setup` RPC with `p_organisation_id` alone. Pipe that authenticated JSON response directly into the review command to avoid writing an input file. Keep the transport and output private. Repeat the read for approval. A new revision requires reviewing its own approval digest.

```sh
read_settings() {
  jq -nc --arg id "$organisation_id" '{p_organisation_id: $id}' |
    curl --fail --silent --show-error --config "$operator_api_config" \
      --json @- "$internal_api/rest/v1/rpc/academy_customer_setup"
}
read_settings | luminovia-ops --academy-customer-draft preview "$private_registry" -
read_settings | luminovia-ops --academy-customer-draft approve "$private_registry" - "$exact_approval"
```

Use the trusted internal API origin and an operator-private curl configuration (mode 0600) that supplies the current operator bearer token and public API key. See the [Platform API reference](../../docs/API_REFERENCE.md). The response contains only the selected company's settings. Initial provisioning still uses the reviewed, signed handoff.

Alternatively, use the [fictional draft form](customer-draft.example.json) as a template in a private local directory outside the repository and outside configured runtimes. Use Linux `flock` and a filesystem with exclusive locks and atomic rename. Create the registry directory with mode 0700 and store the edited input with mode 0600. Generate a fresh version-4 UUID for `request_id` on each onboarding request.

Use `purpose: customer` for an actual customer and `purpose: rehearsal` for fictional testing. Record the agreed academy brand and asset-review reference, initial administrator, domain status, edition, locale and time zone, SMTP mode, backup retention, data region, support agreement and licence selection. Use the same `host_reference` for every draft targeting the same host so an overlapping runtime path is caught. Domain verification is recorded from the operator's review.

```sh
luminovia-ops --academy-customer-draft preview "$private_registry" "$private_draft"
luminovia-ops --academy-customer-draft approve "$private_registry" "$private_draft" "$exact_approval"
```

Compare the preview and original private draft before setting `exact_approval` to the complete `APPROVE …` text returned by the preview. Any change to the approved details requires a fresh review. Keep `approved-drafts.json` private. It records names, contact addresses and approval times. An exact retry returns the original installation ID and receipt.

Use the [signed runtime handoff](#signed-runtime-handoff) to pass the approved installation and target to the customer operator. The operator confirms the local path and generates the private configuration on their own machine. Use the approved exact release, limits and customer agreement in the separate licence issuer and staging steps. White Label setup records the LMS package independently of hosting. Choose Standard LMS or Premium LMS in the setup or supply `licence.lms_package` in the private draft. An omitted field keeps the legacy Premium default. Runtime creation, licence issuance and publication each require their own operator action.

## Issue or renew a customer licence

Copy the [fictional version 2 licence request](customer-licence.example.json) to an operator-private file with mode 0600. Use the approved draft's `request_id` and generate a new version-4 `action_id`. Fill in the actual agreement reference, UTC dates, exact source revision and signed quotas. Review the original private file alongside the preview. The receipt binds the change to the already approved installation and edition.

```sh
luminovia-ops --academy-customer-draft preview-licence "$private_registry" "$licence_request"
luminovia-ops --academy-customer-draft issue-licence "$private_registry" \
  "$licence_request" "$exact_issuance_approval" "$private_issuer_key"
luminovia-ops --academy-customer-draft licence-history "$private_registry" "$draft_request_id"
luminovia-ops --academy-customer-draft export-licence "$private_registry" "$licence_action_id"
```

Use the full `ISSUE …` text from the preview and the trusted Ed25519 issuer key in a private file. The export writes `licence-<action_id>.signed` with mode 0600 in the registry directory. Share only this file, through the agreed fulfilment channel. Keep the registry and the signing key private. The registry records the reviewed terms, the exact signed envelope and the timestamp for every action. Retrying the same action returns its original receipt. Concurrent requests from the same previous licence can record only one successor.

- Use `initial-licensed` with `preceding_licence_sha256: null` and the release and limits from the approved draft. If the draft records a package, the request must match it. For Standard LMS, set `lms_package: "standard"` in a version 2 request. Premium LMS uses `"premium"` or the legacy default.
- Use `renew` to issue the next licensed term. Set `preceding_licence_sha256` to the latest recorded envelope digest from `licence-history`. The successor must have a later issue timestamp and expiry. Enter any revised quotas in the new request and choose the release the operator will actually install. Apply the replacement once its validity starts.
- Use `adopt-licensed` to record an already issued licence as the first ledger entry. Use the exact signed terms and set `existing_licence_sha256` to the SHA-256 of the envelope text without its final newline. Pass its private file path as the last argument to `issue-licence`. The command verifies the trusted signature and installation binding before recording the original envelope.

Commercial approval and payment take place in the agreed vendor workflow. The request format records the reviewed action. The signed licence still uses the v1 module, validity and quota format, and operators can retrieve existing signed receipts from the registry. The installation operator applies the licence separately.

## Prepare the runtime and signed browser

Choose an installation UUID, an edition, a customer-controlled HTTPS domain, a bind address and a new directory outside the checkout. Use `127.0.0.1` for local staging. The included public ingress uses Caddy ACME and ports 80 and 443 on an explicitly chosen host address. A separate reverse proxy may terminate TLS using its own reviewed configuration.

```sh
cargo run --quiet --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-ops -- \
  --academy-runtime-config "$runtime_root" "$installation_id" \
  customer-self-hosted "$portal_origin" "$bind_address"
```

The command creates a private directory with empty `data`, `backups` and `browser` paths, an `installation.json` containing the public installation identity, and three separate environment files. Only `runtime.env.public.env` goes to the browser build. Keep `runtime.env` and `runtime.env.notification.env` private. The API uses the same HTTPS host under `/backend`. Every instance receives independent credentials, Compose and storage namespaces.

For browser builds, package checks and signed releases, set
`PORTAL_ACADEMY_OPERATOR_BIN` to the absolute path of the matching
`luminovia-academy` executable. The operator must support the
`browser-manifest` and `browser-release` registry actions and the
`--browser-pack`, `--browser-index`, `--browser-sbom` and `--browser-clients`
commands. The client command receives the OpenAPI contract and returns the
matching `api/client.ts` and `api/client.py` bytes. Archive verification
checks those bytes against the generated contract assets. Existing packages
may omit both clients; if either is present, both must be present and match.
Storage-only
installations require this pin. A source checkout in compatibility mode
can build the locked operator offline with the Rust toolchain and a
populated Cargo cache. Install the operator and scripts from the same
revision together. The archive commands receive the brand and locally generated reference
API and workflow documents in a bounded header before the payload.
Only signed release verification can admit reviewed nonempty historical
catalogues. Plain package verification and signing can read the original
empty 1.1.0 catalogue. New builds always require the current contract. Mixed versions reject the input
before publication. The parent Nuxt 4 SPA build (`ssr: false`, Vite bundler) passes its verified operator
path to Vite, which uses that operator for client generation; Vite does not
discover or substitute a different binary. Production runs zero Node.js and zero Deno; only static Nuxt output and compiled Rust binaries are shipped. The native `--browser-inventory`
command receives one bounded JSON request on stdin with paths to the private
Vite module trace, browser output directory, locked `node_modules` tree and
staged `package-lock.json`, together with the source revision and edition.
Keep the trace, browser output and staged lock in the private temporary build
directory. The operator reads installed packages from the source checkout.
Only the generated SBOM and notices enter the archive as inventory evidence.
Rust sorts dependency and shipped-file paths deterministically. Earlier
TypeScript inventory generation used English locale collation for dependency
names and JavaScript's default sort for file names, so rebuilt SBOM and notice
bytes may change and the resulting package must be signed again. The Vite
trace and staging inputs remain private to the build machine.

Build and sign the matching brand and edition using `luminovia-ops --academy-browser-package`. Obtain the signed licence, detached browser signature and two trusted public keys through the agreed delivery channels. Keep both signing keys with their respective issuers. Store the exact source commit in the independently reviewed target JSON.

After setup, a confirmed local administrator opens **Academy administration → Public links** to set the academy's support, privacy policy, legal notice and terms URLs. Use publicly intended HTTPS addresses. Blank fields hide the corresponding links. These settings appear before sign-in and in the academy footer. Editing requires an active licence.

In **Academy administration → Academy logo**, a confirmed administrator can preview and publish an RGB or RGBA PNG up to 512 pixels per edge and 256 KiB. The application displays it after validating the uploaded PNG. **Use package logo** restores the original logo after confirmation. The current image is included in the database backup. The signed application icons remain part of the browser package.

The target JSON copies `version`, `installation_id`, `edition`, `portal_origin`, `api_base_url`, `compose_project`, `backend_network`, `data_directory` and `backup_directory` from `installation.json`. Add the remaining site selections. The following example shows those additional fields for an isolated rehearsal.

```json
{
  "release_commit": "0123456789abcdef0123456789abcdef01234567",
  "backup_retention_days": 30,
  "data_region": "local",
  "time_zone": "Europe/Berlin",
  "tls": "acme",
  "smtp": {
    "mode": "capture",
    "sender_email": "training@academy.example.invalid",
    "sender_name": "Example Academy"
  }
}
```

Run the offline plan to review the approved target. On the intended host, repeat the same signed plan with `--check-host "$runtime_root"` before publishing the browser package or starting any private services. The host report exits with status 1 for any blocked check and never starts services, pulls images, writes stages, or prints credentials.

The host check requires the reviewed checkout, a Linux distribution, a matching 64-bit Docker architecture, a local rootful Unix-socket Docker daemon, and quiet Compose validation of the dedicated profiles. The host preflight (`luminovia-maintenance --academy-host`) currently checks for `flock` and `age`. Allow at least two CPU cores and 3.5 GiB usable RAM. Reserve 2 GiB for the runtime, 6 GiB for Docker, the signed Storage quota for data, and the same quota plus 2 GiB for one backup. Free bytes on a shared filesystem are counted once. The report checks that the IPv4 ingress address is local and TCP ports 80 and 443 are free on it for the supplied Caddy profile. The checks describe current host conditions; additional retained backups, workload and the actual network path need target validation.

```sh
cargo run --quiet --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-ops -- \
  --academy-staging-plan "$target_json" \
  "$runtime_root/runtime.env.public.env" "$package_directory" "$release_signature" \
  "$signed_licence" "$licence_public_key" "$release_public_key" \
  --check-host "$runtime_root"

luminovia-ops --academy-install-browser "$runtime_root" "$target_json" \
  "$package_directory" "$release_signature" "$signed_licence" \
  "$licence_public_key" "$release_public_key"
```

The second command checks the active licence, the archive, both trust roots, the exact backend address and the gateway key. It publishes the verified files and the signed API allowance into the empty browser directory in one operation. It refuses a populated directory and leaves any prior installation in place. Run it before starting ingress, so the bind mount sees the published directory. The receipt's `customer_ready` remains false until the operational acceptance steps are complete.

## Prepare the private backend

Use the generated environment with the base self-hosted services and the dedicated override. Keep the project identity and reviewed environment fixed across upgrades. Compose gives exported shell variables precedence over `--env-file`. Run the installation commands from a clean shell without conflicting exported values or an inherited remote Docker target. Compose's quiet validation avoids printing resolved secrets.

```sh
academy_compose() {
  env -i PATH="$PATH" docker compose \
    --env-file "$runtime_root/runtime.env" \
    -f deploy/hostinger/selfhost/compose.yml \
    -f deploy/academy/compose.override.yml "$@"
}
academy_compose config --quiet
academy_compose up -d --wait
```

The default profile starts the private backend with its own database, Auth, PostgREST, Realtime, Storage, and Caddy `api-gw` gateway. Legacy Edge runtime and Python mail services have been removed from the base Compose file; layer `compose.native-mail.yml` and `compose.native-functions.yml` on provisioned native hosts to run the Rust `luminovia-worker` and `luminovia-api` services. Academy validates bounded file types and formats before private publication. The services expose no host ports.

On an isolated test instance, add the capture override to route Auth invitation and recovery mail to the private Mailpit mailbox.

```sh
academy_compose -f deploy/academy/mail-capture.override.yml \
  --profile mail-capture up -d --wait
```

The mail relay, invitation routes and notification delivery each have separate activation controls. After the confirmed local administrator can sign in, open Administration → Email transport. Store the chosen provider and sender there and run a connection check. The setup panel shows whether the private relay is configured and the runtime allows invitations. The connection check verifies TLS and credentials without sending a message. The relay uses the stored sender for both Auth invitation and recovery mail. Enable `PORTAL_INVITES_ENABLED=true` in the private runtime environment and recreate `academy-api` (via `compose.native-functions.yml`) only when the operator has approved invitation delivery. Activating invitations and activating separate scheduled notifications are independent controls.

### Optional course notification email

The academy can email a generic alert for a new enrolment, course chat message, published material or the recipient's attendance update. The learner or staff member opts in under **My settings → Email notifications** and can set daily quiet hours. The notice links to the academy's own inbox. Course titles, messages, documents and attendance details remain in the academy.

After configuring the provider in **Academy administration → Email transport**, set `ACADEMY_NOTIFICATION_MAIL_ENABLED=true` in the private `runtime.env` and start the dedicated profile.

```sh
academy_compose --profile notification-mail up -d notification-mail
```

This worker uses only the local gateway and authenticated private SMTP relay. It claims finite batches, checks the current recipient and course before sending, and confirms each notification's one-time lease again before the upstream SMTP envelope. The queue binds each notice to the exact current signed release. Delivery pauses while the licensed course profile is unavailable. A replaced release's old entries cannot be sent. An uncertain provider acknowledgement is retained for inspection and does not trigger an automatic resend.

Set the option back to `false` and stop `notification-mail` to deactivate the worker. Include this profile when stopping the entire project for recovery.

### Native mail and native functions on a dedicated Academy host

Use Compose 2.24.4 or newer for the `!override` maps and lists. First provision a dedicated Rust mail worker for this Academy database. Give it a unique IPC key and a private runtime directory. Never share the CMS worker, keys or socket with a tenant. Keep the existing setup until these prerequisites are in place.

Set the following in the private `runtime.env` for the native mail profile (`deploy/academy/compose.native-mail.yml`).

- `ACADEMY_MAIL_BINARY_DIR` is the absolute path to the trusted directory containing the verified Linux `luminovia-worker` executable (invoked with `--mail-relay`, `--mail-relay-health`, and `--notices`).
- `ACADEMY_MAIL_WORKER_UID` and `ACADEMY_MAIL_WORKER_GID` are the numeric non-root UID and socket group of the dedicated host worker. Set `ACADEMY_MAIL_SOCKET_DIR` to its absolute runtime directory (0750) containing `mail.sock` (0660). Ensure both containers can traverse the directory through that group.
- `ACADEMY_MAIL_CREDENTIAL_DIR` is an absolute private directory outside the checkout, web root and data volumes. Provide regular single-link files owned by container UID 10001, mode 0600. Set `ipc.key` to the worker's 64 hexadecimal characters and `smtp-password` to the exact relay password from `MAIL_RELAY_PASSWORD`. Recreate both services when rotating files.

The installer, browser installer, host preflight and health check select the native mail overlay automatically when all five settings are present in `runtime.env`. Partial profiles are rejected. The overlay provisions `mail-relay` with `network_mode: service:auth` (sharing Auth's network namespace with no extra `networks` attachment) and `notification-mail` on the private `backend` network behind `profiles: ["notification-mail"]`, both hardened (`read_only: true`, `cap_drop: ["ALL"]`, `no-new-privileges:true`, resource limits, and JSON log rotation). The health check verifies the image, executable, user and exact read-only bind mounts (3 on `mail-relay`, 4 on `notification-mail`). A relay sharing the Auth network namespace must point to the Auth container in this project. Signed schema 5 reserves notification delivery for the host worker and rejects a separate `notification-mail` container.

For native Rust HTTP functions (`deploy/academy/compose.native-functions.yml`), apply the overlay **after** `compose.override.yml` (and `compose.native-mail.yml` when native mail is active). It runs `academy-api` (never named `functions` in the native profile) using `/app/luminovia-api` inside `api-ingress`'s network namespace (`network_mode: "service:api-ingress"`, loopback-only `LUMINOVIA_API_BIND=127.0.0.1:18765`) and mounts read-only Unix socket directories for the least-privilege `luminovia-worker` HTTP families into `api-ingress` (`/run/luminovia-edge` and `/run/luminovia-invite-http`). Service-role keys never enter `api-ingress` or `academy-api`. Supply:

- `ACADEMY_FUNCTIONS_ENV_FILE`: private environment file for `academy-api`.
- `ACADEMY_FUNCTIONS_BINARY_DIR`: absolute directory containing the verified Linux `luminovia-api` binary.
- `ACADEMY_FUNCTIONS_CREDENTIAL_DIR`: private directory containing `control.token` (mode 0600, UID 10001).
- `ACADEMY_EDGE_SOCKET_DIR` and `ACADEMY_INVITE_SOCKET_DIR`: dedicated host worker socket directories containing only each worker's `http.sock`.

For manual operations, append `-f deploy/academy/compose.native-mail.yml` (and `-f deploy/academy/compose.native-functions.yml` when running native HTTP functions) after the Academy override and before `"$@"` in the helper above for **every** operation on this installation. Review with `academy_compose --profile notification-mail config --quiet`. Drain and stop the old consumers first. Recreate both mail services together, retaining the notification opt-in and profile controls. Allow 270 seconds for shutdown when overriding the stop timeout. Never run two delivery stacks against one queue. Neither mail container receives a service-role key; the notification consumer uses authenticated worker IPC and the private SMTP relay.

### Offline planning prerequisites

Use the release-matched `luminovia-maintenance` binary for customer drafts,
runtime setup, staging, host preflight and public checks. Set
`LUMINOVIA_MAINTENANCE_BINARY` to its verified absolute path **before**
switching operator scripts. A source checkout without that setting uses
Cargo with the locked backend crate. A configured binary that fails is
never replaced by a JavaScript decision.

The read-only commands `--describe-academy-runtime`, `--plan-academy-staging`
and `--academy-capacity` each read one JSON document up to 16 KiB on stdin
and emit one JSON result. They require no database connection. The scripts
supply runtime identity, infrastructure settings or measurements separately.
Staging first checks the target, then binds the verified browser manifest,
licence state and limits to that target. The operator verifies the archive
and signature locally. An offline plan does not enable access.

The host preflight sends the captured command results, capacity measurements
and listener observations to `--academy-host` in one JSON request (up to
2 MiB, with up to 16 KiB for capacity). It omits credentials, raw Docker
metadata and private filesystem paths. Rust returns the individual checks
and ordered failures. An unsupported platform or a failed private runtime
check stops further probes.

The capacity check uses the tighter host/container limits and groups runtime,
data, backup and Docker by filesystem device before comparing required bytes
to the smallest available reading on each device.

Use the same maintenance build for browser installation, licence renewal and
database targeting. The `--academy-target` planner receives a 16 KiB maximum
projection of identity and configuration fields, including the public browser
key where applicable. It never needs a database password or service key.
`--academy-ingress` accepts up to 2 MiB of JSON for the local addresses and
escaped listener listing. `--academy-rate` accepts up to 32 KiB of JSON
including a base64-encoded ingress policy of at most 16 KiB. Renewal checks
the installed burst and refill counts against the signed limit before
replacing those two values.

While holding the browser lock, the installer sends up to 16 KiB to
`--academy-exchange`. This includes the installed and proposed receipts
and either the expected prior revision or the prior licence digest. A retry
that matches the staged receipt still checks the live licence before
returning. Keep the matching scripts and binary together.

### Rust-only installation commands

Preparation, licence renewal, course access, status and health require the
verified Rust operator in every installation profile. For an installation
already provisioned with the required storage schema, set
`PORTAL_RUST_STORAGE_ONLY=1` in the operator environment. This disables
schema replay. The same restriction applies if the private Compose runtime
already specifies this mode.

In storage-only mode the Rust inventory checks the installed ledger against
this release's pinned 784 entries through `20261213161000`. It hashes each
source once and compares versions and digests in order. Health reporting
needs no local SQL archive. A missing or different ledger degrades health
without modifying the database. Capacity states come from the signed seat
and storage limits and observed usage. Older installations with a distinct
migration history retain the release-specific comparison in replay mode.

Use the release-matched operator and installation script together. The Rust
operator verifies the current and previous licence envelopes directly using
the independently supplied Ed25519 public key in SPKI PEM format. Verification
finishes before connecting to PostgreSQL. The installation script still runs
under Node, while the operator no longer starts a Node subprocess. The signing
key stays with the vendor.

Set `PORTAL_ACADEMY_OPERATOR_BIN` to the verified absolute path and configure
the private Unix socket before running the installer, status command or
monitor. This also applies to installations that retain schema replay.
An unavailable operator or socket prevents a successful database check.
The status and health commands never fall back to psql. Only disposable
historical tests use the psql inventory adapter. The test runner builds
`academy_inventory_fixture` as a separate Cargo example with locked offline
dependencies. Do not include the example in a release. The separate schema
upgrade procedure below still requires psql inside the database container.

Offline licence verification, customer registry decisions, runtime handoff
verification, health reporting and public HTTP checks require Rust. Install
the matching `luminovia-academy` binary and set `PORTAL_ACADEMY_OPERATOR_BIN`
before updating those scripts. With no configured path, a source checkout
outside storage-only mode can build the locked operator using Cargo offline
with cached dependencies. This does not enable database access. A configured
operator is never substituted on failure.

The vendor signs the same bytes checked by `--validate-terms`. Only the
vendor process has the private key. Use `--verify-licence` for verification. This command reads the signed envelope, installation
binding and observation time in milliseconds over stdin. Its only environment
input is the independent public key in `PORTAL_ACADEMY_VERIFY_KEY`. It
returns the verified terms and their state without opening a database
connection. For renewals, `--verify-renewal` takes an additional
`previous_envelope` and verifies both signatures with the same key and release
binding in one process. The successor must have a later issue time and must
already have started. A rejection ends verification. Each write independently checks
the licence using the operator clock. Offline vendor signing still uses Node.

For Compose, create `$runtime_root/data/operator-socket` before starting the
database. Keep the runtime private. Grant the container's PostgreSQL user
write access to that directory and the operator permission to traverse it and
connect to the Unix socket. Add `-f deploy/academy/compose.operator.yml`
after the dedicated override in the Compose command above and retain it
when recreating the database service. This adds no network listener.

```sh
export PORTAL_RUST_STORAGE_ONLY=1
export PORTAL_ACADEMY_OPERATOR_BIN="$verified_absolute_operator_path"
export PORTAL_ACADEMY_RUNTIME_ROOT="$runtime_root"
export PGHOST="$runtime_root/data/operator-socket"
export PGDATABASE=postgres PGUSER=postgres PGPORT=5432
```

Match the port to the service. Use the operator's private libpq password
file if the server requires authentication. The operator checks the socket
against the staged database container and checks the signed target inside
the transaction. Health reads the ledger fingerprint and quota totals in a
single read-only snapshot. An unavailable operator or socket stops the
command. Use the preparation command below without `--migrate`.

### Preparing a database in compatibility mode

Use `academy-upgrade` only for installations that still replay schema history.
Run it at the root of the licensed Linux checkout with the three verified
Rust executables from the matching release. The migration executable is
`migration-history` from `scripts/revamp/migration-history`. Use absolute
canonical paths for all executables, the signed licence and the public key.
The two input files must be regular files without links or executable bits.
Only the operator or root may own them, with no group or world write access.
The direct upgrade command uses Git, the local Docker socket and the database
container's psql. It does not invoke Node or compile code on the host.
Keep ingress stopped. Wait for the Auth user table, Storage bucket and
object tables, and Realtime publication. Use the clean Git checkout
matching the licence and staged browser receipt. The migration command
targets Compose alone. The following subshell clears the alternate libpq
target for that command only. Prepare with the operator and socket above.

```sh
export PORTAL_ACADEMY_RUNTIME_ROOT="$runtime_root"
export PORTAL_ACADEMY_OPERATOR_BIN="$verified_absolute_operator_path"
export PGHOST="$runtime_root/data/operator-socket" PGDATABASE=postgres PGUSER=postgres PGPORT=5432
(
  unset PGHOST PGDATABASE PGSERVICE
  export LUMINOVIA_MAINTENANCE_BINARY="$verified_absolute_maintenance_path"
  "$verified_migration_history_path" academy-release-inventory "$release_commit" &&
  timeout 600 "$verified_migration_history_path" academy-upgrade "$PWD" \
    "$installation_id" "$edition" "$runtime_root" "$release_commit" \
    "$signed_licence" "$licence_public_key"
) || exit 1
luminovia-ops --academy-installation "$signed_licence" "$licence_public_key" \
  "$installation_id" "$edition" "$release_commit"
```

The migration command requires stopped ingress and the dedicated Compose target. It records each exact source with its transaction and verifies the entire applied prefix before running pending SQL. A retry skips the committed prefix. Prepare the empty academy before creating its first confirmed Auth identity.

For a reviewed customer draft, obtain the approved `initial_administrator.email` through the private handover channel. Create and confirm that address in the dedicated installation's Auth service while ingress is closed. Check the email on the new Auth identity against the approved address and use its UUID as `first_admin_auth_id`. The database checks that this UUID is a confirmed identity on the dedicated installation. The operator checks the address against the approved draft because the signed runtime handoff contains only the installation target.

Use the same UUID, edition, licence and source revision that were used to stage the browser. Bind the confirmed identity and enable the verified course profile.

```sh
luminovia-ops --academy-installation "$signed_licence" "$licence_public_key" \
  "$installation_id" "$edition" "$release_commit" --first-admin "$first_admin_auth_id"
luminovia-ops --academy-installation "$signed_licence" "$licence_public_key" \
  "$installation_id" "$edition" "$release_commit" --course-access on
```

### Optional profile creation for the first verified identity

The local Rust operator can initialize a missing profile alongside the first
administrator handover. Keep ingress closed. Confirm the approved email in
the dedicated Auth service after preparing the installation and before the
first sign-in. Store a private JSON object with exactly five string fields
in a file owned by the operator with mode `0600`. Use the signed
`installation_id` and `release_commit`, the approved `email`, and the
provider's `auth_id` and exact RFC 3339 `created_at` timestamp.

Set `PORTAL_ACADEMY_OPERATOR_BIN` to the absolute verified Rust operator path,
use local Unix-socket database settings, and append
`--provision-profile /absolute/private/handover.json` after
`--first-admin "$first_admin_auth_id"`. The option requires the local
operator. Compose and SQL execution cannot consume the handover file.

Provisioning requires an otherwise empty account directory, a verified
email, no account deletion history for that identity and no enabled course
access. It never reactivates an existing profile. The normal seat, licence
and authenticator checks still apply. An error rolls back the transaction.
A retry after successful handover must match the first-administrator receipt.

## Verify before opening ingress

The two Compose profiles and the first-install command are covered by the dedicated tests.

```sh
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test ops_academy_a --test ops_academy_cli_b
```

Repeat the browser and transport checks against the actual independently provisioned backend using the pinned Caddy (`web` and base `api-gw`) and Envoy (`api-ingress`) images from `compose.override.yml` before public activation (confirming signed browser files, deep links, PWA caching, the Realtime WebSocket handshake, the maintenance fence, the dedicated API surface and HTTP 429 with `Retry-After` once the test licence's per-minute API allowance is exhausted). Note that `api-ingress` remains Envoy separately for per-instance rate limiting, while `api-gw` in `deploy/hostinger/selfhost/compose.yml` runs Caddy (`caddy:2-alpine`).

The dedicated public API has one shared allowance per Envoy instance. The signed amount is the burst size and the bucket refills each minute. Requests for static files and private service-to-service calls stay outside this allowance. Review occupancy, storage and mail limits alongside ingress when [renewing a licence](#apply-a-renewed-licence-on-the-same-release) or planning an upgrade.

The dedicated gateway forwards the course and local administration functions, approved Auth requests, database RPCs and the Realtime WebSocket. Server integrations can read the published course index with a scoped key. The database checks each RPC against the dedicated licence and the caller's current role. Legacy marketplace, public-website intake and external lecturer endpoints return HTTP 404. Course files and the academy logo use the private file gateway, including format and size checks. Direct Storage and table routes stay private.

Verify the private first administrator, dedicated edition, licence limits, normal account sign-in, author/publish/enrol and learner journeys, protected objects, file validation, Realtime, current email routes and the encrypted backup/recovery target. When the customer's DNS and firewall are authorised and verified, the `ingress` profile starts Caddy on the generated address. Review certificate issuance and the browser edition, hostname and protected API against that particular environment. A fresh-install receipt is separate from approval of any data migration, upgrade, commercial handover or public deployment.

Use the [customer target acceptance procedure](#customer-target-acceptance) to collect the exact public release, provider delivery, signed receiver, operational health, retained-data restore and upgrade evidence.

## Read the installed release and licence state

Use the signed licence and exact installed revision. For Compose, set the
runtime root so the operator can verify the socket against the database
container. Use the private socket mount described under
[Rust-only installation commands](#rust-only-installation-commands).

```sh
unset PGHOSTADDR PGOPTIONS PGSERVICE
export PORTAL_ACADEMY_OPERATOR_BIN="$verified_absolute_operator_path"
export PORTAL_ACADEMY_RUNTIME_ROOT="$runtime_root"
export PGHOST="$runtime_root/data/operator-socket" PGDATABASE=postgres PGUSER=postgres PGPORT=5432
luminovia-ops --academy-installation "$signed_licence" "$licence_public_key" \
  "$installation_id" "$edition" "$release_commit" --status
```

The read-only receipt reports the exact licensed release, licence dates and current course access. It includes the applied migration count and last version when the operator ledger is present. A disabled course profile or an absent ledger is shown as a null value. The command requires the matching dedicated database and works with a licence in grace or after expiry. It does not print configuration, accounts or licence secrets.

## Apply a renewed licence on the same release

Keep the previous signed licence, target JSON and exact installed browser package. The issuer supplies a new currently active licence for the same installation, edition and source revision. Obtain a new detached signature for the exact existing package using the [release signing command](../../docs/CONTRIBUTING.md). Verify the new licence and signature with the independently trusted keys and retain the previous receipt before maintenance. A release change uses the [separate upgrade steps](#upgrade-an-existing-academy).

Stop ingress using the installed release's Compose configuration. Keep the private database running. Execute the renewal with the current reviewed operator tooling and the existing runtime and target paths. The Linux host needs `flock` for the maintenance lock.

```sh
academy_compose --profile ingress stop web api-ingress
luminovia-ops --academy-install-browser "$runtime_root" "$target_json" \
  "$package_directory" "$new_release_signature" "$new_licence" \
  "$licence_public_key" "$release_public_key" --renew-licence "$previous_licence"
academy_compose --profile ingress up -d --no-deps --force-recreate --wait api-ingress web
```

Wait for both ingress services to be ready and confirm the new licence receipt, current course access and API allowance. The command updates the recorded licence and changes only the two bucket values in the installed Envoy policy. It preserves existing route rules, maintenance marker, accounts and retained course data. If execution stops after updating the database, leave ingress stopped and repeat the same command with both signed licences. An expired replacement can finish the policy update only after PostgreSQL confirms that this exact signed licence already committed. Keep ingress stopped until an active renewal succeeds.

## Encrypted recovery for a dedicated installation

The operator command uses Linux, the verified `luminovia-academy` binary (`--recovery`), the local rootful Docker socket and the distribution's `age` package. Create the recovery identity on a separate trusted machine with `age-keygen -pq=false -o recovery.agekey` if `age-keygen --help` lists `-pq=false`. Older Age releases use classic X25519 by default and accept `age-keygen -o recovery.agekey`. Keep the private key there and provide only its X25519 public recipient to the academy. Keep a separate record of the expected installation UUID, runtime path, signed release, deployment source and the backup SHA-256.

Close ingress and allow in-flight requests to complete. Stop the entire dedicated Compose project and its separate webhook worker, if configured. Include the mail-capture profile and override if they were used. Keep the stopped containers for the command's ownership and mount checks.

```sh
academy_compose --profile ingress --profile mail-capture --profile notification-mail stop --timeout 90
sudo "$verified_absolute_operator_path" --recovery backup \
  "$runtime_root" "$installation_id" "$release_commit" --recipient "$age_recipient"
```

The command verifies the dedicated mounts and cold database state before encrypting files directly to an archive in the private `backups` directory. The archive contains the physical PostgreSQL 17 cluster, including Auth, roles, databases and migration ledger, Storage objects, local mail capture if present, browser release, private runtime and configuration volumes. It also preserves the optional private `runtime.env.webhooks.env` receiver settings and the `runtime-handoff.json` operator receipt. Copy the encrypted set off the deployment machine while preserving private permissions, confirm its SHA-256 using the recorded value, then resume the approved original services. Keep the receipt with the archive. Health uses its `captured_at` time to report freshness after copies. Earlier receipts without a capture time report it as unverified. A new backup supplies the timestamp.

To rehearse or recover, use an independent host with an empty Compose namespace and the same absolute runtime path. Keep ingress closed. Use only an archive from the agreed recovery storage and make sure the original installation's Linux ownership is usable on the recovery machine.

```sh
sudo "$verified_absolute_operator_path" --recovery restore \
  "$runtime_root" "$installation_id" "$release_commit" \
  --bundle "$encrypted_recovery_set" --identity "$private_age_key" \
  --sha256 "$trusted_backup_sha256"
```

Restoration verifies the archive against the independently recorded SHA-256 and authenticates its encrypted bytes before publishing the new runtime. It refuses existing runtimes, Compose services, networks and volumes. The receipt records the exact database and Storage image references. Start the restored backend using the original reviewed source and these exact images, first in isolation. Verify the migration ledger, an existing user's password, course permissions and a protected file's bytes. Verify file validation, SMTP, licences and ingress on the particular target before serving traffic. A change to PostgreSQL, the public domain or the database release uses a separate upgrade procedure after this exact recovery.

For a portable handover, the [Academy data export](#dedicated-academy-data-export) provides course records, participant data and the verified bytes of approved learning files in an independently encrypted format. It works during licence grace and after expiry. Use the recovery workflow above for restoring the exact application, configuration and Auth data on a separate host.

## Monitor a dedicated installation

Install the matching `luminovia-academy` executable and configure its
private database socket before updating the monitor. The operator
uses `--health-topology` to validate Docker ownership, networks, mounts
and ingress before inventory access. It then uses `--health-report` to
evaluate licence state, quota receipts, the migration ledger and service
health. Both commands receive bounded JSON over stdin with an empty
environment. The database transport keeps its separate socket checks.
A failed inventory check prevents a healthy report. For a signed schema 5 topology,
append `--native-profile "$verified_profile_path"` to the monitor command.
That option selects the expected service layout. Every layout requires
the same Rust operator and socket verification.

Save the JSON output from the successful `luminovia-academy --recovery backup` command to a root-owned file with permissions `0600`. Run the monitor from the source checkout of the deployed signed release, with the same expected installation and release as the deployment. The licence file and receipt must belong to the account running the monitor. A root operator can use a root-owned private copy of each. The key file contains the issuer's public verification key.

Pass the verified absolute operator path and socket settings explicitly
through `sudo`. If authentication requires a password file, add
`PGPASSFILE="$private_password_file"` to the environment below. Use a
private file readable by the monitoring account.

```sh
sudo env PORTAL_ACADEMY_OPERATOR_BIN="$verified_absolute_operator_path" \
  PORTAL_RUST_STORAGE_ONLY="${PORTAL_RUST_STORAGE_ONLY:-0}" \
  PGHOST="$runtime_root/data/operator-socket" PGDATABASE=postgres PGUSER=postgres PGPORT=5432 \
  luminovia-ops --academy-health \
  "$runtime_root" "$licence_file" "$licence_public_key" \
  "$installation_id" "$edition" "$release_commit" \
  --backup-receipt "$backup_receipt" --max-backup-age-hours 24 --expect-ingress
```

Use the exit status in the installation's monitoring schedule. `0` reports healthy, `1` reports actionable degradation, and `2` reports unavailable or invalid operator input. The JSON includes the current licence, matching database release, migration ledger, service states, file validation mode and backup age. The monitor compares the persisted migration version and SQL byte digests with the release checkout. A missing or changed ledger degrades health even if Docker is healthy. The report also includes occupied seats, allocated document bytes and their signed limits, plus the configured API request allowance. Exhausted or unavailable seat and storage allocations degrade health. The API allowance is a configured rate, and does not measure remaining ingress tokens. A healthy runtime reports `file_validation: "format-only"` for the Edge Functions service. The report omits configuration values, account and course data, Docker logs and file paths. Optional profiles can remain stopped. A running service with unexpected ports, network membership or mounts degrades the installation's reported health. `--expect-ingress` detects missing ingress on a serving installation. Omit it when rehearsing an intentionally private backend. Use `--verify-backup` for a periodic full SHA-256 read of the encrypted archive. The receipt's fingerprint should also be stored independently for incident recovery.

Send a configurable warning on available seat or storage headroom using the reported used and limit values. A test alarm can observe an intentionally stale backup receipt or stopped optional staging ingress without changing customer records. Treat a target mismatch as an installation incident. Confirm the expected release and runtime before restarting a service. For an expired licence, use the renewal workflow. For an old or invalid backup, take a new cold backup and rehearse restoration according to the recovery instructions. Verify external HTTPS, signing receiver deliveries and provider mail from their own authorised endpoints during acceptance. The local report records ingress processes and private service health.

## Upgrade an existing academy

Use a newer signed licence issued for the same installation and edition and the new source revision. Record the current receipt and actual backend image digests. Rehearse the recovery set and upgrade in an independently provisioned copy before maintaining an installation that holds customer records. Quiesce application writers before taking the recovery set. Include PostgreSQL databases and roles, the physical Storage mount, private runtime and signing/encryption configuration, and the persistent configuration volumes. Keep the encrypted recovery set and independent decryption key on different storage. Record the source revision and migration inventory with the set.

Stop the reviewed project's ingress services. Switch the course profile off with the old licence before staging the new package. Browser replacement requires the matching Linux Rust operator and a filesystem supporting atomic directory exchange. The installer passes its open maintenance lock to the operator on standard input. The operator validates ownership, lock identity and both private directories before exchanging them atomically.

```sh
academy_compose --profile ingress stop web api-ingress
luminovia-ops --academy-installation "$old_licence" "$licence_public_key" \
  "$installation_id" "$edition" "$old_release_commit" --course-access off
luminovia-ops --academy-install-browser "$runtime_root" "$new_target_json" \
  "$new_package_directory" "$new_release_signature" "$new_licence" \
  "$licence_public_key" "$release_public_key" --replace-revision "$old_release_commit"
```

The replacement compares the currently installed revision, verifies the signed candidate and exchanges the browser directories without modifying database or Storage data. The old signed browser stays in a private `.browser-previous-*` directory inside the same runtime. A Docker or filesystem error stops the upgrade. If the previous browser directory is ambiguous after interrupted maintenance, inspect each `release.json` before resuming.

From the new checkout, run `academy-upgrade` and prepare the new licence using the same commands as above. Use the same existing database. Enable the new course profile, recreate the ingress containers to use the new private bind mounts, and verify the licensed rate limit, retained accounts and courses, real protected file bytes and the exact release before reopening customer traffic. After accepting new writes, recover forward or perform a separately authorised recovery. A previous browser copy alone cannot rewind the database or the verified licence.

## Signed course webhooks

For a provisioned Rust webhook worker, follow the [native relay guide](../hostinger/README.md#native-services-timers-and-workers). Use `luminovia-worker --webhook --check-destination '<organisation-id>/course-sync'` with only the destination map for a TLS preflight and inspect the worker systemd unit environment for configuration validation. Use one delivery worker per queue.

Open **Academy administration → Signed course webhooks** as a local administrator and select the organisation. Register a receiver alias such as `course-sync`. Copy the one-time signing key to the receiver's secret store. Subscriptions expire after 180 days. To rotate the key, revoke the subscription, then register it again and update the receiver. The delivery list shows attempts and outcomes without printing secrets. The organisation always comes from the current course and subscription.

On the installation host, keep the [webhook worker environment](webhook-worker.env.example) in a root-owned file with mode 0600 outside the browser and source directories. Use the academy's own `api_base_url` and read the service-role key from its private runtime environment. Map only reviewed aliases for this installation to exact, public HTTPS receiver URLs with trusted certificates. A different company needs a different `<organisation-id>/<alias>` entry. Delivery is inactive until the operator starts the worker with a destination map.

```sh
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-worker --webhook --check-destination '<organisation-id>/course-sync'
```

The receiver check verifies the configured hostname and certificate over a pinned public address. It opens only a TLS connection and consumes no delivery. After it returns `tls_verified`, verify a signed request from an approved staging academy with fictional records before enabling normal delivery.

```sh
sudo systemctl start luminovia-webhook.service
```

Run the worker from the reviewed release checkout with its locked production dependencies under the installation supervisor. The same command without `--watch` processes one finite batch. The [receiver quickstart](../../scripts/examples/README.md#signed-course-webhook-receiver) shows how to validate signed requests, commit retry-safe receipts in a private SQLite inbox and expose the receiver through a customer-controlled HTTPS proxy. Delivery can arrive out of order. Queued events are bound to the exact active release. A disabled or expired licensed profile pauses delivery and invalidates the worker's ability to prepare an event.

## Connect a published course index

In Academy administration, select the organisation under Course integrations and issue a named, expiring key for the course index, enrolment of confirmed participants or aggregate participation reports. Store the one-time credential in the consuming service's secret store. The Academy OpenAPI download and [integration examples](../../scripts/examples/README.md) show the exact requests. Revocation is immediate and rotation preserves the original scope. Each request requires an active licence and a current authorised issuer.

## Academy issuer on generated course documents

The preparation command reads the name, short name and accent colour from the staged signed web manifest and pins them to the exact licensed release. Use `PORTAL_ACADEMY_STAGED_BROWSER_ROOT` with the equivalent private runtime root if the operator connects through private libpq. Administrators can override the presentation under **Academy administration → Academy branding**. A published PNG also supplies the browser tab icon. Resetting the logo restores the signed favicon. Open **Academy administration → App icon** to publish a 512 × 512 PNG up to 1 MB. The portal creates the smaller and maskable variants. The gateway validates all three PNGs before publishing the new version. Choose **Use package icon** and confirm to restore the default. The stable manifest URL and app identity are preserved. Each browser and operating system chooses when a previously installed launcher refreshes its icon. The public verification command still reads the exact signed package files.

A new completion document records the issuer at issuance. Attendance PDFs use the current academy presentation. Retained completion records with no issuer snapshot keep their original facts and use the current academy brand when exported. File uploads are delivered as their exact approved bytes.

## Temporary diagnostic support

The installation operator approves and verifies the support person's mailbox before creating a dedicated account in this installation's **private** Auth service. From a trusted operator process on the private Docker network, initialise a server-only Supabase client for `http://api-gw:8000` with the installation service key. Use `auth.admin.createUser({ email, email_confirm: true, password })` with the approved address and a strong one-time password. Deliver the initial credential through the agreed private channel and have the recipient sign in at `/support/access` and set their own password at `/auth/password` before granting access. Keep the service key and credentials out of shell history, tickets and the browser. The Auth trigger creates the profile. Leave the profile active and assign **no** Academy role, teaching assignment, organisation membership or course membership. Do this separately per installation. The public gateway does not expose the Auth administration route.

A current local administrator goes to **Administration → Temporary support access**, selects either installation diagnostics or one course UUID from its workspace URL, and enters the verified support email, purpose and duration. The supported duration is 15 minutes to 24 hours. Share the installation's `/support/access` link with the support person. They sign in with the dedicated account and explicitly open the permitted diagnostics. The installation scope shows the edition, verified release and licence state. The course scope shows the selected course ID, publication state and session count. This surface omits course materials, enrolments, learner identities, grades, chat, documents, credentials and secrets.

Use **Revoke** to immediately deny subsequent reads, or let the recorded end time lapse. The access history lists grant, expiry and revocation with their recorded timestamps and the latest 100 successful reads with actor IDs. Expiry is derived from the recorded end time and does not require a worker. An inactive account, a changed recipient identity, loss of the required active licence or a newly assigned business role ends diagnostic access. Suspend the dedicated account in the private Auth administration when the engagement ends. For API clients, see `POST /rest/v1/rpc/academy_support_access` in the edition's OpenAPI.

## Signed runtime handoff

Set `PORTAL_ACADEMY_OPERATOR_BIN` to the absolute path of the matching trusted `luminovia-academy` binary (mandatory with `PORTAL_RUST_STORAGE_ONLY=1`). Export an Ed25519-signed handoff from an approved draft:

```sh
luminovia-ops --academy-customer-draft export-runtime-handoff \
  "$private_registry" "$approved_request_id" "$private_signing_key"
```

Deliver `runtime-handoff-<installation-uuid>.signed` privately (`0600`) and supply the trusted issuer public key independently. On the destination machine, initialize the local runtime directory (creates empty `data/`, `browser/`, `backups/`, and `runtime-handoff.json` with freshly generated local credentials):

```sh
cargo run --quiet --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-ops -- \
  --academy-runtime-config from-handoff \
  "$confirmed_runtime_root" "$private_handoff" "$trusted_vendor_public_key" \
  "$local_ipv4"
```

## Private handover and fulfilment confirmation

Check handover readiness and record recipient acknowledgement after both signed exports match an active licence:

```sh
luminovia-ops --academy-customer-draft fulfilment-status \
  "$private_registry" "$draft_request_id" "$trusted_handoff_public_key" "$trusted_licence_public_key"
luminovia-ops --academy-customer-draft preview-fulfilment \
  "$private_registry" "$private_handover_request" "$trusted_handoff_public_key" "$trusted_licence_public_key"
luminovia-ops --academy-customer-draft confirm-fulfilment \
  "$private_registry" "$private_handover_request" "$trusted_handoff_public_key" "$trusted_licence_public_key" "$exact_confirmation"
```

The mode-`0600` request JSON contains `version: 1`, `draft_request_id`, `licence_action_id`, `agreement_reference`, and `handover_reference`. Pass the exact `CONFIRM …` value from preview.

## Customer target acceptance

1. **Local handover rehearsal (both editions, Docker + Chromium + `age`):**

   ```sh
   cargo run --quiet --locked --manifest-path backend/Cargo.toml --bin luminovia-ops -- \
     --academy-course-material-rehearsal --auth-mail --swagger
   PORTAL_DB_CONTAINER=<owned-local-test-db> cargo test --locked --manifest-path backend/Cargo.toml --test db academy_migrations
   PORTAL_DB_CONTAINER=<owned-local-test-db> cargo test --locked --manifest-path backend/Cargo.toml --test db academy_course_index academy_course_webhooks
   cargo test --locked --manifest-path backend/Cargo.toml -p luminovia-ops --lib academy_operator::recovery::tests
   ```

2. **Host preflight:** run the staging plan with `--check-host` and retain the non-secret report before opening ingress.
3. **Public domain and exact release check (independent machine with system trust store):**

   ```sh
   luminovia-ops --academy-check-public \
     "$private_handoff" "$trusted_vendor_public_key" "$target_json" \
     "$public_env" "$package_directory" "$release_signature" "$signed_licence" \
     "$licence_public_key" "$release_public_key"
   ```

   Retain `api/browser-sbom.cdx.json` and `api/dependency-licenses.txt` from the signed archive alongside pinned runtime image evidence.
4. **Operational health check on the host** (append `--native-profile "$verified_profile_path"` for schema 5; add `PGPASSFILE` if needed):

   ```sh
   sudo env PORTAL_ACADEMY_OPERATOR_BIN="$verified_absolute_operator_path" \
     PORTAL_RUST_STORAGE_ONLY="${PORTAL_RUST_STORAGE_ONLY:-0}" \
     PGHOST="$runtime_root/data/operator-socket" PGDATABASE=postgres PGUSER=postgres PGPORT=5432 \
     luminovia-ops --academy-health \
     "$runtime_root" "$signed_licence" "$licence_public_key" \
     "$installation_id" "$edition" "$release_commit" \
     --backup-receipt "$backup_receipt" --max-backup-age-hours 24 \
     --verify-backup --expect-ingress
   ```

5. Complete signed-in browser checks, OpenAPI / `/api/workflows.json` parity, Auth/notification SMTP delivery, webhook destination verification, and an isolated encrypted restore + retained-data upgrade rehearsal before signing off.

## Dedicated Academy data export

For portable offboarding (works during active, grace, and expired licences), have the recipient generate a classic X25519 Age key (`age-keygen -pq=false -o offboarding.agekey` when `-pq=false` is supported). Install the release-matched `/usr/local/libexec/luminovia/luminovia-academy` and static Storage helper built with `scripts/build-academy-storage-export.sh "$build_dir/luminovia-storage-export"` (verify SHA-256, root-owned mode `0755` under `/usr/local/libexec/luminovia/`).

During maintenance (with pending deletions finished), validate `compose.export.yml`, stop services, start only `db` and `storage` with the export overlay, run `--offboard`, then stop and remove only the temporary `storage` container:

```sh
academy_compose -f deploy/academy/compose.export.yml config --quiet
academy_compose --profile ingress --profile mail-capture --profile notification-mail stop --timeout 90
academy_compose up -d --no-deps --wait db
academy_compose -f deploy/academy/compose.export.yml up -d --no-deps --force-recreate --wait storage
sudo /usr/local/libexec/luminovia/luminovia-academy --offboard \
  "$runtime_root" "$installation_id" "$release_commit" --recipient "$customer_age_recipient"
academy_compose -f deploy/academy/compose.export.yml stop --timeout 90 storage
academy_compose -f deploy/academy/compose.export.yml rm -f storage
```

Resume normal operation without `compose.export.yml` (`academy_compose up -d --wait`). Verify the archive via `sha256sum`, `umask 077 && age -d -i "$private_age_identity" "$encrypted_export" > academy-export.zip`, and `unzip -t academy-export.zip`. The `luminovia-academy-export/1` archive includes structured course/participant JSONL files plus verified approved file bytes while excluding credentials, internal notes, chats, private messages, and unattached/quarantined files.
