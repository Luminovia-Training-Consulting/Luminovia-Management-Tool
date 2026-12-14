# Review a private business RPC retirement

These optional operator modes print SQL to stdout. Neither connects to a database. Keep their output outside the normal installer, migrations and deployment jobs. A plan contains destructive SQL. The public RPC planner has its own [review process](rpc-retirement.md).

## Establish eligibility

Retire the public facade separately first. Use the reviewed reader built alongside the deployed Rust API. The compiled `backend/src/bin/reader/retirement_private.pins` list covers a bounded subset of business RPC implementations. Its pipe-separated columns hold the bare private name, space-separated PostgreSQL input type OIDs and a lowercase SHA-256 digest of the UTF-8 bytes of `pg_get_functiondef` under the catalogue settings. These pins come from the PostgreSQL 17 migration baseline. A pin establishes identity only. Any change to that list requires a separate source review and rebuild. Never generate replacement pins from an unreviewed deployment to clear a mismatch.

Select 1–16 distinct bare names from the list, sorted by ASCII byte order and joined with commas without spaces. Each must still have a compiled authenticated Rust route. The matching private function must be unique, owned by postgres, security definer and written in SQL or PL/pgSQL. Only the owner and an optional non-grantable authenticated execute grant are allowed. Anonymous and service-role execution block removal. Leave permissions untouched. Exclude all shared helpers, authorization, integrity or policy functions and any routine still connected to a client, trigger, worker or writer.

Use a new private directory and a trusted operator connection with existing access to routine metadata and `pg_control_system()`. Verify the PostgreSQL 17 host and database independently, including whether the target is a physical clone. Stop on any error.

```sh
umask 077
luminovia-reader --private-retirement-catalogue "$SORTED_NAMES" > private-catalogue.sql
psql -X -qAt -v ON_ERROR_STOP=1 -f private-catalogue.sql > private-catalogue.json
```

The query returns one UTF-8 JSON line without routine bodies or application data. Require a matching row for every name and all six eligibility flags true. Incoming dependencies, nonordinary ownership dependencies, same-name public routines and normalized source references from other routines in any schema block a batch. This includes references by another candidate. Review the caller first and collect a fresh catalogue after any removal. Leave false positives and cycles blocked. A missing dependency record cannot rule out dynamically generated references.

## Record an independent review

Keep three distinct immutable evidence records. Identify every selected signature in each record.

1. Verify the deployed release, reader and API hashes, matching Rust request and response behavior, database roles, permissions, transaction effects, removal of public wrappers and absence of routing fallbacks.
2. Check the actual function body and its role. Exclude security, integrity and access enforcement functions. Review scheduled jobs, old clients, external systems, Edge Functions, workers, dynamic SQL, policies, triggers, migration and restore scripts, DDL hooks and long-running sessions. Verify no remaining direct calls through an authenticated grant. Freeze caller, role, DDL and routing changes for the approval window.
3. Identify the verified recovery procedure and exact restoration artifacts, including definitions, owners, grants and required public facades.

Use the following exact manifest shape. Embed the complete catalogue object. Use lower-case hexadecimal SHA-256 values and integer Unix seconds. The window must be at most four hours. Change the decisions only after verification. Both JSON files must be ordinary files up to 128 KiB each.

```json
{
  "format": 2,
  "catalogue": {},
  "catalogue_sha256": "<catalogue bytes excluding one trailing LF>",
  "reviewer": "<review identity>",
  "reviewed_at_epoch": 0,
  "expires_at_epoch": 0,
  "deployment_evidence_sha256": "<deployment record digest>",
  "caller_audit_sha256": "<caller audit digest>",
  "recovery_evidence_sha256": "<recovery record digest>",
  "private_business_implementations_only": false,
  "public_facades_retired": false,
  "rust_routes_and_roles_verified": false,
  "no_access_authorization_or_integrity_role": false,
  "no_clients_workers_cron_edge_or_fallbacks": false,
  "no_sql_dynamic_or_policy_callers": false,
  "ddl_and_caller_changes_frozen": false,
  "approve_restrict_only": false
}
```

The reader cannot authenticate the reviewer or inspect the evidence. Obtain the complete manifest digest, including any final newline, from the independent approval record. Keep the original catalogue unchanged. Export the same target again before preparing the plan.

```sh
psql -X -qAt -v ON_ERROR_STOP=1 -f private-catalogue.sql > private-current.json
luminovia-reader --private-retirement-plan private-current.json private-review.json "$APPROVED_PRIVATE_MANIFEST_SHA256" > private-plan.sql
```

Inspect the complete output and stop here. Never pipe this command into PostgreSQL. Any execution requires separate authorization, a fresh psql session and the independent manifest digest in the psql variable `approved_private_retirement_sha256`. Keep the freeze in effect. The script requests a non-waiting share-row-exclusive lock on pg_proc and rechecks the database identity, time, routine metadata snapshot and all eligibility facts. The lock can block concurrent routine DDL. It cannot prevent external caller changes. The transaction has a 60-second timeout and one fully qualified DROP FUNCTION statement with RESTRICT for the whole batch. A stale snapshot, expired review, missing privilege or conflicting lock requires stopping and reviewing again. Never bypass a failed check or enable cascading deletion.

## Finance scope

The reviewed identity list includes individual billing, reviewed-series,
settlement, expense, pricing and lecturer-report endpoints from the migration
baseline. Each entry still requires an exact definition match on the host.
In particular, an approved public removal does not authorise the matching
private implementation. Preserve the invoice writer guards and independently
check accounting exports, webhook consumers and the invoice approval paths.
Overloaded forecasts, shared permission checks, worker credentials and
trigger functions remain outside this group.

## Academy scope

The Academy entries cover 31 PostgreSQL 17 identities with matching public
signatures and registered Rust routes. Course reads, enrolment and teaching
commands live under `backend/src/invoice_repository/academy`. Profile,
upload, draft, invitation and subscription commands also use the Rust
repositories. Check the [route flags](native-api.md) for each operation.

Keep the shared implementations of `academy_draft_schedule`,
`academy_learning_action` and `academy_member_roles` outside this cohort.
Other private routines call them. A matching name on a view, for example
the organisation creation write projection, does not identify a function.
The review must retain those relations and their write permissions. A new
pin set invalidates earlier inventory and approval digests. Collect fresh
evidence for the deployed version before planning any removal.
