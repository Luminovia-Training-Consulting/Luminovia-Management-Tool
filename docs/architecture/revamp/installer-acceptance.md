# Supported installer acceptance — evidence and cloud execution options

## Native Supabase replay

The current Compose-pinned Supabase PostgreSQL 17.12 image initialized an
isolated fixture using its stock PostgreSQL bootstrap and the project's
Compose SQL initialization files. The pinned GoTrue and Storage executables
applied their own migrations. The repository's
`migrationWithHistory` (`deploy/hostinger/maintenance/selfhost-candidate-check.mjs`)
applied all 772 application migrations as the native `postgres` role. Every
version and source SHA-256 matched the database ledger. The latest version
was `20261211113100`. The [native receipt](native-runtime-evidence.json)
records the exact image pins, ledger digest and catalogue counts.

The pinned executables ran inside private network namespaces with fictional
configuration. GoTrue, Storage and the PostgREST bootstrap RPC returned HTTP
200 over loopback. Realtime ran its image entry point with self-host tenant
seeding and returned HTTP 200 on the tenant health endpoint. It reached
PostgreSQL through a fixture-only loopback relay to the private Unix socket.
A PostgreSQL custom-format dump was restored into a separate fixture database.
On a clone of that restored fixture, all 11 API-surface checks passed,
including 671 frontend RPC references, 651 named-argument checks, 418
registered alias RPC names, invoker access and exposed-table RLS.

The three PostgreSQL 17.12 metadata exports repeated byte-for-byte. The
2,732 public/private routine identities and active definitions also match the
[earlier PostgreSQL 17.6 fixture](replay-evidence.md). Grants, policies and
other catalogue objects depend on the complete native bootstrap, so the two
exports have separate digests. The reviewed classification cohort remains
bound to the 17.6 export.

These checks establish native migration and focused loopback evidence. Full
Compose startup, release updater execution, cross-service flows, retained
upgrade data and complete recovery are still open. The local Docker data root
had zero free bytes. Native executables ran from read-only image filesystems
unpacked into tmpfs to make the database and service checks possible.

## PR #146 CI state

PR [#146](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/pull/146)
merged as `23beda59c296b121d1611eeb2002452375e59844`. The associated
[Actions run](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/actions/runs/48967981725)
was observed `in_progress` (run head `2ee6e71a8733a8927961050f9335d1f20d0714ff`):
Change scope, Code quality, Lint, Build, Formatting and Typecheck succeeded;
Tests and coverage failed with 2 failed files / 2 failed tests and 3,286
passing tests. The two failures were contract-parity checks for
`internal_course_price` and `save_internal_course_prices` in `contract-parity.test.ts` and
`native-operation-documentation.test.ts`.

The job named “Actual isolated selfhost image compatibility” did not reach
self-host validation: its “PR isolated PostgreSQL migration, permissions and
concurrency checks” step failed first. The log shows
`api-surface-db-tests.mjs` failing because documented stable RPC
`internal_course_price` lacked a GET route; its completion step and subsequent
restore/self-host steps were skipped. The distinct failure is a test assertion,
not an ENOSPC incident. This run is not installer acceptance. The initial
observed run state also left both isolated browser acceptance jobs in progress;
therefore no overall final CI conclusion is claimed here. The subsequent
pricing metadata and API-surface test now agree on the documented POST body
contract. This metadata leaves direct PostgREST method enforcement to the
actual gateway and database. The nine runtime documentation checks also pass
after repairing Markdown anchors and adding the approved architecture inventory. The
local Runtime security stage passed in two partitions: 527 existing checks
and 18 Deno enquiry checks. Deno ran with a private temporary directory
mounted at `/tmp` to keep its original narrowly scoped read permissions.

## What the self-host source does establish

The self-host README identifies the production CMS on the purchased
Hostinger KVM1 (4 GiB RAM, 1 CPU, 50 GB disk), based on upstream
`self-hosted/v0.8.4`, with Supabase Cloud excluded. Its compose file pins
PostgreSQL 17.12 and the remaining service images by digest, applies explicit
container memory limits, keeps backend ports internal, and uses persistent
host mounts for PostgreSQL and Storage. This is source/configuration evidence,
not proof that all images fit on this cloud runner or that the installer works
on the KVM1. Production use does not establish 100 GB document capacity, large-file throughput or full installer acceptance.

The existing offline updater tests use temporary/fake hosts; the prior record
reports 85 passing tests. That evidence covers updater policy and filesystem
transitions only. It must not be combined with PostgreSQL fixture evidence to
imply a supported end-to-end installation.

## Practical cloud choices

1. **Preferred: a disposable Linux VM with a dedicated Docker disk.** Use a
   cloud VM with Docker/Compose, at least 8 GiB RAM, and a separate writable
   disk mounted as Docker's data root before pulling images. Start with 100 GB
   of disk to leave room for pinned images, unpacked layers, PostgreSQL, logs,
   and temporary backup/restore fixtures. Record VM image, CPU/RAM, disk size,
   filesystem, Docker/Compose versions, exact image digests, and free space
   before and after the replay. Destroy the VM after retaining sanitized
   receipts. This directly avoids dependence on the exhausted overlay; the
   8 GiB/100 GB values are a conservative starting configuration, not measured
   installer minima.
2. **Alternative: GitHub-hosted Linux runner with measured disk headroom.**
   Hosted runners provide a fresh VM and Docker-capable Linux environment.
   Select a larger runner where available, inspect free disk and memory before
   any pull, and fail closed if the measured space is insufficient. Run the
   full compose installer and acceptance as an explicitly named job. A
   standard runner may be too small for this image set plus restore fixtures;
   the docs state runner specs and disk availability vary by runner type.
   Do not treat PR #146's PostgreSQL fixture job as a substitute.
3. **Not recommended for this full run: the existing KVM1 as the first
   acceptance environment.** It is the intended development target and should
   ultimately receive a separate real-host smoke check, but its 4 GiB RAM and
   50 GB disk are explicitly not capacity acceptance. First establish the
   installer on a disposable roomier VM, then separately measure service
   startup and application limits on the purchased KVM1.

Before a future replay, define whether “full installer” means only database
migrations or the complete self-host stack. For complete acceptance, capture
image pulls, `docker compose up --wait`, service health, exact applied
migration ledger/hashes, Auth/Storage/Realtime readiness, API and application
checks, logs, resource peaks, and teardown/restore status. Use fictional data
and an isolated instance. Do not count the present evidence as a pass.

## References

- [PR #146](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/pull/146)
- [PR #146 Actions run 48967981725](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/actions/runs/48967981725)
- [Hostinger self-host compose](../../../deploy/hostinger/selfhost/compose.yml)
- [Hostinger self-host README](../../../deploy/hostinger/selfhost/README.md)
- [GitHub-hosted runner reference](https://docs.github.com/en/actions/using-github-hosted-runners/about-github-hosted-runners)
- [GitHub larger runners](https://docs.github.com/en/actions/using-github-hosted-runners/using-larger-runners)
- [Docker daemon data directory](https://docs.docker.com/engine/daemon/#daemon-data-directory)
- [Supabase self-hosted Docker guidance](https://supabase.com/docs/guides/self-hosting/docker)

## Windows-hosted Linux acceptance follow-up

A disposable Ubuntu 24.04 guest now has a dedicated 120 GiB virtual disk for
Docker and containerd. The mounted filesystem initially reported 118 GiB
available. The guest uses Docker 29.1.3, Compose 2.40.3, Node 26.13.1 and
age 1.1.1. All inputs are fictional or pinned public releases. The guest
exposes only its SSH forward on the Windows loopback interface.

The default Windows archive initially converted migration SQL bytes to CRLF.
With explicit LF attributes, an archive produced with `core.autocrlf=true`
matches all 772 recorded migration Git blob IDs and SHA-256 digests, the exact
`.node-version` bytes and the Linux launcher. The historical 36-migration
fixture remains an exact byte-for-byte prefix. The attributes do not change
the tracked contents of any SQL file.

The repository generator created isolated credentials, and
`docker compose config --quiet` passed separately for both the self-host
backend and web configurations. The broader validator's first attempt
failed on a null generator subprocess status. It configures a ten-second
timeout but the assertion output did not report the cause of the null
status. Both configuration renders passed on a separate attempt. Full
service startup needs a separate receipt.

The actual updater's read-only `--plan-migrations` accepted the verified,
immutable prerelease packages for `c6619fa` and `c83799ef`. Their archive
and manifest SHA-256 values matched the public release metadata, and the
768 prior migration sources matched their manifest. The plan listed exactly
`20261211100000` and `20261211103000` as pending, both requiring operator
review. It used the older release bytes as offline history. Successful
planning is separate from application against a live fixture ledger, data
retention, rollback and complete recovery.

The Linux updater unit and policy run completed 82 of 85 tests successfully.
The three failures were five-second `--installed` subprocess timeouts. All
three unmodified tests passed in a targeted higher-priority rerun in the
guest. These runs exercise controlled update fixtures, not a live Compose
promotion.

The validator later completed with `--gateway-routing` in the same Linux
guest. It passed 66 route checks against the pinned Envoy container on a
private loopback, including the website enquiry and company integration
routes. The fixture points upstreams to unavailable loopback addresses,
so the assertions establish route selection and denials. Full backend
requests still require the installed Auth, API and application services.

On 2026-12-13 the updater's read-only `--check` returned
`waiting_for_main_release` for current main `26ee25ff`. Its immutable release
tag was unavailable. The older official `811cf5a` to `80748218` release pair
has 765 byte-identical migration sources and matching runtime metadata.
Those packages bind an official installation's public configuration.
A separate invocation of the updater's public-build verifier rejected the
`811cf5a` manifest against the generated fictional environment with
`release_public_configuration_mismatch`. The current release upgrade remains
open, with both release eligibility and a compatible isolated installation
remaining prerequisites.

The Linux guest passed all 82 documentation, candidate-controller and
retained-fixture tests in the pinned source archive at `be43b652` using
Node 26.13.1. The checks cover guarded staging, fixture ownership,
financial witness requirements, exact migration-byte fingerprints and
the controller's local filesystem boundaries. The full Compose upgrade
and the encrypted restore require their separate run receipts.

### Native encrypted recovery fixture

The networkless Linux run of
`node deploy/hostinger/backups/test_complete_restore.mjs` passed using the
reviewed PostgreSQL 17.12 image and real age encryption. It restored and
verified three fictional PostgreSQL databases and eight files, including
the expected recovery and wrong-key checks. The native verification
reported 129,841 ms and a conservative fixture backup age of 361 seconds.
Live-service recovery time and recovery of an installed customer system
are separate acceptance cases.

A networkless repeat from archive commit `af9263433bce884a942e5c6bfaa5ad48dd4cd047`
used the pinned PostgreSQL 17.12 image in an isolated Ubuntu guest with Docker
Compose 2.40.3. It recovered three fictional databases and eight files, verified
the wrong-key rejection, and recorded 73,635 ms of native verification. In the
same guest, two of 63 updater fixture cases exceeded their five-second operator
subprocess timeout. The full Compose upgrade and the release updater with
retained fictional data remain open.

### Windows build verification

The Windows GNU toolchain checked the backend library and the API, worker,
Reader, maintenance and Academy binaries with all features enabled. The
systemd mail credential relay and Academy SBOM generation require Unix.
The full Windows binary check stopped at the H5P asset server's Unix file
identity and open flags. Compose and the supported installer run in the
isolated Linux guest.
