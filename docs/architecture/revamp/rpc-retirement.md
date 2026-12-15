# Review a public RPC retirement batch

The two optional reader modes write text to standard output. Neither mode connects to PostgreSQL. Regular installation, API routing, grants, migrations and trigger definitions are unchanged. Keep plans separate from deployment automation. A plan contains destructive SQL.

## Select the exact scope

Use the reader built from the same reviewed release as the deployed API. Select 1–32 distinct bare names, sorted by ASCII byte order and joined with commas without spaces. Each must match a compiled authenticated `PortalRequest` path at `/rest/v1/rpc/<name>`. Fixed endpoints outside that registry are excluded.

The first command generates read-only SQL. The second runs that catalogue query through an existing trusted operator connection to the intended PostgreSQL 17 database. Confirm the host and database independently, especially on physical clones sharing a system identifier. Use a fresh private directory and stop on any error.

```sh
umask 077
luminovia-reader --retirement-catalogue "$SORTED_RPC_NAMES" > catalogue.sql
psql -X -qAt -v ON_ERROR_STOP=1 -f catalogue.sql > catalogue.json
```

The operator needs existing access to routine metadata and `pg_control_system()`. The query returns one UTF-8 JSON line. It exports no routine bodies, application data, job commands or secrets. It fingerprints all routine metadata, including routines in other schemas, so changes invalidate the review. It checks the incoming dependency graph and searches normalized routine sources for each candidate name, including literal strings and simple concatenations. A text match can be a false positive. Leave it blocked.

A missing or overloaded name blocks the batch. The planner also excludes extension-managed functions, incoming dependencies, unnamed inputs, OUT or variadic parameters, pseudotype results, unsupported input types and languages outside SQL and PL/pgSQL. The function must allow authenticated execution and schema usage, with no anonymous or service-role execution or other non-owner grants. Never alter permissions to qualify a function.

## Record the independent review

Store three distinct, immutable evidence files with the review. For **every** signature, document the following.

1. Record the deployment identity, API and reader hashes, public facade purpose, signature, reverse-proxy cutover, argument and response compatibility, Rust database role and authorization checks, RLS behavior and effects. Verify there is no fallback requiring the facade.
2. Check all remaining consumers, including old clients, external integrations, workers, scheduled tasks, Edge Functions, private routines, policies, triggers, DDL hooks and dynamically constructed references. Include other database connections and jobs outside the target database. A source scan cannot establish that dynamic calls are absent. Exclude every unresolved candidate. Freeze DDL, role, caller and routing changes for the approval window.
3. Identify the reviewed recovery procedure and matching release artifacts that restore the exact facade signatures, owners and grants. Confirm the recovery path before approving removal.

The planner checks hash syntax and mandatory attestations. It cannot authenticate the reviewer or inspect external evidence. Obtain the manifest SHA-256 from the independent immutable approval record. Computing a new pin from a mutable local file discards that trust boundary.

Prepare a UTF-8 JSON object with exactly these fields. Replace placeholders, embed the complete catalogue object, use integer Unix seconds and set each decision to true only after verification. The example deliberately fails closed.

```json
{
  "format": 1,
  "catalogue": {},
  "catalogue_sha256": "<catalogue JSON bytes excluding one trailing LF>",
  "reviewer": "<review identity>",
  "reviewed_at_epoch": 0,
  "expires_at_epoch": 0,
  "deployment_evidence_sha256": "<deployment record digest>",
  "caller_audit_sha256": "<caller audit digest>",
  "recovery_evidence_sha256": "<recovery record digest>",
  "public_postgrest_facades_only": false,
  "rust_routes_and_roles_verified": false,
  "no_unported_clients_or_fallbacks": false,
  "no_cron_edge_private_or_policy_callers": false,
  "no_string_or_dynamic_callers": false,
  "ddl_and_caller_changes_frozen": false,
  "approve_restrict_only": false
}
```

Use lowercase hexadecimal SHA-256 values. The manifest pin covers every byte, including any final newline. Both input files must be ordinary files up to 128 KiB. Reviews expire within 24 hours. Any mismatch or change requires a fresh review.

## Generate a plan for inspection

Re-export the catalogue to a new file from the same target before planning. Preserve the exact PostgreSQL JSON bytes. Do not pretty-print the catalogue.

```sh
psql -X -qAt -v ON_ERROR_STOP=1 -f catalogue.sql > current.json
luminovia-reader --retirement-plan current.json review.json "$APPROVED_MANIFEST_SHA256" > review-plan.sql
```

Stop here for inspection. Never pipe this output directly to a database. Any later execution is a separately authorized operation. The script requires the independent pin in the psql variable `approved_retirement_sha256`. It requests a non-waiting share-row-exclusive lock on `pg_catalog.pg_proc`, checks database time and recomputes the full catalogue digest in the transaction. This lock can briefly block concurrent routine DDL. It cannot freeze external callers, unrelated DDL or routing. Keep the reviewed change freeze in effect. A missing privilege, lock conflict, changed catalogue or expired review aborts the transaction. The script contains one fully qualified `DROP FUNCTION … RESTRICT` statement for the complete batch and commits only on success. Never bypass a failed check or substitute cascading deletion.

## Inventory before choosing a batch

Use the deployed reader and an approved PostgreSQL 17 operator connection.
Run in a private shell with pipeline failure propagation. The first command
emits only read-only catalogue queries. Keep the stream private.

```bash
set -o pipefail
umask 077
luminovia-reader --retirement-inventory |
  psql -XqAt -v ON_ERROR_STOP=1 |
  luminovia-reader --retirement-queue > review-queue.json
```

Discard the result on any failure. Generate and consume the version 2
stream with the same reader build. PostgreSQL returns ordered fingerprints
and per-routine metadata from one read-only snapshot. Routine bodies and
grant lists stay on the host. Rust checks the installation and registry,
accounts for each application OID exactly once, hashes the complete ordered
set, detects overloads and compares private definitions with the compiled
baseline. An incomplete stream or a stale reader stops the operation.
The review queue keeps its existing JSON format. It cannot replace a fresh
catalogue and does not authorize removal.

* `review_batches` groups names for the existing catalogue commands. The
  names still require independent evidence and approval. Never pipe this
  report to a DDL interpreter or use it as the approval manifest.
* `blocked` records dependencies, source references, ACL restrictions,
  overloads and other exclusions. A public entry also blocks removal of
  the matching private routine.
* `absent` includes Rust routes that have no SQL counterpart. Absence alone
  proves neither successful migration nor historical installation.
* `outside_review_scope` lists remaining SQL and PL/pgSQL names outside
  the corresponding route or pin set. It includes infrastructure, access
  policies, extension routines and integrity triggers. Keep these intact
  until individually classified.

Repeat the inventory after each approved change. A change to routine
metadata invalidates the previous catalogue, including other batches.

The registry digest covers the dedicated finance, import, framework,
delivery, work and editor routes as well as the shared request dispatcher.
Collect fresh evidence for reviews made against the older partial registry.
An authenticated Rust route is only the first eligibility condition.

## Measure remaining routines

Pipe the same raw inventory into `luminovia-reader --retirement-status` for a
compact report without routine names. The reader validates the complete input
before emitting counts. Compare the registry and routine-set fingerprints
with the review queue to confirm that both describe the same snapshot.

Each registered name is absent, awaiting independent review or blocked.
Blocking reasons may overlap. Outside the registry, counts refer to individual
SQL and PL/pgSQL routines, including overloads and trigger functions. These
may include infrastructure and access controls. The report grants no approval
and does not prove that a production installation uses native routes.

## Inspect installed trigger bindings

Use the same trusted PostgreSQL 17 operator connection as for the routine
inventory. Keep the report private. This pipeline emits no DDL.

```sh
set -o pipefail
luminovia-reader --trigger-inventory |
  psql -X -qAt -v ON_ERROR_STOP=1 |
  luminovia-reader --trigger-status
```

The first command emits a read-only query. The database supplies two
ordered streams in one repeatable-read transaction. The first enumerates
trigger OIDs independently of the function joins. The second returns
binding metadata and definition hashes. Source text, trigger arguments,
profile records and course data stay on the server. Rust rejects mismatched
registries, unexpected PostgreSQL versions, incomplete streams, duplicate
objects, and captures above 16 MiB or 32,768 bindings.

The report covers non-internal table and view triggers in public, private,
auth and storage. It excludes event triggers. Its registry uses the same
function fingerprints as the installers for job effects, course webhooks,
claims and commission, capacity, calendar, learning history, activity,
course and publication notices, attendance synchronization, completion
branding, course template ownership and topic validation.
The snapshot digest includes the database identity and registry. Compare
snapshots only for the same installation and reader revision.

| State | Meaning |
| --- | --- |
| missing | The expected table and trigger name were absent. This can include optional modules. |
| unclassified | The binding has no entry in this registry. It may belong to Supabase or to an integrity control. |
| function_changed | The function schema, name or definition digest differs from the installer. |
| nonstandard_mode | The expected function is present, but the trigger is disabled, replica-only or always enabled. |
| conditional | The function matches, the trigger uses the ordinary firing mode, and a WHEN clause exists. |
| unconditional | The function matches in ordinary firing mode and has no WHEN clause. |

The trigger digest is for comparing captures. A WHEN clause alone does
not prove a Rust handoff. Inspect the exact predicate, caller identities,
nested writes and installed routes before considering any retirement.
No status grants approval to disable a trigger or remove a function.
