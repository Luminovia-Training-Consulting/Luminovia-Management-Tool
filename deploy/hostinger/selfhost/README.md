# Self-hosted CMS on Hostinger KVM 1

KVM 1 serves the single production installation at `https://cms.luminovia.org`.
Treat its accounts, files and database as live. Use isolated candidates for
installation rehearsals. The host has 4 GB RAM, one CPU and 50 GB disk.
Production use does not establish capacity for 100 GB of documents.

All backend services and actual document bytes run on the Hostinger VM. This composition uses the official production Supabase Docker distribution as its base, rather than exposing the Supabase CLI development stack. Supabase Cloud is not part of this deployment.

## Source and modifications

Base release: self-hosted/v0.8.4, commit 189adda99d1b56da55fc5a6ee3f849354aaea92a. The [source manifest](../supabase/upstream-provenance.json) records the release hashes in `sha256`, previously formatted local copies in `local_sha256` and intentionally absent paths in `excluded_files`. The two upstream placeholder directories and the demo overlay, profile seed, empty initializer and demo reset script are excluded. Use the deployment Compose files here. A comment in the vendor reference describes an upstream-only development command that requires the original Supabase checkout. Its images.lock.json records registry-manifest digests for all eleven upstream base images.

The vendor snapshot is retained as historical provenance. The active PostgreSQL image is the separately reviewed patch `supabase/postgres:17.12.0.000@sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de`; actual engine 17.12, candidate restore and subsequent CMS acceptance are recorded in [postgres-upgrade-provenance.json](postgres-upgrade-provenance.json). The earlier 17.6 image is only a historical approved backup/restore source.

The Schema 5 (`native-compose-v1`) configuration retains PostgreSQL, Auth, PostgREST, Realtime, Storage and Envoy; it omits the retired Edge Runtime (`functions` service), Studio, postgres-meta, Supavisor, imgproxy, Analytics/Vector and external S3 services. A pinned, app-owned private Rust SMTP relay (`luminovia-worker --mail-relay`) serves Auth and the host notification worker; its upstream SMTP/optional IMAP credentials are stored in Supabase Vault and remain unset until an administrator configures them. Mailpit remains the capture sink for local and isolated candidate Auth mail, never for real
recipients.

The local Envoy files preserve upstream API-key translation, JWT enforcement and handler-owned CORS. Removed routes include Studio, metadata/SQL, GraphQL and Realtime administration. Only the reviewed application routes (`files`, `invite-lecturer`, `accounts`, `course-documents`, `calendar-feed`, `website-enquiries`, `mail-admin`), now served by the native Rust services (`luminovia-api`, `luminovia-worker`, `luminovia-website-enquiry`), are routed; slash boundaries allow account API subpaths while similarly named/unknown paths return 404. `mail-admin` requires JWT verification and a live SQL
mail-administration permission on every request. No gateway access logger is configured, so authentication query strings do not enter an access log. The official Envoy bootstrap and internal cluster definitions are retained, with only the required API clusters.

The former `deploy/hostinger/selfhost/runtime/` router and memory-pressure monitor have been retired alongside the Edge `functions` service; their bounded worker-dispatch and cgroup memory-pressure guards were ported to `luminovia-ops --worker-dispatch` and `luminovia-ops --memory-pressure` (`backend/src/bin/ops/runtime_guard.rs`), while `luminovia-api` and `luminovia-worker` serve the native routes. Historically, the Edge router enforced a seven-worker allowlist and worker memory ceiling (files 1024 MiB, other functions 128 MiB, container ceiling 1280 MiB). These are limits, not preallocated RAM. The small machine can still run out of memory; future large-file processing has no acceptance claim. Root deployment owns host swap and actual resource observations.

## Host/network agreement

The external Docker network is luminovia-portal-backend by default. Create it before starting either Compose project. Caddy joins this same network. Caddy mounts `/opt/luminovia-portal/www` at `/srv`, follows `/srv/current` for the active release, and serves shared immutable assets from `/srv/assets`. Keep that parent mount stable when switching releases; never put secrets or data under it.

Caddy proxies the public API prefix /backend/ to api:8000 while stripping /backend. Envoy's service has aliases api, api-gw, envoy and kong. All backend service ports stay inside Docker except the worker SMTP port, which is published on the Auth container only as `127.0.0.1:2526`; Mailpit's web/API is likewise loopback-only on `127.0.0.1:8025`. There is no public mailbox UI, SMTP listener or mail-relay control endpoint. The relay shares the Auth network namespace and binds the Auth-specific listener only to `127.0.0.1:2525` inside that namespace. The worker and control service retain the internal `mail-relay` DNS alias.

Caddy must allow only the intended Auth, REST, Realtime WebSocket, Storage and named application API routes. In particular, block Auth administration from the public Caddy route; the native Rust backend services can still use Auth's administrator API over the internal gateway. Do not expose Studio, SQL, metadata or private files through another Caddy route.

File uploads use bounded type, signature, size and image-structure validation before immutable publication.

## Create configuration once

Generate the initial environment with the Rust maintenance CLI from the
matching release on Linux. For Academy initialization and the isolated
candidate tools, set `LUMINOVIA_MAINTENANCE_BINARY` to the absolute path of
that binary. In a source checkout with no override, the tools use Cargo
with the locked backend dependencies and the repository Rust toolchain.
Keep the output under an ignored private path:

    sudo /opt/luminovia-portal/finance/luminovia-maintenance --generate-env \
      --output /opt/luminovia-portal/private/selfhost.env \
      --portal-origin https://cms.luminovia.org \
      --api-origin https://cms.luminovia.org/backend \
      --data-dir /opt/luminovia-portal/data

The output parent directory must already exist, be owned by the invoking user (root in this example), and deny
access to group and other users (mode 0700 or stricter). The command creates
three mode-0600 files: the private server file, `<server-env>.notification.env` for the disabled worker, and a `.public.env` containing only `VITE_SUPABASE_URL` and `VITE_SUPABASE_PUBLISHABLE_KEY`. The notification file has only its own service-role key and generated internal relay credential; provider mail passwords remain in Vault. Existing files are never overwritten. Credential values are never printed. Do not copy either private file into a frontend build or static
document root. Existing output files are never overwritten; choose a new path
or move the existing files deliberately before generating another environment.
This command generates initial configuration only. For an existing install,
`--configure-mail-relay` is a separate operation that inspects and, with
`--apply`, updates only the mail relay settings; it does not regenerate the
environment. Do not use either command as live-change advice: review changes
and use the deployment's normal isolated candidate and rollout process.

Review the [privileged authenticator rollout and recovery rehearsal](PRIVILEGED-MFA.md) before enabling enforcement.

The generated environment keeps Auth enrollment/verification and its security emails disabled unless explicitly requested. To stage only the native Authenticator transport, append `--enable-authenticator`; to also enable Authenticator enrolled/removed notices, pass both `--enable-authenticator` and `--enable-authenticator-security-notices`. Notices without the transport are rejected before any files are written. This only configures GoTrue; it does not enable the separate PostgreSQL privileged-role policy or assert that any account has enrolled a factor. Keep the database policy disabled until the application, API, SMTP delivery, account recovery and lockout-safe enforcement path have passed their own acceptance. The notices use Auth's configured SMTP path, so verify its provider configuration and the exact templates before enabling them outside an isolated candidate.

For an existing Linux installation, use the Rust maintenance binary from the
matching release. Inspect the proposed change first. The first command reads
the environment without writing credentials or printing secret values.

    sudo /opt/luminovia-portal/finance/luminovia-maintenance --configure-mail-relay /opt/luminovia-portal/private/selfhost.env
    sudo /opt/luminovia-portal/finance/luminovia-maintenance --configure-mail-relay /opt/luminovia-portal/private/selfhost.env --apply

The private directory and files must belong to root and exclude group and
other access. Use the absolute path without symlinks. The command locks the
directory, validates existing credentials and atomically replaces the server
file only when changes are needed. It creates a missing notification environment
with mail disabled and preserves compatible existing settings, including the
delivery switch. Conflicting settings stop the operation. No additional copy
of the credentials is created. Configure and verify the upstream provider
under Administration > Mail before enabling Auth email delivery.

All server variable names are listed in .env.example. The safe generator implements the key formats from official generate-keys.sh and add-new-auth-keys.sh without their credential-bearing terminal output. It generates:

- PostgreSQL password; legacy JWT secret, anon and service-role tokens.
- EC P-256 private/public signing material and compatible JWT/JWKS configuration.
- New opaque publishable/secret API keys with the upstream checksum format.
- Internal ES256 anon/service-role translation tokens.
- Realtime encryption and secret-key-base material, unused dashboard protection and Storage S3-protocol access credentials.
- Independent random internal SMTP-relay login/password and control token; the notification-worker file is generated disabled by default.

JWKS includes a legacy symmetric verification key and is therefore itself server-secret configuration; never publish the entire JWKS environment value. The Auth JWKS HTTP endpoint is responsible for returning the appropriate public signing information.

Keep generated credentials, PostgreSQL custom/key volumes and deployment configuration in secure recovery backups.

Chat messages, edit/deletion snapshots and retry receipts use separate per-installation, versioned Supabase Vault secrets for encryption, ciphertext authentication and retry fingerprints. Preserve the matching Vault recovery material with the database recovery set, but keep that material in its separate protected source; restore it before serving chat reads. Missing keys fail closed, so their messages cannot be recovered by falling back to plaintext. The `VAULT_ENC_KEY` setting belongs to Supavisor and is not the chat key. Key versions are retained for existing ciphertext; this release does not provide an automated key-rotation command, so do not remove an old version or Vault secret without a tested re-encryption and restore procedure.

This protects database copies that lack the matching Vault recovery material; it is not end-to-end encryption. The running PostgreSQL server and its authorised superuser can decrypt messages, metadata remains visible, and old database backups/WAL from before migration may contain plaintext.

## Correct Auth URLs for the /backend prefix

For the current canonical origin, the generator sets:

    SUPABASE_PUBLIC_URL=https://cms.luminovia.org/backend
    API_EXTERNAL_URL=https://cms.luminovia.org/backend/auth/v1
    SITE_URL=https://cms.luminovia.org
    MAILER_URLPATHS_INVITE=/backend/auth/v1/verify
    MAILER_URLPATHS_CONFIRMATION=/backend/auth/v1/verify
    MAILER_URLPATHS_RECOVERY=/backend/auth/v1/verify
    MAILER_URLPATHS_EMAIL_CHANGE=/backend/auth/v1/verify

This is required by the actual Auth v2.197.0 implementation: it resolves the configured mail path against the external URL. A leading /auth/v1/verify without /backend would discard the API prefix. X-Forwarded-Prefix does not repair that construction. Leave GOTRUE_MAILER_EXTERNAL_HOSTS unset; the configured external API URL remains authoritative.

Exact frontend redirect URLs are /auth/callback and /auth/password at the selected frontend origin, without wildcard allowlists. Public signup, anonymous accounts and phone signup are disabled. Email login remains enabled and email autoconfirm stays off. The safe generated default keeps TOTP, phone MFA and WebAuthn MFA enrollment/verification disabled. Current database capabilities, active-account status and resource scope remain authoritative.

Auth templates are loaded from the selected frontend origin's /mail-templates/invite.html and /mail-templates/recovery.html. Root must serve the existing repository templates there before accepting invitations/recovery. CLI content_path configuration does not install self-hosted mail templates. The recovery template also provides a one-time password setup link when account provisioning requests it. Keep the ordinary recovery ConfirmationURL/PKCE branch. Configure the SMTP sender for the installation, for example `cms@luminovia.org` when the provider authorizes that address.

Self-host Auth points to the private relay and fails closed for outbound delivery until an admin saves and verifies provider credentials under Administration > Mail transport. The provider host, port, TLS mode and mailbox credentials are configurable. The Hostinger presets supply `smtp.hostinger.com` with implicit TLS on port 465 or STARTTLS on port 587. Enter the complete mailbox address as the Hostinger username. SMTP checks perform TLS/login/NOOP without sending a test message; optional IMAP checks do not read mailbox content. The isolated candidate exercises Auth through the relay with private Mailpit capture. Ordinary local Supabase development retains its Mailpit configuration. These are fictional capture paths; do not configure real
recipients or enable the separate notification worker without authorization.

The Hostinger notification worker sends through the loopback-bound private relay. An explicit provider SMTP `4xx` rejection is returned as a fixed temporary `451`, while an explicit `5xx` rejection is returned as a fixed permanent `550`; provider reply text is never passed to the worker or written to audit logs. A connection loss during DATA or a nonstandard final reply is treated as uncertain and the relay closes the client connection rather than converting it into an automatic retry. Incomplete DATA frames are discarded before any provider submission. Local loopback regressions cover these outcomes, but do not establish real Hostinger delivery, queue operation under production load, or SMTP account acceptance.

## Exact Compose command and source layout

The repository directory layout must remain intact on the VM for the Compose configuration and bind mounts. (`supabase/functions/` and the `functions` service have been removed from `deploy/hostinger/selfhost/compose.yml`.) Mounts do not include local environment or account files.

For a source checkout, include the override below so the avatar handler can
load the shared PNG validator. Release packages already include a standalone
validator or run the native worker and omit this checkout-only override.

Set task-specific absolute shell variables and use explicit project/env paths:

    portal_repo=/opt/luminovia-portal/source
    portal_env=/opt/luminovia-portal/private/selfhost.env
    portal_notification_env=/opt/luminovia-portal/private/selfhost.env.notification.env
    docker compose \
      --project-name luminovia-supabase \
      --project-directory "$portal_repo/deploy/hostinger/selfhost" \
      --env-file "$portal_env" \
      -f "$portal_repo/deploy/hostinger/selfhost/compose.yml" \
      -f "$portal_repo/deploy/hostinger/selfhost/compose.override.yml" \
      config --quiet

The separate notification timer reads `portal_notification_env` through its systemd `EnvironmentFile`; the generated setting is disabled. Do not enable the timer until a reviewed relay configuration and notification policy are in place.

For actual authorized startup, use the same flags with up -d --wait. Do not run down -v or an upstream reset script. Recreating containers preserves the bind-mounted PostgreSQL/Storage/Mailpit data and named PostgreSQL custom-key/Edge cache volumes.

PORTAL_DATA_DIR is an absolute root-owned persistent-data directory outside the source checkout. PostgreSQL's bootstrap manages its own PGDATA ownership/permissions. Inspect effective owner access for Storage and Mailpit at startup; do not grant broad host permissions to make an error disappear.

## Migration and readiness order

The Compose dependency chain waits for PostgreSQL, Auth, PostgREST, Storage and the API gateway; Auth waits for the internal relay process. The relay connects to PostgREST only when forwarding mail or consuming a version-bound connection check. Candidate Auth mail is directed to Mailpit instead of the provider relay. Native Rust services (`luminovia-api`, `luminovia-worker`, `luminovia-website-enquiry`) serve the application API routes; the legacy Edge Functions container is retired in Schema 5. No fictional fixtures or development account files are seeded automatically.

For managed production updates, follow the [native-only preflight](../../../docs/architecture/revamp/native-only-preflight.md).
The storage-only release requires the verified installed baseline `d9d0bed6`.
Preserve its migration ledger. Do not replay historical application SQL,
bootstrap a second operator or run local seed, reset or mutation tools on this host.
Supabase Auth and Storage still own their service schemas. Check `auth.users`,
`storage.buckets`, `storage.objects`, private bucket policies and the
`supabase_realtime` publication before enabling traffic.

Native schema 4 releases omit the Edge runtime application code and use the Rust
mail relay. Schema 5 also removes the Functions service, image and Deno cache
from Compose. Its database health check expects `PORTAL_RUST_STORAGE_ONLY=1`
in `private/selfhost.env`. Rust maintenance timers handle scheduled retention.
Follow the [native preflight](../../../docs/architecture/revamp/native-only-preflight.md#schema-5-compose)
before publishing. Confirm the selected profile and installed binaries on the host.
Changing the source tree alone does not switch the active installation. Use
the [routine inventory](../../../docs/architecture/revamp/rpc-retirement.md)
to distinguish remaining database dependencies from retired entry points.
Keep service keys out of browser configuration.

## Verification and limits

From the repository root with Rust, GNU timeout and Docker Compose installed, run the configuration check:

    cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example selfhost_check

It renders the compatibility stack, the transitional gateway overlay and the standalone schema-5 configuration. It verifies actual HMAC/ECDSA signatures and opaque-key checksums, /backend mail URL resolution, public-secret separation, exclusive 0600 writes, Compose bind sources and the no-public-backend-port/Auth configuration. It does not start containers or contact Supabase Cloud. Append `-- --gateway-routing` to additionally start the pinned Envoy container without networking and exercise the route matrix.

For schema 5 the check builds the Rust release planner, renders the standalone template and runs the maintenance verifier. Docker Compose resolves the packaged gateway and mail administration overlays together with the socket, removal and mail worker settings using fictional identifiers. The check compares the resulting initializer sources and destinations with the verified release inventory. The transitional overlay alone still has the compatibility relay and database health command. Neither configuration rendering nor the optional gateway exercise starts the full application stack.

Historical hosted acceptance on this instance included TOTP/AAL2 before the product changed to password-only authentication. That record does not verify the current no-MFA configuration or current release. Re-run the current hosted acceptance after its forward migration and reviewed release. Earlier evidence, including private invitations, RLS rejection, format validation, complete job claims, file persistence and WSS revocation, remains historical and is documented
in [HOSTINGER_DEVELOPMENT](../README.md).

The real off-site database plus object backup passed an isolated restore with exact roles/membership grantors/options, RLS, counts, quotas and private object SHA-256. A separate candidate restore into 17.12 also matched all eleven migration SQL sources. Neither drill overwrote the VPS. Backup/restore helpers accept only reviewed immutable 17.6/17.12 images and default recovery to the backup's own image. Secrets and Vault encryption material require their separate protected recovery source.

complete DE/EN/mobile/PWA/platform checks, maximum-size throughput and future 100 GB/member-load recovery remain separate acceptance work. Large-file maximums and configurable quotas are code limits, not tested KVM1 throughput or space. Mailpit capture does not establish external SMTP deliverability.

Back up PostgreSQL, actual Storage object bytes, signing/encryption keys and deployment settings consistently. A database-only dump omits the documents. No production acceptance is implied by development startup.

## Official references

- https://github.com/supabase/supabase/releases/tag/self-hosted/v0.8.4
- https://github.com/supabase/supabase/tree/189adda99d1b56da55fc5a6ee3f849354aaea92a/docker
- https://supabase.com/docs/guides/self-hosting/docker
- https://supabase.com/docs/guides/self-hosting/self-hosted-auth-keys
- https://supabase.com/docs/guides/self-hosting/self-hosted-functions
- https://github.com/supabase/auth/blob/v2.197.0/internal/mailer/templatemailer/templatemailer.go
- https://github.com/supabase/auth/blob/v2.197.0/internal/api/middleware.go
