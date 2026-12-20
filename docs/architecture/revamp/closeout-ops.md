# Operations tools and release verification

## Release paths

Three Rust entry points share the path checks in `backend/src/bin/common/release_paths.rs`.

| Entry point | Inputs checked |
| --- | --- |
| `luminovia-release-check` | Manifest files and deferred installation paths under the rules of the former `deploy/hostinger/updates/updater.py` |
| `luminovia-maintenance --plan-activation-v2` | Current and previous backend files, excluding the separately published `site/` directory |
| `scripts/revamp/migration-history/src/runtime/owners.rs` | New native and mixed storage packages under the stricter build rules of the former `deploy/hostinger/updates/package.mjs`, alongside the existing component inventory |

The common check limits names to 250 UTF-16 code units and rejects directory traversal, empty path components and private checkout directories. Older backend manifests retain the `.env.example` exception. Packaging rejects any component starting with `.env`, ASCII spaces and control characters. Each reader remains responsible for checking symlinks, file type, size, content and checksum.

## Local evidence

Three standalone Rust tests passed. They cover allowed roots, legacy files, prohibited path components and the length limit with characters occupying one or two UTF-16 code units. A separate local comparison sampled 1,317 paths. All decisions agreed with Python’s `allowed_path` in legacy mode and Node’s `safePath` in packaging mode. The comparison ran both functions in isolation without access to an installation.

```sh
workdir=$(mktemp -d)
rustc +1.100.1 --edition 2024 --test backend/src/bin/common/release_paths.rs -o "$workdir/release-paths"
"$workdir/release-paths"
```

These checks did not cover package installation, recovery, service cutover or live verification on KVM 1.

## Package sources and compatibility

The Rust planner’s `release-inputs` command maps source files to package paths for the `mixed`, `storage-edge` and `native` profiles. Only the mixed profile allows the legacy reset. Native profiles require the Rust monitor at the existing startup path and retain only the entry script and main configuration from the earlier Envoy setup. At this stage of the migration, Node still checked the source files before inclusion and created the archive.

`release-bootstrap ROOT mixed|5` reads from the resolved absolute checkout path. Rust checks each available startup file against the shared SHA-256 requirements and enforces a 64 KiB limit per file. The packager uses the returned contents for both the archive and checksums, so subsequent changes at the source path cannot replace the verified bytes. Profiles 1 through 4 use seven startup scripts. Profile 5 uses four. The planner skips an empty legacy placeholder and rejects unknown files, duplicate paths and missing required files. For profile 5, Rust also compares the packaged updater’s removal lists with the known Edge paths and four checksums of the retired Compose inputs. This check deletes no files.

For new installations and partial verification, `package-history` checks the archive and subsequent individual files in Rust. The packager reads historical files from a private temporary directory and cleans it up even on failure. It uses the verified filenames for individual migrations without scanning the directory again. A local comparison with the previous reader showed identical names, order and bytes for all 784 archive entries.

Local checks passed all 109 Rust migration tool tests, including the isolated PostgreSQL test, and 39 package tests. Installation and comparison with running services on KVM 1 still need separate verification.

## Packaging service files

The Rust planner uses `release-services` to check the complete output of `git ls-tree -r -z` against the service list for the selected Compose profile. It accepts each expected file exactly once as a regular, non-executable blob with a complete object ID. Missing, duplicate or unexpected entries and truncated responses cause rejection before the planner reads any file content. The request limit is 64 KiB including JSON escapes. In this implementation, Node rechecked the approved paths before access and compared the bytes read with the Git object IDs.

Both Rust tests in `artifacts/services.rs` passed. Local comparison with Git and the Node caller matched all 58 files in the standalone profile and all 60 in the transition profile. Both profiles also rejected an incomplete list. Three selected Node package tests covering monitoring, file paths and symlinks passed.

## Release checks for mixed packages

Packages that ship without Rust services also pass through `release-runtime mixed`. The Rust packaging planner checks the staged Compose files, service list, pinned image digests, nine database mounts and approval of the PostgreSQL 17 image. Invalid candidate evidence blocks publication even when manual approval exists.

For isolated upgrade rehearsals, `migration-history maintenance-inventory ROOT [DEST]` reads the verified archive contents and subsequent files once. It uses the same bytes to generate the SHA-256 inventory and, if a destination is specified, a new private rehearsal directory. The caller verifies names and contents before execution. The Rust DAO builds the journal read query with SeaQuery. Before execution, `verify-journal prefix` accepts only a continuous sequence starting at the first source. Afterwards, `verify-journal complete` requires the entire inventory. Both commands check the version, name and complete statement list. The isolated runner writes exactly one unchanged source per version. The final check catches changes during API tests. The storage-only path excludes historical migration execution.

The isolated upgrade rehearsal uses `maintenance-queries` to check readiness of Auth, Storage and the Realtime publication, read database size and journal entries, and compare roles and memberships. `maintenance-replay` builds a transaction for each file with a lock, timeouts and a journal entry. The caller first checks the sources against the inventory. Five historical exceptions without their own transaction boundaries are pinned by filename and SHA-256.

SeaQuery builds the queries, table and write statement. The isolated psql session has no parameter binding, so the journal entry carries the original source encoded as hexadecimal UTF-8 bytes. `journal_dao.rs` retains the fixed schema creation statement because SeaQuery 1.0 lacks a builder for it. `replay.rs` handles transaction boundaries and `SET LOCAL` statements with validated positive, bounded millisecond values. Academy uses the same Rust transaction and journal functions.

Invoking `migration-history academy-upgrade` directly checks the active licence through `luminovia-academy`, the private Compose target through `luminovia-maintenance` and whether access has stopped through the local Docker socket. Source bytes come directly from the licensed Git commit. `academy-release-inventory COMMIT` checks the checkout and emits the inventory without database access. The earlier `--migrate` entry point runs the same Rust checks. The compatibility path requires Rust 1.100.1 and the local Cargo cache for a locked offline build. `academy-upgrade` holds the session lock from the initial target comparison through final verification. Rust checks the Supabase services, installation ID, edition and, for internal databases, ten protected tables. Resumption requires an unchanged, continuous sequence of journal entries. After the last transaction the tool checks the entire journal again and requests a PostgREST reload. Storage-only installations prohibit historical replay.

A local PostgreSQL 17 rehearsal over a Unix socket covered failures, rollback, data transfer and concurrent retries using synthetic migrations. The actual Compose environment, a full upgrade of an existing installation and KVM 1 remain unverified.

For new PostgreSQL images, `migration-history verify-pg-proof` checks evidence before adoption and again before release. The `structure` stage checks the format, checksum and rehearsal details. Release requires either the complete candidate inventory through `candidate` or the pinned baseline of all 784 sources through `installed`. Partial historical evidence is insufficient. Inventory verification alone cannot establish that the data on KVM 1 matches.

The daily workflow builds the verifier from the pinned base commit before downloading candidates or issuing the GitHub App token. It supplies the absolute executable path through `LUMINOVIA_PG_PROOF_VERIFIER`. The program reads standard input and inherits no environment variables. Maintenance may build the verifier on demand with Cargo only for local use when both `GH_TOKEN` and `GITHUB_TOKEN` are absent.

For isolated rehearsals, `migration-history stage-migrations ROOT DEST` writes verified sources into a new directory. `stage-workspace ROOT DEST` also stages the Supabase configuration and templates and requires the verified archive. The command aborts if the archive disappears. It rejects existing destinations and destinations inside the Supabase source tree. On Unix, directories use mode `0700` and files use `0600`. The configuration and individual templates are limited to 1 MiB each, with at most 128 templates totalling 8 MiB.

The local launcher requires the Rust planner and a prefilled Cargo cache (`cargo +1.100.1 fetch --locked --manifest-path scripts/revamp/migration-history/Cargo.toml`). It builds the planner offline from the tools checkout and removes the temporary workspace even when the CLI is interrupted. Local installations with loose files and no archive still run directly in the existing directory. Storage-only installations exclude replay. Startup checks and API documentation use separate Rust commands. `startup-digest ROOT` detects empty files and files containing only comments, then hashes sorted filenames with their unchanged contents. `source-inventory DIRECTORY` fingerprints the ordered version and hash pairs. Both outputs retain the previous format.

The historical M3/M4 JavaScript test helpers invoke the Rust `decode-prefix` command. It verifies the complete compressed archive before emitting a length index and the original bytes. Read commands require neither database access nor replay privileges. After full verification, `source-files DIRECTORY` also returns subsequent files in version order. The course catalogue, Academy fixtures and test databases read the same source set. On Unix the reader prevents following a substituted symlink at the final path component and avoids blocking when opening a FIFO. M3/M4 fixtures retain targeted access to individual loose files with per-file size limits. Node still launched the tools at this stage.

For isolated comparisons of historical development versions, `restore-query summary|upgrade` generates queries with SeaQuery. The session runs read-only at `REPEATABLE READ` isolation. For counts, PostgreSQL returns one marker per table row. `restore-summary [ROOT]` counts them in Rust and, during an upgrade, also compares complete migration journal entries against local sources. Missing, duplicate, out-of-order or mismatched entries and additional statements abort verification. The 4 MiB limit applies to the finished report. The tool processes the input stream one line at a time.

Local comparisons on PostgreSQL 17 produced identical reports for three test states covering 15,000 jobs, changed privileges and enabled row security. The test verified all 5,031,083 bytes of a stream and used local `psql` in place of Docker. The former CLI entry point remains disabled. The full production comparison and Python archive check are pending.

### Full recovery verification

For `backups/restore_complete.mjs`, `verify-recovery-image` compares the inventory from the authenticated archive against the verified PostgreSQL image, installed file inventory and historical prefix. For images requiring verification, `restore-query journal` reads entries line by line. `verify-recovery-journal` checks version, order, statement count and SHA-256. Only the previously approved legacy format allows the proof to be entirely absent.

`restore-isolated-cluster` reads existing database names once and plans creation, ownership, connection limits, privileges, comments and settings for all databases before creating the first one. Database comments come from the shared catalog via `shobj_description`. This cannot recover comments missing from older reports. Rust compares table and function privileges, including defaults, grant options and quoted role names. It reads extension functions and plans how to restore their settings internally. Before applying changes, the plan rechecks extension membership and function identity within the transaction.

Local PostgreSQL 17 tests verified three locale providers, 22 privilege sets, comparison of a journal larger than 4 MiB and rollback of invalid settings for `pgcrypto`. A local adapter substituted `psql` for Docker in the Node invocation. These tests covered neither a complete encrypted restore nor live data. Node still coordinates processes and files. Python inventories and extracts the archive. PostgreSQL tools restore the dumps.

The local GitHub preview uses `migration-history preview-delta COMMIT [PREVIOUS]` from the trusted launcher. Rust reads Git objects from the preview repository in batches, verifies blob IDs and archive contents, then compares names and bytes of existing versions. Changes, deletions and backdated additions abort the comparison. The first installation returns paths and checksums. For new migrations in an existing preview, the output includes reasons for review where needed. The process emits no SQL source and writes no new `migration-sources.json`. The Rust test checks classification of all 784 historical sources against reference results from the previous Python check. This covers the preview. Replacing the production Python updater remains a separate task.

The package build calls `installed-sources` for the installed state. Rust checks build `d9d0bed6`, the optional archive’s Git status and its exact SHA-256 checksum without extracting it. The incremental profile allows only regular files with valid calendar dates and unique versions after the last historical entry. The storage-only profile excludes additional migration files. Local package tests use `fixture` mode only with Git checks disabled.

Daily maintenance uses `verify-installed-proof` for storage-only installations. The prebuilt Rust verifier validates local sources and image proof in one process. The proof still requires the complete verified inventory. The command reads no production database. The JavaScript check for the installed state has been removed. Partial proofs and fresh installations still process historical archive bytes separately.

During a storage-only update, the Rust DAO in `backend/src/bin/maintenance/history_dao.rs` builds the journal query with SeaQuery. The verified candidate binary emits it via `--emit-storage-history` from the isolated environment. The installed controller accepts only bytes matching the pinned SHA-256 digest. It sets read-only mode, the catalog search path and a ten-second timeout for the single psql transaction. `--verify-storage-history` verifies all 784 complete entries. Row 785 indicates an extra entry. A missing command or mismatched hash aborts the update. Any change to the query text therefore requires matching approval in the installed controller before deployment.

On an isolated PostgreSQL 17 instance, the results for the complete archive were byte-identical to those of the previous query. The check rejected a missing row, an extra row, a null value and an array containing two statements. The local test used a Unix socket in place of Docker transport. It did not cover systemd, Docker or installation on KVM 1. The Python updater still checks the mixed legacy profile and manages manual approvals.

For the native storage profile, `luminovia-maintenance --emit-schedule-facts` uses the typed Rust DAO to generate 16 queries covering schedules, triggers and identity privileges. The updater verifies the SHA-256 checksum of the entire output before execution. Review changes to queries and checksum together. Three fixed `SET LOCAL` statements establish the technical context for role checks within the same read-only transaction. `--verify-schedule-sources` computes the checksum of the installed auth function in Rust. The v2 entry point remains available to older installed controllers.

A local comparison on PostgreSQL 17 with synthetic data produced 15 identical result rows after normalizing the function checksum. The check rejected nine invalid inputs. Verify actual service assignments, active consumers and the in-place update on KVM 1 separately.

For full updates in the storage profile, `luminovia-maintenance --emit-database-probes` emits two DAO queries covered by one SHA-256 digest. The size query reads the current database size. The catalog returns the stored and actual collation versions for each database. `--check-database-collations` compares them in Rust. Missing or duplicate entries or more than 4,096 entries abort the update. The updater checks approval and database names before making any changes. Automated maintenance accepts only names containing ASCII letters, digits, hyphens and underscores. The updater reads the catalog again after maintenance. The controller retains the administrative commands `REINDEX DATABASE` and `ALTER DATABASE … REFRESH COLLATION VERSION`. Older profiles that cannot guarantee the maintenance binary is available retain their own queries. The storage profile aborts if a query is missing or changed.

The isolated PostgreSQL 17 test checked the database size and a healthy catalog. Both methods flagged the same purpose-built test database with a collation version mismatch. Simulated calls verified approval and the order of maintenance commands. No maintenance ran on KVM 1.

Activation plan v2 lists selected edge and delivery files separately. The controller checks both lists for completeness before interrupting services and copies checksums from the verified manifest. The new installation journal excludes omitted workers. Separate evidence for locally modified files is retained. Installed controllers can still request v1. Across 128 local comparisons covering 175 paths, both Rust versions and the mixed profile made identical activation decisions.

For deferred files, the Rust planner receives the relative path and the result of the local checksum comparison. A locally modified leftover file alone does not interrupt services. If the original file is restored, Rust schedules a full update. The controller checks the file again before removal. If a new package reintroduces the path and the local contents differ from both versions, the update aborts with `reintroduced_runtime_file_locally_modified`. The operator must reconcile the change before retrying.

`luminovia-release-check --installed-residuals` groups the former Compose file and the sources `logs.sql`, `pooler.sql` and `webhooks.sql` under `compose`. Cleanup applies only to files with installation records in the source tree. Database objects and volumes remain untouched. Earlier updates without recorded checksums provide no retroactive authorization to delete files. Local simulations covered both checksum outcomes for 67 paths. A filesystem test used a modified copy of `logs.sql` and then restored it to verify the sequence.

For storage-only installations, `luminovia-maintenance --check-release-health` checks the new state before release for full updates and after release for all updates. The controller collects the states of the eight to ten expected containers in one Docker call per check. Rust receives only names, status fields and responses to public JWKS and function queries. The controller handles private gateway addresses, transport, HTTP status and byte-for-byte comparison of the home page. Older profiles and checks of previously installed versions retain the existing path.

The Rust monitor checks the public key set and auth reachability in parallel. Both checks must succeed for `auth=ok`. The updater and monitor reject duplicate JSON fields and private key parameters. Local tests used Docker CLI 29.9.2, the compiled Rust verifier and a simulated Docker interface for all four combinations of edge and mail relay. This verifies data transfer. Actual service health and the update on KVM 1 still need separate checks.

For older image proofs, `release-prefix` verifies the exact ordered paths and SHA-256 digests of all 784 migrations and the checksum covering versions and contents. A partial proof requires the authenticated archive. The verifier compares it with the beginning of the package list. The package build can use approved metadata for this comparison only with a complete proof. Independently verify the installed database state on the target host.

In a local test using the repository’s Compose files, the complete archive and approved metadata produced the same ten image entries. Package tests also cover differing startup scripts, missing archives, changes in order and rejection before publication.

## Academy export

The Rust operator `luminovia-academy --offboard` checks the installation and private containers, reads the data and verifies each file’s size and SHA-256 digest. It streams the ZIP directly to `age` and publishes the encrypted archive after successful final verification. The steps `--offboard-read` and `--offboard-filter` are internal. Export requires root privileges on the Linux host, the Docker CLI with Compose and `age`. Export no longer requires Python or Node.

The static Rust client `luminovia-storage-export` runs in the storage container. It uses the existing key through the local interface and transfers stored bytes unchanged, including compressed content. The [operations guide](../../../deploy/academy/OFFBOARDING.md) explains the read-only mount for the maintenance window, how to run the command and how to restore the regular Compose configuration.

## Remaining operational paths

| Task | Current state and requirements for replacement |
| --- | --- |
| Release build | `deploy/hostinger/updates/package.mjs` collects Git files, verifies hashes, launches the Rust planner and builds the archive. Node is still required. Before removing it, compare complete file lists, permissions, manifest values and rejection cases for supported package profiles. |
| Update | `deploy/hostinger/updates/updater.py` handles downloads, verification, locks, file replacement and service switchover. A Rust helper for physical checkpoints requires separate approval. Native activation planning now handles some decisions. Before switching controllers, also test interrupted updates and behavior during active writes. |
| Backup and recovery | `deploy/hostinger/backups/complete_backup.py` and `restore_complete.mjs` remain separate tools. `migration-history recovery-reader` handles pinning, copying, freshness checks and scheduled calls in Rust. The restore rehearsal still uses Node to invoke Docker. `migration-history unpack-complete` verifies and unpacks encrypted backups in Rust using age. The package build generates the query bundle `database-queries.json` with Rust and SeaQuery. The operations tools verify its SHA-256 checksum before execution. Check installed units and their checksum dependencies before removing anything. |
| Monitoring | In native profiles 4 and 5, the native unit launches `luminovia-maintenance --deployment-monitor`. New native packages omit the Python launcher. The updated storage updater uses Rust to check the command loaded by systemd. It removes only the launcher recorded in the installation inventory with a matching checksum. Review the [service switchover](../../../deploy/hostinger/maintenance/deployment-monitor.md#native-monitor-on-kvm-1) before updating. Mixed profiles still include `deployment_monitor.py`. This check did not query the installed service on KVM 1. |
| Reset | `deploy/hostinger/reset-live.py` and its systemd files support older profiles. Storage packages exclude these three paths and `deploy/hostinger/reset-queries.json`. The Rust package build provides database operations for the mixed profile via `migration-history reset-plan`. The Python process checks the SHA-256 digest before first use and uses the same version throughout. The existing procedure still requires the historical migration and the Python process. |

These programs support operations or packaging. Check the installed units and approved manifest to determine which ones run on a particular host.

## Financial data during upgrades

`migration-history candidate-query` generates a catalog check and four read-only financial queries via SeaQuery. For one or two orders, the check reads the commission journal only if the table exists. Query selection depends on the installed schema. This allows the comparison to detect unintended commissions after an update.

`candidate-upgrade-probe.mjs` still orchestrates the isolated test covering login, upload and invoicing. It passes verified UUIDs as separate psql variables and supplies the query on standard input. Duplicate order IDs and commissions assigned to unrelated orders abort the check. On PostgreSQL 17, all eight combinations of empty or populated test tables, order count and journal availability matched the previous results byte for byte. Comparison with KVM 1 is pending.

## Isolated storage file verification

`migration-history verify-storage ARCHIVE INVENTORY [DEST]` checks the local TAR archive against the JSONL file inventory. Without a destination, the command compares names, count and size. With a destination, it also verifies each SHA-256 digest while writing. Only after a complete match does an atomic rename expose the private working directory under its new name. Existing destinations remain intact. Output includes only the file count and total size.

The Rust verifier uses an anonymous local redb index alongside the archive, with a 16 MiB cache and up to 2,048 entries per transaction. This requires write access and free space in the private verification directory. The index contains no application database and is discarded when the process exits. The verifier supports GNU long names and local PAX paths. It rejects links, special files, path traversal, ambiguous metadata, additional payload after the archive ends and duplicate objects. The directory must remain isolated and unchanged during verification.

The controller in `deploy/hostinger/restore-check.mjs` still manages processes. The embedded Python verifiers, SQLite index and separate JavaScript count have been removed. Fetch the new dependencies via `cargo +1.100.1 fetch --locked --manifest-path scripts/revamp/migration-history/Cargo.toml` before offline use. The test with 12,000 synthetic objects ran on Linux. The code includes macOS support, which remains untested here.

## Private database socket

The [Rust helper](../../../deploy/hostinger/finance/native-database.md) checks the optional Unix socket. Four SeaQuery queries run with bound parameters in a read-only transaction. Rust evaluates roles, HBA rules and directory permissions. The updater verifies the independently stored checksum and invokes only `--database-socket --check`. The local PostgreSQL 17 rehearsal checks the catalog and roles. Verify containers, directory permissions and approval on KVM 1 separately.

## PostgreSQL image changes

The [Rust helper](../../../deploy/hostinger/maintenance/README.md) checks the approved query catalog, maintenance lock, stopped services and backup age. It compares databases, roles, privileges, contents and collations with an isolated copy. The controller supplies Compose settings on standard input. For an image change, install the separately verified helper version before maintenance. Skip this step if the image stays the same. A local PostgreSQL 17 rehearsal covering two databases detected an extra role. Tests simulate Docker and verify real directory copies. A complete image change on KVM 1 remains unverified.

## Physical checkpoints during updates

The [transition to version 2](../../../deploy/hostinger/maintenance/README.md#native-checkpoint-handover) requires a separately installed and verified Rust binary. The controller ties approval to the current backup path and maintenance session. Rust checks Docker services, copies and compares data directories and swaps each directory pair individually on failure. Approval consumes the proof. PostgreSQL image change tests also use the service state and backup file checks.

Local tests use real directories and simulated Docker responses. They cover both profiles, failures when stopping services, missing permissions, tampered copies, interruption of a multi-part swap and reuse of old proofs. Verification on KVM 1, including filesystem support, is pending. The existing updater imports `atomic_recovery.py` from the incoming package. The handover requires this file until the installation is confirmed to be running version 2.

## Export before a full update

The approved Rust binary must also respond to `--update-backup-version` with `update-backup-v1`. The controller verifies both capabilities before maintenance. The Rust export uses the same lock and checks for Docker and mounted directories as the physical checkpoint. It checks the database ID, maintenance marker and stopped write services before and after export. It computes checksums as it streams the output. Rust publishes the manifest only after all three processes finish successfully. The Python controller verifies the returned directory name and commit. The previous export remains available for installations awaiting activation. The switchover on KVM 1 and comparison of existing data are still pending.

## Extensions in the isolated test database

`install-restore-extensions` checks versions and installation files against the bundled catalog and sends selected files as a TAR stream. The former JavaScript file for installation and privilege comparison has been removed. JavaScript still orchestrates the full test run for now.

In local tests, the Docker client read container properties from a simulated API. The test compared all 71 archive files with the catalog. A local PostgreSQL 17 instance confirmed the restored setting for `pgcrypto`. Revoking execute privileges afterwards caused the expected abort. The full rehearsal with the Supabase container and comparison with the existing installation on KVM 1 are pending.

## Database recovery in isolated tests

The Rust command `restore-isolated-cluster` handles the database portion of the test run, including roles, memberships, database settings and privileges. It checks the catalog and all open dumps before making the first change. It streams files to `pg_restore` using the same file descriptors. The caller receives only the verification result, database count and extension report. This replaces three separate planning and comparison commands.

The local test used PostgreSQL 17 with three databases, including `template1`, and simulated Docker integration. A truncated second dump prevented even the first role change. With intact dumps, the test verified role assignments, RLS, an extension function setting and all 400 rows of a test table, among other checks. Decryption, full orchestration and verification on KVM 1 still require separate testing.
