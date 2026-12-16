# Catalogue driven classification: triggers and extension routines

## Purpose and status

This document defines an evidence procedure for classifying active PostgreSQL
routines that are easy to miss in application call-site searches: trigger
functions and extension members. It does not assert that a particular routine
was present in a replay. No replay export was supplied with this documentation
change, so routine-specific conclusions remain `UNKNOWN` until the procedure
below is applied to an identified catalogue export and checked against source
and runtime behavior.

The classification vocabulary and coverage contract are implemented by
[`routine_classification`](../../../backend/examples/routine_classification.rs):
`SQL_KEEP`, `RUST_MOVE`, `SPLIT`, `RETIRE_CANDIDATE`, and `UNKNOWN`. Every
active overload in `public` and `private` must have one record keyed by schema,
name, and complete identity arguments. The validator binds the records to the
SHA-256 of the precise catalogue bytes, verifies coverage and evidence-field
presence, and requires an owner and open question for `UNKNOWN`. It does not
verify the truth or adequacy of the evidence.

## Catalogue evidence sources

Use outputs from the same supported, disposable installer replay and record
the replay revision, database/Supabase versions, extension versions, and
migration ledger with the export hashes.

| Question | Export and fields | What it establishes |
| --- | --- | --- |
| Is the routine in the application scope? | [`catalogue_inventory.rs`](../../../backend/examples/catalogue_inventory.rs): `objects` rows of kind `routine`; `schema`, `name`, `detail`, `data` | The active overload identity and exported routine metadata. `data` includes kind, return type, owner, language, security-definer flag, volatility, configuration, definition (where available), and extension membership. |
| What trigger uses it? | `objects` rows of kind `trigger`; `schema`, relation `name`, trigger `detail`, and `data.function_schema`, `data.function_name`, `data.function_identity_args`, `data.definition` | Direct trigger-to-function binding, attached relation and trigger definition in the replay. Resolve the function to the routine row using all three identity fields; a same-name match is insufficient. |
| What PostgreSQL dependencies are tracked? | [`catalogue_dependencies.rs`](../../../backend/examples/catalogue_dependencies.rs): `dependencies[].source`, `referenced`, `deptype`, `origin` | Direct `pg_depend` edges, including extension membership edges when represented. This is complementary evidence, not a complete call graph. |
| Which extension is installed? | `catalogue_inventory.rs`: `objects` rows of kind `extension`; plus routine/relation `data.extension` | Installed extension name, version and owner, and membership of exported routine/relation objects. Membership is distinct from schema name and database object owner. |
| What are the effective API-role permissions? | [`catalogue_access.rs`](../../../backend/examples/catalogue_access.rs): `routine_execute[]` and `schema_usage[]` | `anon`, `authenticated`, and `service_role` effective `EXECUTE` and schema `USAGE` as observed in the replay. These do not alone establish routability or authorization for a request. |

Run the [replay commands](replay-evidence.md) to generate the Rust exports.

The catalogue exporter explicitly limits managed-schema discovery to the
named Auth/Storage boundary relations, project-routine triggers and
`portal_`-prefixed Storage policies. The dependency export includes tracked
direct dependencies of scoped sources and explicitly omits internal
constraint-linked triggers. Read both exporters' `scope.limits`; absence from
these bounded exports is not evidence that an external managed object or
consumer does not exist.

## Review procedure

1. **Freeze the evidence set.** Preserve the raw JSON bytes and SHA-256 for
   catalogue, dependency, and routine-access exports. Confirm all three were
   produced by the same replay. Do not copy rows from a different branch,
   migration head, or fixture into a classification file.
2. **Find trigger-bound routines from the catalogue.** For every trigger row,
   resolve `(function_schema, function_name,
   function_identity_args)` against routine identities. Record the
   attached table, trigger timing/events/condition, and `pg_get_triggerdef`
   output. Include overloads and functions whose callers do not appear in
   application source search. Classify the routine once, while retaining all
   trigger callers in its evidence.
3. **Find extension members independently of namespace.** Inspect each
   application routine's `data.extension`, extension headers, and matching
   `pg_depend` membership edges (`deptype = e`). Record extension name/version,
   extension ownership, PostgreSQL object owner, language, and schema
   separately. Do not infer extension ownership from a conventional schema or
   from the routine's presence in `public`/`private`.
4. **Read the active definition and migration history.** For each candidate,
   inspect the replay's routine definition and relevant migration(s), plus
   trigger DDL or extension installation/update scripts. Follow calls to
   nested routines, writes, transaction assumptions, `search_path`, dynamic
   SQL, and external services. The `pg_depend` export reports direct recorded
   dependencies only; PostgreSQL does not record every reference embedded in
   string bodies or dynamic SQL and does not expand indirect calls.
5. **Trace callers and effects.** Record every trigger/relation caller,
   database callers from dependencies/source, API call sites, scheduled jobs,
   extension hooks and known operational/external callers. Static search is
   candidate evidence only. A missing source match is not proof of disuse.
6. **Reconcile access separately from behavior.** Include owner, ACL entries,
   security mode, routine `EXECUTE`, containing-schema `USAGE`, RLS/policy
   context, and actor behavior where relevant. Catalogued grants do not prove
   that a routine is exposed through PostgREST, nor that an invocation passes
   RLS or application authorization.
7. **Choose a class only when supported.** `SQL_KEEP` means PostgreSQL owns a
   required data/query/security/trigger invariant or an extension-owned
   implementation remains upstream-owned. `RUST_MOVE` requires evidence that
   behavior can move without losing DB atomicity, privileges, trigger timing,
   or extension lifecycle. `SPLIT` must name which preparation can move and
   which transactional/trigger/integration responsibility remains in SQL.
   `RETIRE_CANDIDATE` requires positive evidence of obsolescence plus a
   complete incoming-caller/dependency/privilege and supported-version review;
   no source grep alone is sufficient. If any material caller, ownership,
   behavior, or effect remains unproven, use `UNKNOWN`, name the accountable
   owner, and state a question that can be resolved with concrete evidence.
8. **Validate coverage and review evidence.** Run the classification checker
   against the exact preserved catalogue bytes. Separately have a reviewer
   confirm each evidence statement against the referenced export, source,
   migration and tests. A passing checker establishes structural coverage,
   not classification correctness or cutover readiness.

## Trigger-specific safeguards

Trigger functions can have no application RPC callers and still execute
implicitly on writes. Review `BEFORE`/`AFTER`/`INSTEAD OF`, row vs statement,
event filters, `WHEN`, enabled state, attached relation and ordering where
multiple triggers exist. Inspect the function body and all possible writing
paths. Preserve the PostgreSQL transaction boundary, row visibility,
`OLD`/`NEW` semantics, exception behavior, security mode, and any audit or
outbox effects before proposing a Rust move. Catalogue trigger rows in this
export are scoped as described above; missing internal constraint triggers
must be considered through constraint metadata and the database behavior
review rather than treated as absent.

## Extension-specific safeguards

An extension member is managed through its extension lifecycle even when its
schema is `public` or `private`. Its presence in application schemas makes it
visible to this routine inventory, not application-owned. Prefer `SQL_KEEP`
for unchanged upstream-owned behavior, while separately documenting the
extension dependency, version pin/support policy, grants, and any app wrapper
that calls it. Do not port, replace, or drop an extension member as if it were
first-party code. If an application migration changes or wraps extension
behavior, classify that application routine independently and follow the
extension install/update path and dependency edges. Where ownership or upgrade
semantics cannot be established, retain `UNKNOWN` pending extension manifest
and replay evidence.

## Evidence record minimum

For trigger-linked or extension-member routines, evidence text should state
the complete identity, catalogue replay/hash, trigger relation and definition
or extension name/version/membership, definition and migration references,
direct dependency facts, effective owner/ACL/security mode, actual and
potential callers, side effects/transaction behavior, relevant tests, and the
reason for the selected classification. Put unresolved details in the
`UNKNOWN` owner/question fields. Keep classification evidence factual: a
catalogue edge shows a recorded dependency, a grant row shows a privilege,
and neither by itself proves runtime reachability or business responsibility.

## Exact scalar forwarding preview

The existing classifier can include a review queue for direct scalar
forwarders when supplied the exact catalogue and its bound classification
records.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features revamp-tools --example routine_classification -- --catalogue catalogue.json --classifications classifications.json --unreviewed-owner "Terra B" --direct-wrapper-candidates
```

The preview accepts a narrow unquoted SQL invoker shape with an empty
`search_path`, a single direct scalar call and the exact named arguments
in order. The private routine must have the same identity, result and
volatility. Ambiguous, set-returning and transformed forms need separate
review. Each entry retains its existing explicit classification or marks
its absence. Effective grants, gateway exposure and the target's business
logic require their own evidence.

The PostgreSQL 17.6 fixture at catalogue SHA-256
`2da4f8ebaab89c60fec3e795c318c49951e3c56360c0f6d1f804c569bba6bad9`
produces 713 preview entries with the current cohort, including three
explicitly reviewed identities and 710 absent records. An independent
enumeration matched the exact signature set. The acceptance counts are
unchanged when the preview flag is supplied.

### Historical access comparison for pending forwarders

Of the 710 absent records, 708 have matching public and private
routine records and the same declared ACLs in the 770- and 772-migration
PostgreSQL 17.6 fixture exports. The two changed pairs are
`finance_forecast(date, date, text, numeric)` and
`prepare_notification_email(uuid, uuid)`. In each pair the private
definition changed while the public wrapper and declared ACLs remained
equal.

The older access export recorded effective EXECUTE plus schema USAGE for
the authenticated role on both sides of 655 unchanged pairs and for the
service role on both sides of 53. The corresponding anonymous checks
were false. This join associates separately verified historical exports.
Current effective access, actor authorization and installed gateway
exposure still need evidence. The 710 pending classifications stay open.
