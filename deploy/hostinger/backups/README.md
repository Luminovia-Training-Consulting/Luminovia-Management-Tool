# Daily complete encrypted recovery sets

## Point-in-time recovery rehearsal

Run `cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- --restore-ops pitr-rehearsal` (or `luminovia-maintenance --restore-ops pitr-rehearsal [--image IMAGE]`) with the reviewed PostgreSQL image already available on a disposable Docker runner. The exercise creates and verifies a physical base backup, archives WAL, then restores to a target between two committed fictional transactions. It checks that an earlier write survived and a later write and deletion were excluded. It runs in its own networkless container and uses no live paths.

The local PostgreSQL 17.12 replay fixture passed this database-only exercise. Live PITR also requires independent WAL retention, a regular physical base backup and recovery of protected configuration and file versions aligned to the chosen database point. The logical backup and off-site reader provide versioned complete snapshots. Use a matching Storage recovery point before reopening access after PITR.

This module backs up the authorised self-hosted development VPS. It is a recovery set of application data, secrets, configuration and software inventories. A provider full-disk snapshot is a separate service; this module does not duplicate the operating system binaries or Docker image layers and does not call a paid storage API.

The daily unit runs at **02:00 UTC**, with a persistent catch-up timer. Operating system maintenance can run at 03:00 UTC after the freshness gate. The controller acquires `/run/lock/luminovia-maintenance.lock` **first**, then `private/updates/updater.lock`, matching the application/OS maintenance order. Do not add a second outer global `flock` to the backup unit. Concurrent maintenance waits rather than changing Docker or data during the backup.

## Recovery coverage and format

Root-owned mode 0700 sets live under `/var/backups/luminovia-complete`; every artifact is mode 0600. A timestamp/UUID directory is complete only after encrypted parts and their SHA-256/lengths pass verification and an atomic directory rename finishes. Partial or unknown sets are never treated as valid retention candidates.

Each set contains:

- `manifest.json`: nonsecret format/completion timestamps and ciphertext checksums/lengths.
- `catalog.json.age`: encrypted database identities/settings/summaries, all original file hashes/modes/owners/groups/links/ACL/xattr metadata, effective PostgreSQL configuration, actual container configuration, package/unit/image inventories and reconstruction exclusions.
- `globals.sql.age`: password-bearing PostgreSQL global role definitions, attributes, memberships and grantors. The role stream goes directly from `pg_dumpall` to age; no plaintext role or database dump file is written on the VPS.
- `database-NNN.dump.age`: a custom-format logical dump of **each connectable database**, currently `postgres`, `_supabase` and `template1`. A raw live PGDATA copy is not a recovery method. Pristine non-connectable `template0` is recreated by the exact PostgreSQL image.
- `files.tar.gz.age`: physical Storage objects, stopped Mailpit data, private server/build/environment/JWT configuration (including the generated disabled `selfhost.env.notification.env`), deployed source/frontend/controller state, PostgreSQL custom/key volume, Caddy TLS/config volumes, explicit PostgreSQL configuration files and host recovery configuration (`/etc`, `/root`, `/home`, `/usr/local`, mail/spool and systemd state).

All noncache persistent Docker volumes from the reviewed two Compose projects are included. The Deno dependency cache is an explicitly reconstructible exclusion; recovery pulls recorded pinned images before accepting uploads. Existing backup directories, update staging/rollback/release caches, source `.git`/`.local`/`node_modules`, desktop recovery identities and recursive backup archives are excluded. User Storage documents, including
archives, are included.

A private catalog records operating system package versions/manual packages, installed units, actual immutable image identities and PostgreSQL configuration. These inventories support reconstruction; they are not a claim that deleted upstream packages/images can always be re-downloaded. Keep the provider full-disk recovery option separate and explicit.

The catalog also embeds the public, checksummed installation SQL/control files in `extension-recovery.json`, with original-image provenance and upstream licenses. The current PostgreSQL 17.12 binary image retains extension versions originally installed by the reviewed 17.6 image: notably `pg_net` 0.20.3 and `supabase_vault` 0.3.1. Recreating extensions from the newer image's defaults would change these versions and even some same-version function definitions. Recovery installs the original
captured installer bytes only in the owned isolated container and replays captured extension-member function settings omitted by `pg_dump`; it does not upgrade or change live extensions. Every restored extension version, function setting and permission must still match the source.

For a future approved PostgreSQL 17 patch image, the encrypted catalog must also embed the actual installed candidate-proof document and exact currently applied migration-source inventory. The explicit desktop recovery witness binds that completed proof to the captured proof/source file hashes, current immutable database pin, container content ID and image RepoDigest. Later application migrations may append to the unchanged proven prefix; every restored current migration source is checked again.
Missing/incomplete evidence, changed history, arbitrary tags and other major versions fail closed. The original explicitly reviewed 17.6/17.12 recovery paths remain supported. These guards do not claim that any future image has already passed a real upgrade test.

## Encryption key boundary

Generate the identity once **on the desktop**, into an ignored private directory:

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --create-recovery-key --directory .local/hostinger/complete-backup-key
```

The helper uses classic X25519 with the official `age-keygen` executable, including Age releases whose default generates a hybrid identity. It refuses root execution, nonignored destinations, key replacement or a mismatched existing recipient. If a previous run left an unsupported identity, preserve it and use a new ignored directory. It prints no key material. `recovery.agekey` and `recipient.txt` have mode 0600; their parent is mode 0700. Preserve an additional independent secure copy of the identity: losing it makes encrypted sets unrecoverable.

**Copy only `recipient.txt` to the VPS** at `/opt/luminovia-portal/private/backups/recipient.txt`, root-owned 0600. Never copy `recovery.agekey` to the server, a release artifact, GitHub Actions or an archive. The VPS stores only the public X25519 recipient. Key rotation requires preserving the old identity for old retained backups.

Daily VPS verification checks successful age producer exits, ciphertext headers, lengths and SHA-256. It cannot decrypt without the off-server identity. A desktop decrypt/restore drill is a separate recorded result; daily ciphertext verification is never labelled a daily restore test.

## Install and first actual acceptance

Install the distribution's official `age` package during coordinated maintenance. The release builder installs the generated `database-queries.json` next to the reviewed maintenance configuration (`deploy/hostinger/backups/`) and the required public `extension-recovery.json`. Capture verifies the query bundle’s exact SHA-256 before maintenance. Verification of existing ciphertext does not need this artifact. A missing or changed file stops capture. No Rust toolchain is required on the VPS.

For a manual release, run the following in a trusted checkout on the build machine. Set `stage` to the operator-owned backups directory of the **inactive** release containing the matching controller. The temporary file and destination must share a filesystem. The final rename publishes only the checked bytes.

```bash
set -eu
stage=/path/to/inactive-release/deploy/hostinger/backups
tmp=$(mktemp "$stage/.database-queries.XXXXXXXX")
trap 'rm -f -- "$tmp"' EXIT
cargo run --quiet --locked --manifest-path scripts/revamp/migration-history/Cargo.toml -- capture-plan > "$tmp"
printf '%s  %s\n' '504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f' "$tmp" | sha256sum --check --status -
chmod 0644 "$tmp"
mv -fT -- "$tmp" "$stage/database-queries.json"
trap - EXIT
```

Transfer and activate the reviewed release together. Do not copy the query from a recovered archive or adjust a failed digest. For desktop recovery from a trusted source checkout, install Cargo and the locked tool dependencies. The helper runs the same command from its own checkout only when the sibling artifact is absent. Both paths verify the digest before unpacking.

For an isolated restore, Rust binds the installer versions and file bytes to the checked-in catalogue. It checks the restore container's UUID label, named test volume, network isolation, port bindings and privilege state, then addresses the container by immutable ID. The installer sends regular files through a tar pipe to Docker. No unpacked installer directory is created on the host. A different catalogue requires explicit review and a rebuilt tool. The Rust verifier compares each complete database report after normalizing only equivalent table and routine grants. The summary query must match the pinned capture plan.

The `restore-isolated-cluster` command now owns the full database replay. It validates the catalogue digest, generated summary query, database metadata, numbered parts, custom archive headers, byte lengths and SHA-256 digests before replay. Keep the unpacked scratch directory private and unmodified for the whole rehearsal. Each open archive streams into its own single-transaction `pg_restore` over standard input. The operator is derived from the isolated container UUID. The final receipt requires all database reports and the roles and memberships to match. A failure invalidates the entire disposable cluster. There is no cross-database transaction.

The complete desktop rehearsal also uses the trusted checkout's Rust planner for image evidence, database metadata, extension settings, ACLs and the streamed journal comparison. Prepare its offline cache with `cargo +1.100.1 fetch --locked --manifest-path scripts/revamp/migration-history/Cargo.toml`. A standalone copy of the JavaScript launcher and query bundle is insufficient. New reports use the shared PostgreSQL catalog for database comments. An older archive cannot supply a comment omitted at capture time.

Before activating the strict systemd sandbox, create the root-owned 0700 directories:

```bash
install -d -m0700 \
  /var/backups/luminovia-complete \
  /opt/luminovia-portal/private/backups \
  /opt/luminovia-portal/private/updates
```

Install the public recipient with mode 0600 and the two provided units under `/etc/systemd/system`. Run `systemd-analyze verify` and `systemctl daemon-reload`. The service executes `/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup --run` directly and acquires both locks internally; `/run/lock` is its explicit writable lock directory.

First run one actual set:

```bash
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup --run
```

The reviewed application writers, Mailpit and Caddy stop briefly while PostgreSQL remains available for logical dumps. The gateway stays running and writes no included application data. Unexpected remaining database clients cause failure. The capture window has a 180-second bound, and a `finally` path resumes exactly the services that were running before it, waits for their health contracts and removes only this run's
maintenance flag. Existing operator maintenance is never overwritten. Failure retains the prior valid backup; a failed resumption leaves maintenance active and records that manual recovery is required.

Copy the **encrypted complete set** to a private desktop directory, verify it there and run:

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- \
  --restore-ops complete \
  --backup .local/hostinger/complete-backups/SET_ID \
  --identity .local/hostinger/complete-backup-key/recovery.agekey
```

The desktop needs age, Docker and the exact recorded reviewed PostgreSQL image. The helper authenticates/decrypts all parts, restores all databases in an owned networkless container with no host ports, and compares password-bearing roles/attributes/memberships/grantors, database ACL/settings, every captured table count/RLS policy/function permission and actual file/config bytes. Source OID 10 remains `supabase_admin`; a separate temporary superuser executes recovery. The PostgreSQL database
itself is retained during the isolated drill because preloaded workers connect to it; schema/data are restored transactionally, and captured database ACL/grantor/settings are replayed only into that owned isolated cluster.

Filesystem contents are actually extracted to private 0700/0600 desktop scratch storage and hash-checked. Original archive owners/groups/modes/links/ACL/xattrs are captured and verified; privileged host ownership/ACLs and absolute symlinks are intentionally not applied on the desktop. No Auth/HTTP services are started against the restored copy. Original runtime secret files and signing/Vault/TLS key bytes are verified without printing them. Owned extraction/container/volume resources are removed
after the drill; a private `desktop-restore-result.json` is atomically replaced only after the native baseline passes. The report records its verification start/end and elapsed milliseconds for decrypt, extraction, PostgreSQL/extension/role and file verification. It also records a conservative backup age measured from the encrypted catalog's `startedAt` (the beginning of capture) through successful verification; this is a freshness observation, not a measured RPO guarantee. Older catalogs without a valid start time remain restorable but report no backup-age evidence (`null`). Report creation, optional migration callback, cleanup, service startup and live traffic are outside the native verification duration. An extraction must create its scratch directory exclusively. If another run has already claimed the same path, its files are preserved. This is not an automatic live disaster restore or an approval to overwrite the VPS.

The Rust planner reads only bounded, private files and checks recovered credentials locally. The read-only psql pipe supplies the five role records and, when requested, three fictional Auth records selected by UUID and email. Plaintext passwords never enter the generated queries. The optional private ledger requires distinct accounts, canonical UUIDs and bcrypt passwords up to 72 bytes. The verifier accepts bcrypt costs 4–14 and SCRAM iteration counts 4,096–1,000,000.

The recovered private environment's database password is checked against all five runtime roles' actual restored SCRAM hashes. When the generated notification environment is present, its service-role key, internal relay username/password and loopback port are compared with the recovered server environment; no credential is printed. A trusted desktop caller may pass the ignored saved fictional-account ledger to verify the three existing Auth bcrypt passwords as well. An imported `inspectRestored`
callback can run a reviewed migration rehearsal only after the independent native baseline passes and its result is saved. There is deliberately no CLI arbitrary SQL/apply mode; callback results do not replace baseline recovery evidence.

After the first actual backup/decrypt/restore acceptance, enable the timer:

```bash
systemctl enable --now luminovia-complete-backup.timer
systemctl list-timers luminovia-complete-backup.timer
```

The initial implementation tests alone do not establish installed daily operation. Record literal first-live results and timer readback in the work log after execution.

## Freshness, retention and monitoring

Read-only gate:

```bash
/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance --complete-backup \
  --check-fresh --max-age-hours 26
```

An OS maintenance `ExecStartPre` can call `--ensure-fresh --max-age-hours 26` **before** obtaining its own global lock. A recent complete, hash-verified set passes. Otherwise the backup controller takes its own locks and checks again so it can reuse a set completed while waiting. It creates a new set if both checks find no usable recent backup. Failure blocks dependent maintenance. Status is `/opt/luminovia-portal/private/backups/state.json`; it contains no secret values. Inspect the service journal/status and the private manifest, without printing environment or role files.

After obtaining both locks, a new backup refuses with `reboot_pending` if `/run/luminovia-reboot-pending` exists. This keeps an approved pending reboot from racing with a new quiescence window; read-only freshness checks remain available.

Retention keeps **up to three** verified complete local sets, adapting to disk use. Before a new capture, the oldest may be pruned only when at least two verified complete sets exist, preserving at least one valid set. Capture also reserves at least **5 GiB** for the operating system/runtime and fails safely when estimated space or the live reserve is insufficient. Unknown/corrupt/partial/external evidence is not silently deleted. This does not make three 10 GiB backups fit a 50 GB VPS. The
future 100 GB document capacity and production retention/off-site recovery plan remain separate sizing work.

A local VPS recovery set is not off-site retention. A manually downloaded desktop set is an off-server copy at that point. A recurring off-site copy requires a separately administered reader and storage destination that remain available independently of the VPS.

### Read-only check of a copied replica

An authorised reader can check a fully copied encrypted set without a decryption key or any write operation:

```bash
/opt/luminovia-recovery/bin/migration-history recovery-reader verify \
  --backup /srv/authorised-reader/complete-backups/SET_ID \
  --manifest-sha256 TRUSTED_SOURCE_MANIFEST_SHA256 \
  --max-age-hours 26
```

Obtain the SHA-256 of the source `manifest.json` through a separately authenticated channel before relying on the copy; never calculate the trust pin from the replica itself. The verifier first pins the exact manifest bytes, then validates every declared encrypted file's name, private permissions, age header, byte length and SHA-256. It requires zoned `startedAt`/`completedAt` evidence in order, rejects future timestamps and exits unsuccessfully if the completion is older than the requested limit (1–48 hours). Success emits `replica_ciphertext_verified`, the pin and observed age, and explicitly reports `decryptionPerformed: false`; no age identity, database, or plaintext is needed.

This proves only that the observed directory matches the trusted manifest and passes ciphertext/freshness checks at that time. It does not establish that the reader is physically or administratively independent, that a scheduled transfer/monitor/alert exists, or that the replica can be decrypted or restored. A successful command must not be reported as a restore or production RPO/RTO test.

### Scheduled copy and native restore on an independent reader

Provision a separate reader with a reviewed checkout at `/opt/luminovia-recovery/source`, Linux, the installed Rust planner, the repository's Node version, `age`, Docker and enough private space for ciphertext, decrypted scratch and the isolated PostgreSQL volume. Restrict its storage and administrative credentials to the reader. A second directory, volume or container on the portal VPS does not satisfy this requirement. Replication only reads the configured source and pin. The native drill needs the separately held age identity and runs a networkless PostgreSQL container without host ports. The VPS does not receive the private age identity.

Build from the reviewed checkout and install the matching planner on both
the source pin issuer and the reader. Install the binary and the matching
unit before restarting a scheduled reader. Keep the installation directories
root-owned and writable only by root. The installed drill uses this same
binary from its read-only checkout. Only the drill still requires Node and Docker.

```bash
cargo +1.100.1 build --release --locked --manifest-path scripts/revamp/migration-history/Cargo.toml --bin migration-history
install -D -o root -g root -m 0755 scripts/revamp/migration-history/target/release/migration-history /opt/luminovia-recovery/bin/migration-history
```

Expose completed source sets to the reader over an authenticated read-only mount or copy them into a trusted staging root using an authenticated transport. Expose only completed directories. Preserve private permissions and map the owner to the reader service account, root with the shipped units. Supply the set ID and SHA-256 from the source through a separately authenticated channel. The pin must be written atomically to the reader's input path only when the corresponding completed source is available. Treat publishing the pin as a trusted write on the reader. An authorised source operator can produce the JSON as follows.

```bash
/opt/luminovia-recovery/bin/migration-history recovery-reader \
  pin --backup /var/backups/luminovia-complete/SET_ID
```

Create the private mode-0700 replica and scratch directories in the unit paths. Store the mode-0600 root-owned reader configuration at `/etc/luminovia-recovery/reader.json`. This example contains paths and a freshness threshold.

```json
{
  "source": "/mnt/luminovia-source/complete-backups",
  "replicas": "/var/lib/luminovia-recovery/replicas",
  "pin": "/etc/luminovia-recovery/latest-source-pin.json",
  "identity": "/etc/luminovia-recovery/keys/recovery.agekey",
  "maxAgeHours": 26
}
```

Create `/opt/luminovia-recovery/source/.local/hostinger` with mode 0700 before using the units. Keep the identity under independent key custody with mode 0600. The value is only needed for a drill. For a replication-only reader, omit `identity` and leave the drill timer disabled. Confirm Docker is available on the drill reader and can access the exact reviewed immutable image referenced by the encrypted catalog. If the read-only source uses a systemd mount unit, order the `@replicate` instance after it with `RequiresMountsFor` in an instance drop-in. Adjust the service's sandbox write paths if the reader uses different replica or scratch locations.

Test both operations by starting the installed reader service instances manually. Check the ciphertext and restore results before enabling the timers.

```bash
systemctl start luminovia-recovery-reader@replicate.service
systemctl start luminovia-recovery-reader@drill.service
systemctl enable --now luminovia-recovery-replication.timer luminovia-recovery-restore.timer
systemctl list-timers 'luminovia-recovery-*'
```

The hourly pull verifies the independently pinned manifest, copies the exact declared ciphertext into private staging, checks lengths and digests, and only then promotes a complete set. A retry of an already verified pin checks the current ciphertext and leaves the set in place. A failed transfer, invalid digest, old pin or disk shortage preserves prior verified sets. The reader reserves 1 GiB when copying and has no automatic deletion policy. Size independent storage for the desired retention and arrange separately administered versioning or immutable retention. Neither the source mount nor its write-capable principal should be able to delete replica history. Re-running the pull on an existing pin checks that set without needing the source mount when the receipt is still present.

The weekly drill checks freshness of the last recorded pinned replica and passes that pin to the native restore, which checks each ciphertext part before decrypting it. It does not depend on the source mount or source pin channel. `verified-replica.json` records ciphertext-only acceptance and `verified-restore.json` records the successful native drill and its encrypted set pin. `last-replicate-attempt.json` and `last-drill-attempt.json` record current outcomes independently of prior success. The service exits unsuccessfully and logs a stable error code on an error. Monitor both systemd instances, stale or absent receipts and an attempt stuck in `running` from a separate observer. A hard interruption can leave an in-progress private directory or an owned isolated Docker resource. Verify the recovery process has stopped and confirm the `org.luminovia.portal.restore-validation` ownership label before removing any resource. Confirm external alert delivery separately.

For a current read-only check on the reader use the following command and alert on its nonzero exit code. This check covers the last accepted pinned ciphertext, while restore monitoring needs the age and status of the drill result separately.

```bash
/opt/luminovia-recovery/bin/migration-history recovery-reader \
  check-fresh --config /etc/luminovia-recovery/reader.json
```

### Recovery capabilities beyond this reader

These sets capture a coordinated logical backup at individual capture times. PostgreSQL point-in-time recovery requires a physical base backup, a continuous WAL archive with independently proven completeness and retention, and a tested recovery target. Consistent application recovery at an arbitrary time also requires versioned Storage object bytes and a tested procedure that binds database metadata to those versions. The current reader does not establish either capability.

The native drill verifies recovered databases, credentials, permissions and archived files in isolation. Full VPS reconstruction still requires a provider-approved clean host, a reviewed OS/service bootstrap, access to the exact packages and images, controlled key and archived file restore, and startup checks of Auth, HTTP, Storage, Realtime and the portal from the resulting host. The scheduled database drill does not exercise that reconstruction or measure live-service RTO.

## Executed implementation checks

The independent reader Rust suite (`cargo test --locked --manifest-path scripts/revamp/migration-history/Cargo.toml`) covers exact replica copy and permissions, rerunning without the source when the pin is unchanged, and rejecting stale pins, altered ciphertext, lower timestamps, insufficient space and overlapping attempts. The three reader unit files passed systemd's static verification, including both UTC timer expressions. Reader installation and external alert delivery require separate verification.

The native backup and restore Rust suite (`cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-maintenance`) covers authenticated tamper rejection, private extraction/traversal guards, no plaintext dump artifacts, adaptive retention, lock contention paths, the pending-reboot guard, future-image proof/source binding, preserving existing maintenance, resuming only previously running services, and replica pin/freshness rejection, alongside desktop witness checks for unchanged-prefix acceptance and rejection of altered/incomplete/mismatched proofs, current files,
restored ledger, container identities, tags and major versions. A real disposable encrypted fixture passed a complete three-database restore, password-bearing roles/grantors and nondefault database ACL/settings/comment, RLS/table counts, secret configuration/key/TLS/mail/object hashes. It also uses genuine legacy extension installers/settings, checks the saved fixture SCRAM password and rejects a wrong password. The fixture contains fictional data and does not replace the actual VPS
backup/restore drill.

The latest native fixture also copied its complete encrypted set into a separate reader directory and passed `--verify-replica` using the source manifest's exact SHA-256 pin obtained before the copy. The fixture's complete decrypt/restore then passed for 3 databases and 8 files (native verification 5,693 ms; catalog-based age 10 seconds). These synthetic results validate the implementation paths only, not recurring replication, physical independence, off-site freshness or production RPO/RTO.

Actual VPS acceptance on 15 November 2026: the self-contained encrypted set completed at **18:41:10 UTC** (20,979,948 ciphertext bytes, 45.8 seconds for the service). Its isolated desktop restore passed at **18:42:32 UTC**, covering three databases, 1,817 physical files/38,090,950 bytes, exact source globals/permissions/settings/extension versions, the embedded original installers, all five runtime database credentials and all three saved fictional Auth passwords. The separate earlier first set
also passed recovery after the legacy-extension gap was identified and fixed. No live database was restored.

The daily timer was then read back as **enabled and active**, next run **16 November at 02:00 UTC**, with successful service exit and the 26-hour freshness gate passing. Daily server verification remains ciphertext-only. Subsequent canonical HTTPS saved-password/account/private-file/admin-denial and WSS revocation checks passed; three existing users/profiles, 14 migrations, one stored private document/object and the 10 GiB/1 GiB quotas were preserved. Detailed encrypted artifacts and safe result
records are retained only in ignored private desktop storage.

The final post-automatic-update schema18set `20261115T201015Z-566a76ede5b4` completed20:10:56.676307UTC,24,991,480 ciphertext bytes / six parts. Its actual native desktop recovery passed20:13:18.322UTC:all 3 databases,1,990 files/48,121,876 bytes, all 5 runtime / 3 saved Auth credentials, exact permissions/function settings/extensions and configuration/keys. All18restored SQLsources and captured deployed files match main bb322746. Original 3 users/profiles/roles,1 private 114-byte
object/document,10/1GiBquotas and22blocks/24sources/22templates remain. Final inspection was SELECT-only; owned container/volume/plaintext cleanup completed. No live restore, Auth/HTTP recovery stack or post-boot disaster reconstruction is claimed by this native drill. The02UTC daily timer was enabled/active at that check. The independent reader instructions above require separate provisioning and acceptance.

```bash
cargo test --locked --manifest-path scripts/revamp/migration-history/Cargo.toml
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-maintenance
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-maintenance -- --restore-ops pitr-rehearsal
```

The full GitHub `verify-selfhost` profile installs the official `age` package and executes the complete fictional encrypted restore before the retained-data/selfhost compatibility run. Its step summary reports the measured native-verification duration and conservative backup age. The fixture checks an incorrect key both before evidence exists and after a successful report: a failed decrypt must neither create nor alter `desktop-restore-result.json`. It also checks that the report is mode 0600 and contains the returned measurement.

Native crypto cases require `age`/`age-keygen`; environment variables `AGE_TEST_BINARY`/`AGE_KEYGEN_TEST_BINARY` can point to independently verified local executables. A skipped crypto test is not acceptance. The fixture uses a synthetic catalog and fictional accounts in owned networkless containers; it does not prove the current off-site copy, a recurring restore timer, restoration of Auth/HTTP services, or production RTO/RPO.

Official references: [age](https://github.com/FiloSottile/age), [PostgreSQL logical dumps](https://www.postgresql.org/docs/17/app-pgdump.html), [cluster globals](https://www.postgresql.org/docs/17/app-pg-dumpall.html), [pg_restore](https://www.postgresql.org/docs/17/app-pgrestore.html).

### Private extraction

The desktop drill calls the Unix Rust planner's `unpack-complete` subcommand.
It requires the age executable and an owned private identity. It checks the
manifest pin when supplied, hashes each opened part, streams authenticated
plaintext to new private files and checks the full archive inventory. Allow
space for independent copies of hard links plus 1 GiB of reserve. Symbolic
links are checked but never created. The caller checks the returned directory
device and inode before using or cleaning up the extracted files.
