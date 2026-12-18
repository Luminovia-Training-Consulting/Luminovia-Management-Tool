# Linux PostgreSQL inventory replay

| Item             | Observed value                                                                                                                                                            |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source commit    | `01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6`                                                                                                                                |
| Migration source | 772 distinct versions. All paths, Git blob IDs and SHA-256 digests matched the three [source manifests](sql-inventory.md#migration-chronology-and-replay-evidence-p1-11). |
| PostgreSQL image | Supabase PostgreSQL `17.6.1.136`, indexed digest `sha256:f371b5f3f2ac0a05703f33d6e6134515fb2498cab708fb948a0aeb7481467c00`                                                |
| Engine and tools | Linux amd64 PostgreSQL 17.6, Node 26.13.1                                                                                                                                 |
| Extensions       | `btree_gist` 1.7, `pg_trgm` 1.6, `pgcrypto` 1.3, `plpgsql` 1.0, `supabase_vault` 0.3.1                                                                                    |
| Fixture          | New local cluster, Unix socket only, isolated network namespace, fictional actors and no production data                                                                  |

The local Docker daemon returned `ENOSPC` on container creation and on the
pinned image pull. The same pinned Supabase image was obtained from the Supabase
ECR mirror and its amd64 filesystem was unpacked into RAM. PostgreSQL ran inside
rootless Bubblewrap with the image filesystem mounted read-only and a separate
private writable fixture mount. A fixture-only SQL adapter called that image's
`psql` with `ON_ERROR_STOP`. [The repository SQL fixture runner](../../../scripts/testing/database.mjs)
applied every migration in filename order to a new database. The successful SQL
trace matched all 772 filenames, including the final version `20261211113100`.
The [machine-readable receipt](replay-evidence.json) pins counts and digests.

This is PostgreSQL fixture evidence. The setup used synthetic Auth tables and
helpers. The Academy suite separately uses synthetic Storage tables and a
PostgreSQL publication. The hosted Auth, Storage, Realtime and API services,
release installer and full end-to-end backup/restore remain separate checks.

## Reconciliation across source and database

| Export                       | Rows or checks                                                                                            | SHA-256                                                            |
| ---------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Catalogue                    | 9,420 objects, 3,139 ACL entries, 2,732 routines                                                          | `601d265a3112921f8d72b0ced94f8f8437d395b74411d2677b88aeb8fb4dc7c1` |
| Dependencies                 | 12,812 direct catalogue edges                                                                             | `b32ba4608099b4140b84f14b4149f9239c6af504d3d200c0fdcf371cc2feaf34` |
| Effective routine privileges | 8,196 EXECUTE checks and six schema USAGE checks                                                          | `883561c547e5403daa2c46cd0e45a93e054ac2b598a4bbbc3ea064a0d24ab0d6` |
| Source                       | 748 candidate calls and 12 Deno entry points                                                              | `d42f8b20f9b9d587ccc0a0529999fe3c4e3fe5925fd761f3e85ead1b5f8b7eba` |
| Reconciliation               | 674 unique-name RPC calls, 21 overloaded-name calls, 44 dynamic-name calls, nine Edge/Realtime candidates | `00da7669386969dd81b4e0b30021cd8a7d7641ce31e0856a2c03033d85f37745` |

The three SQL exports repeated byte-for-byte on the same fixture. All 695 RPC
calls with a literal name matched a public routine name in the catalogue. The
21 overloaded calls span 11 distinct names. Resolve their arguments before
assigning a wire contract. The 44 dynamic RPC calls still need tracing. The
catalogue records 23 direct function-to-function dependencies across the
public/private boundary, 492 trigger-to-function dependencies and 201
policy-to-function dependencies. Routine-body calls and dynamic SQL omitted by
`pg_depend` still need source and runtime review.

`anon` had schema usage in `public` and effective EXECUTE on six public
routines, each an invoker. It lacked private schema USAGE even though five
private routines granted it effective EXECUTE when considered in isolation.
The privilege report does not determine API gateway exposure or whether
particular rows or actions are available to the actor.

## Tests executed against the fixture

| Suite under `scripts/`                  | Confirmed scenarios                                                                                          |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `academy-migrations-db-tests.mjs`       | Readiness, rollback, migration prefix, concurrent retry, retained data and upgrade in both customer editions |
| `jobs-capacity-db-tests.mjs`            | Nine capacity and board checks, including concurrent claims                                                  |
| `jobs-lifecycle-db-tests.mjs`           | Twelve lifecycle checks, including cancellation and invoice serialization                                    |
| `lecturer-role-boundaries-db-tests.mjs` | Role-specific claims, revocation, exact retries, invoicing and company isolation                             |
| `invoice-session-db-tests.mjs`          | Five checks covering evidence locking, invoice eligibility, date validation, payment and review              |
| `accounting-db-tests.mjs`               | Scoped accounting, settlements, currency and export checks                                                   |
| `staff-lecturer-finance-db-tests.mjs`   | Staff and lecturer financial analysis                                                                        |
| `course-assignments-db-tests.mjs`       | Company/course and participant/team boundaries                                                               |
| `course-json-import-db-tests.mjs`       | Exact import retries, safe projections and transactional file binding                                        |

| `job-discovery-db-tests.mjs` | Thirteen discovery scenarios including complete stable pagination, private calendar visibility and role revocation |

All ten suites completed with exit code zero using the repository test files
and fixture initialization logic. The temporary transport accepted only
`docker exec -i <exact fixture name> psql …` from the scripts and forwarded it to
the isolated PostgreSQL socket. No other Docker commands ran through it.

## Marketplace database measurement

The synthetic fixture contained 1,057 published offers and 1,057 sessions.
One authenticated fictional lecturer fetched the newest first page of 50
offers. Measurements used one caller, five warmup executions and 40 measured
executions per overload in the same Linux amd64 PostgreSQL environment. The
cgroup CPU quota was four cores and its memory limit was 16 GiB. Values below
are PostgreSQL `EXPLAIN (ANALYZE, BUFFERS)` execution times in milliseconds.

| Overload                        |     p50 |     p95 |     p99 | First sample shared buffer hits / reads |
| ------------------------------- | ------: | ------: | ------: | --------------------------------------: |
| Legacy full projection          | 1,480.9 | 1,580.6 | 1,597.4 |                              80,610 / 0 |
| Current browser card projection | 1,389.8 | 1,521.3 | 1,805.0 |                              76,473 / 0 |

The table reports the initial fixture measurements. A run of the checked-in
card harness reproduced the result at p50 1,407.2 ms and p95 1,725.6 ms. With
40 samples, p99 is the slowest sample.

An additional nested instrumentation run of the card RPC put roughly 759 ms
in the scan of `private.job_discovery_candidates`, which returned all 1,057
candidates before the ranking and page limit. The limit emitted 51 rows for
the 50-row page plus its continuation check. The original jobs table scan took
about 0.25 ms in that plan. This gives the next optimization a measured starting
point: reduce work before the page limit while preserving visibility, cursor
ordering, urgent offers and quote selection. The measurements do not include
HTTP, browser rendering, concurrent users or other workflows.

Run the repeatable harness against an owned SQL fixture using
`node scripts/revamp/job-discovery-baseline.mjs card` and
`node scripts/revamp/job-discovery-baseline.mjs legacy`.

## Repeat the inventory

Use the repository's isolated PostgreSQL SQL fixture setup documented in
[`pr_check.rs`](../../../backend/src/bin/ci/pr_check.rs) and
[`prepare-database-template.mjs`](../../../scripts/testing/prepare-database-template.mjs).
Point the commands at the disposable migrated template only.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --source-inventory --revision 01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6 > source.json
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_inventory -- "$PGHOST" "$PGDATABASE" > catalogue.json
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_dependencies -- "$PGHOST" "$PGDATABASE" > catalogue-dependencies.json
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_access -- "$PGHOST" "$PGDATABASE" > catalogue-routine-access.json
cargo run --locked --manifest-path backend/Cargo.toml --features revamp-tools --example reconcile_inventory -- --source source.json --catalogue catalogue.json > reconciled.json
```

The recorded dependency and routine-access digests describe the historical SQL
exports. Compare the Rust exports on the same fixture before reusing them.

Catalogue digests bind this exact fixture, including engine configuration, roles
and schema definitions. Compare the digest and investigate any difference before
reusing a classification cohort. Gate G1 stays open pending complete reviewed
responsibilities, dependencies, consumers and classifications in the supported
installation.

## Routine review queue

The [runtime review cohort](reviewed-runtime-cohort.json) binds its 37 entries
to this catalogue. Run the existing validator in discovery mode to list all
unresolved signatures with an assigned owner.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features revamp-tools --example routine_classification -- \
  --catalogue catalogue.json \
  --classifications docs/architecture/revamp/reviewed-runtime-cohort.json \
  --unreviewed-owner 'P1-13 data and security review' > routine-review-queue.json
```

This reports 23 `SQL_KEEP`, 2 `SPLIT` and 2,707 `UNKNOWN`. The last count
includes 12 documented unknowns and 2,695 signatures without any reviewed
record. The default strict command still rejects missing classifications.

## 786-source fixture on PostgreSQL 17.12

The SQL tree at `48e166250b136d5cef1e9c1757f2709171e77a5a` has 786 sources.
The isolated Linux run used Supabase Postgres 17.12.0.000 at
`sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de`,
network disabled and emulated Auth. The repository template initializer
supplied the Auth setup and 784 byte-checked SQL sources to a batched psql
executor. Each file ran after a reconnect with stop-on-error. All 785
completion markers arrived in sequence. A clone received the verified
20261213170000 and 20261213180000 additions. These are catalogue SHA-256
values for that fixture, including the final LF.

| Export | 784 | 786 |
| --- | --- | --- |
| Catalogue | `28b1bcd2cd46db86a8dfbd9351e019c04e8ee5df3759cabae37d304f1f097b02` | `eb8cf18a7a75f989cdd842370bb753668d71a711562194de553cc5eb46a9d335` |
| Dependencies | `6669dc8738d3537ae35d4c16af0c448f961cf4629460ca0527c04866e2af7608` | `242f07d86f59ba8bf1eeaece53563aabeadf91f21e4dd92aebc393508a225ac7` |
| Routine access | `180493c66c4d115da7be4495244ce2df0e8c4feda403931ef126f8940a6c758e` | `73a77c011b5191141aa75db504c058f156ddd0fd8fe0894d73ad47cb561ab642` |

The Rust access comparison from 778 to 786 found nine added and fourteen
changed routines, no removals and 2,723 unchanged. The bounded dependency
export gained fifteen routine edges and lost one. The
[reviewed subset](reviewed-786-cohort.json) covers these 23 signatures
plus five functions on the account API path and thirteen further finance
signatures.
Use the discovery command above with this subset and the 786 catalogue.
It reports 29 SQL_KEEP, nine SPLIT, three RUST_MOVE and 2,705 outside this review. The 715
direct wrapper candidates are leads for inspection. No historical review
was automatically transferred. The strict gate remains open.

The source scan at `783adcabadb236f6ab3ce043eb77f6f753bf3ade` matched the Rust
and JavaScript reconciliation output for all 752 candidates. Of 743 RPC
sites, 676 had a unique public name, 23 an overloaded name and 44 a dynamic
name. Seven Edge invocations and two Realtime channels are outside that join.
These counts do not establish which external clients still call the API.

### Populated upgrade and partial recovery

A test adapter cloned the verified 784 template before running the existing
invoice-history upgrade assertions with the normal actor and upgrade helpers.
Owner and staff summaries, forecast, four table digests, denial of the
lecturer forecast and the staff payment projection passed. A separate clone
held 1,207 synthetic invoices and document metadata. A custom-format data-only
dump restored four payment records into a sibling database containing the
same parent rows. Digests of invoices, payments, documents and document
versions and three reports matched before backup, after restore and after
both additions. The EUR payment projection was 100.05.

The Rust `migration-history checkout ROOT [NEW_DIRECTORY]` command resolved
the same 786 names and bytes from either loose inputs or the reviewed archive
and two additions. Its recovery inventory digest was
`601896e9cbe9f39d6643c8edc9d623ce74ae11269daf68d784a0038b6966fd4a`.
The caller must authenticate the checkout and compare the complete expected
inventory. Stage outside the source Supabase directory.

These checks do not cover the supported Compose installation, full updater,
Storage objects, external traffic or whole-system restoration.


### Rust coverage check and calculation baseline

Run the offline Rust validator from the repository root with the pinned export.

```sh
cargo run --locked --offline --manifest-path backend/Cargo.toml \
  --features revamp-tools --example routine_classification -- \
  --catalogue catalogue.json \
  --classifications docs/architecture/revamp/reviewed-786-cohort.json \
  --unreviewed-owner 'P1-13 data and security review'
```

Omit the owner to require one record per identity. An explicit UNKNOWN
still needs an owner and question. A structurally valid report alone cannot
approve a cutover. Add `--direct-wrapper-candidates` for the optional scalar wrapper preview.
The Rust and JavaScript previews matched after JSON decoding for all 715
candidates. Formatting and key order differ. Actual exposure depends on
permissions and routing. A preview match does not establish a caller.

At `e8cf09cc03de615083c6fbe3b9a729b675e19522`, the expanded calculation
baseline matched all 683 arithmetic, numeric or aggregate candidates among
2,752 active SQL objects in a clone of the 786 fixture. The previous check
matched 553 arithmetic or numeric candidates. These inventories include
views and generated columns and have different scope from the routine list.

A read-only check of the scope normalizer exercised 17 array inputs.
Six returned a canonical set and eleven raised SQLSTATE 22023. The staged
Rust implementation accepts empty input and write-only access as distinct
sets. Actual grants and issuance remain in PostgreSQL, including the
separate nonempty requirement at issuance.
