# Backend revamp status

Reference revision: `9823c5aab6588d2a4e63e4ae0161b5288ab27e52` (2026-12-11).

The Rust programme branch starts with a reviewed discovery handoff. The reference
retains the existing application stack and released migration history.

## Phase gates

| Gate                              | State          | Evidence still needed                                                                                                                                  |
| --------------------------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| G0 — Reference and governance     | Open           | Isolated Linux verification, the representative fixture baseline and performance evidence.                                                             |
| G1 — Inventory and classification | Open           | A replayed Supabase/PostgreSQL catalogue, complete inventories and classifications, and an independently reconciled responsibility and dependency map. |
| G2 — Behavioural contracts        | Waiting for G1 | Begin characterization against the accepted inventory and security boundaries.                                                                         |

## Verified preparation

Both technical leads reviewed their ten read-only work packages. The coordinator
checked the model assignments, parent relationships, package coverage, and the
existence of the source anchors across 46 files at the reference revision.
The label `reviewed` in [tasks.json](tasks.json) applies to the preparation brief.
The proposed tests and open questions travel with each package.

[The migration source manifest](migration-sources.tsv) records the version, path,
Git blob ID and SHA-256 of every tracked SQL migration at the reference revision.
It covers 766 files with unique migration versions. Hashes were calculated from
raw Git blobs so Windows line-ending conversion cannot change the baseline.

## Outstanding Phase 1 acceptance

| Evidence                                                     | Status                                                                                                                      | Work packages              |
| ------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| Application surface, consumers and business responsibilities | Initial source anchors reviewed. Complete the operation and consumer inventory.                                             | P1-01–10                   |
| Released migration chronology and integrity                  | Source bytes and version identifiers recorded. Verify installer order, ledger, data changes, dependencies and supersession. | P1-11, P1-20               |
| Supported installer replay on disposable infrastructure      | Pending. Record exact PostgreSQL and Supabase versions, image digests, extension versions and resulting ledger.             | P1-11, P1-19, P1-20        |
| Active schema, RPCs, triggers, reference data and indexes    | Pending replay and catalogue extraction.                                                                                    | P1-12, P1-13, P1-15, P1-16 |
| Effective roles, grants, RLS, authorization and identity     | Pending catalogue inspection and verification with fictional actors.                                                        | P1-14, P1-17               |
| Function classifications and responsibility matrix           | Pending reconciliation of active signatures, callers, effects and reviewed classifications.                                 | P1-01–18                   |
| Tests, editions, recovery and performance                    | Proposed tests recorded. Execute required checks using isolated fixtures and capture results.                               | P1-18–20                   |

The available Windows host ran the local launcher entry point with Node
26.13.1. Both `check` and `test` exited with code 1 at the Linux prerequisite,
before any stage started. The supported isolated replay and baseline suites
require a Linux environment with Docker and Compose. Use the repository-owned
isolated runner with fictional data. Keep unresolved classifications visible
and block any dependent migration until they are resolved.

## Cross-team review

- Reconcile API aliases, wire formats and finance role filters with the active
  PostgreSQL RPC signatures before fixing compatibility contracts.
- Analyze course claims, capacity and immutable price snapshots together with
  transactional locking, idempotency and concurrent retry behavior.
- Verify current actor, MFA, pooled database identity, and Realtime visibility
  against the same authorization matrix.
- Use matching CMS, LMS and Academy fixtures for edition, entitlement, restore
  and retained-data upgrade checks.

See the [revamp roadmap](../../../REVAMP_ROADMAP.md) for all acceptance gates.
