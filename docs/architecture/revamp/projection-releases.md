# Rust projection releases on KVM 1

An empty migration queue does not imply an unchanged database. The native installer can replace views, refresh grants and update guarded triggers. Review its emitted owner transactions on an isolated installation with the same roles, extension versions, policies and enabled workers. Keep the migration ledger and existing data intact. No projection refresh constitutes permission to retire RPCs, change an issuer, reissue a pin or introduce a migration outside the release process.

## Package and controller compatibility

* The release workflow uses `PORTAL_RUST_PACKAGE=1` to build the locked x86-64 GNU binaries and service templates from the verified commit. It puts the [reader inventory](../../../backend/src/bin/reader/projection-inventory.json) in `deploy/hostinger/rust/build.json` under `projections`. The same inventory is available offline through `luminovia-reader --projection-inventory`. It contains no login names, secrets or host approvals. Compare it with the verified reader inventory and derive login arguments from approved local configuration.
* The host uses `PORTAL_RUST_RUNTIME=1` in `private/selfhost.env` only after initial provisioning. The [strict routing profile](native-only-preflight.md) additionally requires `PORTAL_RUST_NATIVE_ONLY=1` in `private/web.env`. Packaging neither selects a profile nor starts a service. The updater requires the published release identity even for a local native archive. A non-native package cannot refresh a managed native installation.

**Historical controller compatibility.** The following constraints apply to legacy controllers that invoke the reader. Verify the installed version separately.

* The older five-binary controller installs the new controller **after** successful activation. It still invokes the candidate reader using its existing arguments. The compatibility checks therefore run in the reader's own owner transactions. The five systemd paths and their inventory remain unchanged. The optional Auth binary has a separate record and mount. Upgrade a controller that cannot supervise an existing service in a separate approved maintenance window before allowing it to manage that service. Do not disable a running issuer to bootstrap an update.
* A controller aware of this inventory refuses a missing inventory when refreshing identity, deletion or removal. A package with an unknown inventory is rejected. An older five-binary package without inventory remains eligible for hosts using none of these selectors, subject to the other checks. A fenced rollback restores the previous runtime and database together. Never substitute a downgrade package for that checkpoint.

## Installation order

The [repository updater](../../../backend/src/bin/updater/orchestrator.rs) does not install these projections. Keep automatic updates disabled until a rehearsed host controller can apply them before API startup. Follow the [Rust migration guide](../../../deploy/hostinger/MIGRATION_RUST_ONLY.md) with traffic fenced. Only refresh provisioned families. Uppercase placeholders below denote separate database logins except where reuse is explicit.

Run the verified reader without host credentials or network access. For individual selectors, check generation succeeded and review the SQL before applying it as the database owner with `psql -X -v ON_ERROR_STOP=1`. The optional [`--refresh-plan` renderer](../../../backend/src/bin/reader/refresh_plan.rs) accepts a JSON array of argument arrays on standard input (up to 4,096 bytes). Start with `["READER","COMMAND"]` or `["READER"]`, then supply selector/login pairs in inventory order. Omit operator-only selectors. Capture all output (up to 32 MiB), check the exit status and verify one complete NUL-terminated script per step before applying any. Never pipe this framed output directly to psql. Run each decoded script in its own session. An error may leave earlier transactions committed.

| Order | Selector | Scope and approval |
| --- | --- | --- |
| 1 | `READER [COMMAND]` | Shared projections first. The optional command argument adds write projections, audit and event guards. |
| 2 | `--chat-keys CHAT`, `--calendar CALENDAR` | Refresh dedicated chat keys and private calendar access where configured. |
| 3 | `--deletion-all REVIEW` | Review, handover and audit projections for standalone review. Skip this invocation with a managed removal executor. A paired database also guards the generic selector itself. |
| 4 | `--mail-writer COMMAND` | Mail settings require the same command login as step 1. |
| 5 | `--entry-worker`, `--files-worker`, `--identity-worker`, `--integration-worker`, `--launch-worker` | Each takes one dedicated login. Files includes billing and scan completion. Platform reuses reader and command projections and has no additional selector. |
| 6 | `--mail-worker`, `--webhook-worker` | Each takes its own previously provisioned login. Maintenance, publication and alert timers keep their own opt-ins. |

## Preserved operator decisions

Before switching to the typed worker statements, refresh the reader and
mail projections, including consent and assignment signatures. On installations
already using optional profile provisioning with only the previous digest,
review and apply owner output from `luminovia-reader --identity-worker-profiles LOGIN`
before managed refresh. Leave disabled installations disabled. For installed
auth-event and publication timers review and apply the owner output from
`luminovia-maintenance --refresh-auth-events-views` and
`luminovia-maintenance --refresh-publication-views` respectively before restarting
the workers. These commands print definitions and do not apply them.

The generic identity refresh compares PostgreSQL's canonical view definitions for the configured login in the same transaction. A fresh or pre-profile installation starts with profile creation off. Active profile creation requires both the preceding and the typed initialization statement digests, guarded preference triggers and existing insert grants. Inconsistent state aborts the update. Use `--identity-worker-profiles LOGIN` only for separately reviewed provisioning and `--identity-worker-no-profiles LOGIN` only for an explicit shutdown of this feature. Neither command belongs to the update plan. The normal signup hook and the existing profile rows remain in place.

With [native removal](edge-removal.md), a standalone review refresh would overwrite execution-specific branches. Keep the reviewer, executor, Storage policy and any account additions under one operator approval. Validate the reviewer login and skip its standalone refresh. Older controllers invoking the generic selector against a paired database leave that pair untouched. For a separately approved rebuild, first fence and drain requests and reconcile all pending receipts. Use `--deletion-review-only REVIEW` to explicitly rebuild standalone review, followed by the approved executor and matching Storage installer if retaining execution. This reset alone does not revoke all executor permissions. Keep traffic closed until grants, guards and the independently reviewed policy digest match the intended profile. Never use automatic retries to transfer an operation.

## Activation and recovery

1. Verify the published manifest, installed settings and candidate configuration. A changed Rust artifact or runtime file requires a full update even with zero migrations. An unchanged runtime on the site/controller path skips DDL and process replacement.
2. Under the maintenance lock close public traffic, stop writers and supervised units, take the private backup and establish the physical checkpoint. Copy verified runtime files and reconcile the database. Pending migrations remain subject to their own gates before the projection plan runs.
3. Install the matching projections before starting services. On a reader and command installation, generate the read-only verification SQL with `luminovia-reader --check-cutover READER_LOGIN COMMAND_LOGIN` and execute it as the schema owner with `psql -X -v ON_ERROR_STOP=1`. Require both commands to succeed. Verify optional worker grants separately and test actual role access. Only then start the native services. The removal worker validates the provisioned fence, identity and Storage access before binding. Its listener must belong to the expected service PID. Changing a covered trigger, view or policy can invalidate the existing digest even in a migration-free release. A mismatch blocks readiness. The updater never computes or saves a replacement approval.
4. Recreate backend services and the optional Auth bridge, run private health checks, recheck the supervised removal listener and restart selected timers before opening traffic. Promote the controller only after public health passes.
5. On failure before reopening, use the existing fenced checkpoint recovery. After admitting writes keep the maintenance fence closed for forward recovery. Never rewind admitted writes, retry account effects or change an operator-managed gate as a repair shortcut.

## Ordered refresh

The reader schedules registered private views by dependency and retains declaration order when dependencies allow. Duplicate registered read or command names, identifiers beyond the PostgreSQL name limit and cycles abort the installer. Always require a successful generator exit before supplying the complete transaction to psql. Refresh the reader and writer as one fenced change with their matching binaries. Legacy change, series, correction and target label views lose their direct grants when the new shapes are installed. This keeps existing stored data and dependent objects intact.

For installations with account removal enabled, renew the reviewed removal views and fence pin under the separate operator procedure before starting new binaries. Review and execution now retrieve only the authorized target's creation instant from Auth. They derive the existing identity digest in Rust, using the same function as the isolated GoTrue bridge. The legacy fingerprint column deliberately cannot approve a present identity. No direct Auth table privileges are granted.

## Administration journal

Keep the command projections and API on the same revision. The compiled
audit statement signatures now bind the approved Academy setup keys as a
separate text array. The source views no longer grant the authenticated role
read access to audit payloads. Rust keeps the original field order in the
private record and emits sorted, unique field names to the activity feed.
The journal view constrains that column to the allowed keys and action.
Reinstall the command projections while writes are fenced before admitting
traffic to this revision. Historical records require no rewrite.

### Lecturer invoice lines

Install the matching writer projections before retiring invoice routines. The
reader pins the original active-line trigger, including its function digest.
Rust compares the locked claim or approval with the actual invoice amount,
credit, due date, currency and interim status. It binds the invoice only after
all lines pass. The native path requires a serializable writer transaction,
a matching submission or review route and the exact compiled line statement.
Existing writers and nested changes retain their original checks. The
immutable snapshot, amendment, internal billing and deletion guards stay in
place. No application update removes those guards.


## Lesson signature timing

Refresh the reader with the matching API while requests are fenced. The
`att_lessons.signable` column records eligibility for the actor, claim and
course. Rust uses a single microsecond cutoff for list pagination and detail
responses. It withholds unsigned future sessions and checks the end time
again after taking the claim and session locks when signing. The write view
independently rejects an early insert. The column layout is unchanged.
