# Database and legacy Supabase interfaces

The original offline source review covered `f06ef63d1867644e9b604d98ca9149ae5b05c62a`. Subsequent database tests ran locally. Retirement of installed routines and external callers remains open. The historical results below do not establish the current state of KVM 1.

## Reproducing the checks

Run these commands from the root of a Git checkout.

```sh
cargo test --locked --manifest-path scripts/revamp/migration-history/Cargo.toml --test database_closeout
scripts/revamp/migration-history/target/debug/migration-history check-sources
scripts/revamp/migration-history/target/debug/migration-history checkout .
```

The historical [Rust test](../../../scripts/revamp/migration-history/tests/database_closeout.rs) ran locally with `rustc --test` and previously built libraries. All three original checks passed. The two tool commands ran separately. `check-sources` examines the commit. `checkout` also verifies the local archive. The current suite includes a fourth check for shared query digests. Repeat the full suite on the final release commit.

| Group | Files | Purpose and remaining dependency |
| --- | ---: | --- |
| `deploy/hostinger/supabase/upstream/` | 7 | Supabase initialization, including roles, Realtime, the pooler, JWT and webhooks. Compare changes with the deployed upstream version. |

`migration-history database-summary` generates the operational report from typed SeaQuery queries in `scripts/revamp/migration-history/src/summary/`. The package builder uses `migration-history capture-plan` to deliver the summary, six named reads, five database cutover checks and the updater queries as `database-queries.json`. Both the builder and consumers check the approved SHA-256 digest of the query bundle.

The version check, reachable database list and both collation checks ran on an isolated PostgreSQL 17 cluster. SeaQuery generates the projections for comparing data and privileges. PostgreSQL returns only sorted SHA-256 row digests to protect confidential columns. The dynamic table query uses two separate `%I` identifiers and `psql` with `\gexec` inside a read-only transaction. `luminovia-maintenance --fingerprint-preflight` verifies the sections and calculates the overall digest.

During an image change the separately approved Rust helper compares the values in process. Older profiles also require this helper. The historical Python updater passed the Compose settings and saved the result. The current checkout contains the [Rust updater](../../../backend/src/bin/updater/orchestrator.rs). Technical table counts still use PostgreSQL catalog functions and `query_to_xml` with quoted identifiers from the catalog. These operations remain in PostgreSQL until their consumers are replaced.

On PostgreSQL 17 the original and generated queries produced identical JSON in both an empty database and a populated database containing partitions, special characters, policies, overloaded routines and per-role settings. The KVM 1 comparison remains open.

The test compares all seven tracked SQL paths and their contents. Its digest covers sorted paths, each followed by a tab, the SHA-256 digest of the LF-normalized content and a newline. Classify every new or changed file before updating the digest. This file check excludes SQL embedded in Rust and installed database objects.

## Archive and version boundary

* `supabase/migration-history.gz` contains executable historical SQL. Comparing paths, Git blob IDs and SHA-256 digests established 784 versions in eight manifests through `20261213161000` at `d9d0bed6`. The path-sensitive SHA-256 digest is `0fb36a6501960888456504782d5cae634b06ce7127e0a1099ab7e91bbe2c3f3b`.
* The additional manifests [e3d94c5a](main-e3d94c5a-migration-additions.tsv) and [0ce87acd](main-0ce87acd-migration-additions.tsv) document `20261213170000` and `20261213180000` from the historical 786-version comparison. The test checks the documented versions and digests. Neither SQL source belongs to the 784-version archive. Determine production state from each installation's ledger.
* Before removing the archive, migrate all consumers, including release packaging and installation verification, to a separately verified data structure. Provide separate evidence for retaining existing data and installing into an isolated empty instance. Removing the archive leaves installed functions intact.

## Retiring legacy callers and RPCs

1. The original review found 11 Edge entry points and 26 TypeScript files with `legacy` in their names. `_shared/service-rpc.ts` and the accounts, course documents, files, lecturer invitations, LTI and mail administration entry points referenced `rpc-client-legacy` directly. The current source test rejects any tracked file under `supabase/functions` and any tracked Python file. Check renamed adapters, dynamic calls and external clients separately.
2. Use the same installation, release and role assignments for each signature. Capture the catalog, effective privileges and dependencies together. Compare them against the reviewed sources with `reconcile_inventory`, `routine_access` and `routine_classification`. Obtain separate evidence for active triggers, policies, scheduled jobs, integrations, older browser clients and direct PostgREST connections. A static search alone cannot authorize removal.
3. Compare authentication, permissions, response format and side effects with the Rust handler for each route. Prevent a second write through Edge or PostgREST when Rust is unavailable. Preserve old write signatures until all affected workers and clients have demonstrably switched. Before changing signed Auth and publication views, review the output of `--refresh-auth-events-views` and `--refresh-publication-views`. Pause the scheduler for the latter. Follow the [projection release procedure](projection-releases.md) for the matching reader and writer.
4. Approve the [public facade](rpc-retirement.md) first and the [private implementation](private-rpc-retirement.md) separately. The 236 entries in `backend/src/bin/reader/retirement_private.pins` record known identities. Local generation of read-only catalog queries succeeded for public `account_me` and private `academy_administration`. Private mode rejected `account_me`. None of that output went to PostgreSQL. Unresolved dependencies block removal. Repeat the catalog and caller review after approved changes.

See the [consumer review](rpc-consumer-evidence.md) and [migration closeout](migration-closeout.md) for further evidence.

## Checking routine privileges locally

The Rust exporter reads roles, schemas and routines through three SeaQuery queries in one read-only transaction. PostgreSQL calculates effective privileges with built-in catalog functions. Rust builds the role matrix, sorts overloads and preserves the report format. Provide the local socket directory and isolated test database name.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_access -- "$PGHOST" "$PGDATABASE" > catalogue-routine-access.json
```

Comparisons against the earlier exporter from `5fd0778` on PostgreSQL 17 were byte-identical in three cases. These covered an empty inventory, two overloads and one procedure with two missing roles, and all three roles with inherited permissions. The installed KVM 1 catalog and external caller mapping remain unverified.

## Direct dependencies in Rust

[`catalogue_dependencies.rs`](../../../backend/examples/catalogue_dependencies.rs) replaces the earlier SQL file. Use the same local test database for comparison with the historical SQL digests.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_dependencies -- "$PGHOST" "$PGDATABASE" > catalogue-dependencies.json
```

## Object catalog, privileges and comparison

The [Rust exporter](../../../backend/examples/catalogue_inventory.rs) uses the same local connection settings and format rules as the other two exporters. Each export runs all queries in one read-only transaction. Keep the same test database unchanged across all three reports.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_inventory -- "$PGHOST" "$PGDATABASE" > catalogue.json
```

On PostgreSQL 17 the complete JSON inventories and dependency reports were byte-identical to the outputs of the two SQL exporters from `538c6ae`.

| Local fixture | Objects | Privilege records | Direct dependencies |
| --- | ---: | ---: | ---: |
| Empty application database | 2 | 1 | 0 |
| Two extensions, aggregate, overloaded routines, partitions and policies | 139 | 100 | 371 |
| 2,700 views | 2,706 | 2,703 | 13,504 |

The comparisons covered global and schema-level default privileges, column permissions, an explicitly empty access list and references to Auth and Storage. The dependency report resolves identical object addresses once in groups of up to 1,024. PostgreSQL supplies native object descriptions. Rust selects, maps and sorts the results. Only cataloged dependencies appear in the report. Review dynamic calls and external processes separately.

Across all three export pairs, `routine_access` confirmed 79 unchanged routines and no changes to direct routine dependencies when all three API roles were present. The negative control with `anon` missing failed as expected. The tool identifies the missing role before checking its empty login attributes.

## Academy export

The [database test](../../../backend/tests/db/academy_offboard.rs) runs the Rust operator with `--offboard-read` and `--offboard-filter`. SeaQuery generates all 17 sections. Fixed psql commands still manage the connection to the database container, opening a read-only transaction and setting timeouts and session options. The operator interpolates no user input.

On an isolated PostgreSQL 17 database with simulated legacy helpers, the parsed JSON sections matched the old fixture and the previous Rust export after excluding the capture time. Four of ten file versions were approved. A pending deletion blocked completion. Testing with the full Supabase migration history in a container and verification on KVM 1 remain open.

## Course document privacy

The [Rust fixture](../../../backend/examples/course_registry_fixture/main.rs) replaces the optional test registry from `a9bf9f0`. That commit retains the earlier provenance evidence and removed SQL extract. Use the helper only in isolated test databases. Historical course actions and authorization checks come from the archived migration baseline.

On PostgreSQL 17 the original 18 groups and then all 22 expanded groups passed. The tests installed the private registries both before and after the course resources. They covered active and withdrawn shares, both orders of concurrent writes, uploads by others, invalid labels, stale versions and duplicate requests. Two concurrent identical requests produced one attachment, one request, one event and one audit entry. The local run redirected the container command to a dedicated PostgreSQL 17 cluster over a Unix socket. It used neither Docker nor the production database.

The historical isolated test command was `node scripts/course-document-privacy-db-tests.mjs`. The current [Rust test](../../../backend/tests/db/course_document_privacy.rs) is `db_course_document_privacy`. SeaQuery generates the tables and parameterized queries. The transport requires psql 16 or newer for `\bind`. Static privilege revocation remains isolated in `schema.rs` because the schema builder lacks privilege statements. Transaction control contains no input values.

## Supabase distribution

The [provenance file](../../../deploy/hostinger/supabase/upstream-provenance.json) records the original digests of all 66 paths from Supabase `self-hosted/v0.8.4`. The Rust `upstream_inventory` test checks 60 tracked files. Two empty placeholders were already absent. The removed demo profile, its reset script and two SQL files belonged to no Luminovia profile. The seven active initializers match the originals byte for byte.

For 15 files with existing differences, the review retrieved the originals from the declared commit and checked their original SHA-256 digests. The eight YAML files had identical parsed structures. The three TypeScript examples produced identical compiler output without comments. The four Markdown files matched after normalizing whitespace and table separators. Local digests are recorded separately. Database scripts must match their original digests exactly.

Package verification checks the file list and actual mounts in generated Compose profiles 4 and 5. With synthetic credentials, `docker compose config` showed seven initializers for profile 4 and only `_supabase.sql`, `jwt.sql`, `realtime.sql` and `roles.sql` for profile 5. Profile 5 requires neither webhook initialization nor the Logflare and Supavisor schemas. The updater removes omitted scripts only when package ownership and digests match. Installed data and schemas remain intact. First boot with the database image remains unverified. Packaging skips a remaining empty development file. Unexpected initializers or a nonempty development file block packaging. The local test starts no production services.

### Updater operations

`backend/src/bin/maintenance/probe_queries.rs` generates queries for the native service and release package. The compatibility path checks collation versions in the controller. The native profile still requires the verified Rust checker. PostgreSQL-specific transaction boundaries and local timeouts remain part of historical script execution. `REINDEX DATABASE` and `ALTER DATABASE … REFRESH COLLATION VERSION` require an explicitly approved database list and a fresh catalog comparison. PostgREST still reloads its schema through `NOTIFY`. Operational SQL and historical replay remain part of the installation path.

### Mixed-profile reset

`reset_dao.rs` generates six operations covering role and session checks, journal, quota, schema refresh, administrator assignment and final verification. The caller inserts only canonical UUIDs into designated fields. The session check uses database query time. The verifier checks the start and expiry times and requires a new login less than five minutes old. One bounded query checks accounts, roles, Storage entries and companies against a common snapshot.

These operations ran against isolated PostgreSQL 17 test tables. The 14 controller tests use temporary directories and simulated system services. No installation was reset. Approval for a native reset without historical migrations remains outstanding.
