# MIG-10 · Data reconciliation on KVM 1

**Open.** The comparison ran locally on two separate PostgreSQL 17.12 test databases and synthetic files. No KVM data was retrieved, transferred or modified.

## Comparison before acceptance

Prepare two authorized, quiescent snapshots for the same business cutoff. Use different database names or separate local Unix sockets and two distinct Storage directories. Independently establish provenance and the common cutoff. If changes continue, reconcile the delta through cutover first. Use only trusted immutable directories. Both datasets must cover the same business scope with comparable schemas.

Run the [Rust verifier](../../../backend/examples/retained_data.rs) from the backend directory. Storage comparison requires Linux with accessible `/proc/self/fd`. The local database connection uses the standard PostgreSQL environment and requires full read privileges. Never pass passwords as arguments.

```sh
cargo run --locked --features finance-db --example retained_data -- \
  "$SOCKET_BEFORE" "$DATABASE_BEFORE" "$STORAGE_BEFORE" \
  "$SOCKET_AFTER" "$DATABASE_AFTER" "$STORAGE_AFTER"
```

The [DAO](../../../backend/examples/retained_data/dao.rs) enumerates tables from the catalog and takes a read-only, repeatable snapshot on each side. `row_security=off` makes restricted queries fail if a policy would hide rows. It grants no additional privileges. The application compares per-record SHA-256 digests covering column names, types, NULLs and binary value lengths. Repeated rows count separately. File checks include relative paths and contents. The report contains table names and counts. It omits row values, file names and credentials.

Each category counts affected groups, such as tables with changed permissions. The report omits role names, function bodies and setting values.

| Output | Scope |
| --- | --- |
| `differing_schemas` | Application schema owners and privileges |
| `differing_columns` | Columns, including those in empty tables, visible order, types, defaults and nullability |
| `differing_sequences` | Definition, owner, last value and call state. Keep sequences idle because their position falls outside the transaction snapshot. |
| `differing_roles` | Role attributes excluding passwords, memberships, global settings and database-specific settings |
| `differing_policies` | Ownership, table, view, sequence and column rights, and row policies including their activation state |
| `differing_routines` | Function and procedure definitions, owners and privileges, user trigger definitions and activation state, and aggregate identities, owners and rights |

The Storage scan opens every path component relative to a pinned file descriptor and rejects links and special files. A second metadata pass detects files replaced or changed after the initial read.

The verifier also reports `source_broken_document_links` and `target_broken_document_links`. Each counts live, clean documents without a clean current version belonging to that document and a matching `portal-clean` object at the version's path. Deleted documents and pending scans are excluded. A legacy snapshot without either document table is accepted for this check only when its Storage inventory is empty. A partial schema or restricted read makes the comparison incomplete.

| Exit code | Meaning |
| --- | --- |
| 0 | All captured metadata, rows and file contents match and both broken-link counts are zero. |
| 1 | Metadata, tables, rows or files differ, or either snapshot contains a broken current document link. A modified row counts as a difference on each side. |
| 2 | Comparison incomplete. Causes include missing permissions, empty core datasets, a link, timeout or more than five million rows or directory entries per side. |

## Limits and follow-up checks

- The comparison covers tables outside system schemas and regular files in the specified directory. Partitions can also appear through their parent table. Changes to binary formats, columns or types can produce differences for logically equivalent records.
- Verify indexes, constraints and other schema objects separately. Also check effective application privileges, Auth login, external storage, links between object metadata and files, and snapshot provenance. Record reviewed mappings and business comparison values for added or removed fields.
- On KVM 1, investigate differences by tenant and primary key inside the protected environment. Check accounts, assignments, files, pending deliveries, journals and monetary values by currency. Full acceptance also requires [installation checks](closeout-install.md) and [runtime checks](migration-closeout.md).

## Local evidence

Two identical fixtures with six tables, seven rows and one file each returned exit code 0. A one-cent difference with unchanged row counts, a missing duplicate profile row and a same-length file with different contents produced exit code 1. The isolated file difference remained detectable after correcting the database. A symbolic link and an effective row policy for the verification role each produced exit code 2.

A second pair of isolated PostgreSQL 17 databases held six tables, four rows, one sequence, one policy, one trigger and one file each. Matching content returned 0. Changes to an empty table, sequence position, database setting, schema privileges, column privileges, policy or trigger activation returned 1 despite identical table rows. A separate run detected changes to execution and sequence privileges, an Auth record and file bytes. Adding a symbolic link returned 2.
