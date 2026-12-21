# Rust QA Test Harness (`backend/tests/qa/`)

Shared integration-test harness replacing `scripts/testing/*.mjs` for porting `scripts/*-db-tests.mjs` and `scripts/*-api-check.mjs` to Rust integration tests under `backend/tests/`.

## 1. File Conventions & Boilerplate

- Name ported DB suites `backend/tests/db_<slug>.rs` and API checks `backend/tests/api_<slug>.rs` (or keep grouped tests in a single file with multiple `#[tokio::test]` functions).
- Every integration test file using `mod qa;` must start with:

```rust
#![cfg(feature = "finance-db")]

mod qa;
```

- **No `#[ignore]` on infra tests.** Guard every test that requires PostgreSQL or the local Supabase API with `qa::require_portal_test_mode`:

```rust
#[tokio::test]
async fn db_example() {
    if !qa::require_portal_test_mode("db_example") {
        return;
    }
    qa::db::with_default_test_database("example_prefix", |db| async move {
        // ... assertions returning Result<(), qa::QaError>
        Ok(())
    })
    .await
    .expect("db_example failed");
}
```

- **Do not hold `std::sync::MutexGuard` across `.await`** (`await_holding_lock = "deny"` in `backend/Cargo.toml`). Scope locks `{ let mut g = m.lock().unwrap(); ... }` before `.await`.
- **`unsafe_code = "forbid"`, `dbg!`, `todo!`, `unimplemented!`** are denied crate-wide.

### Compile, Lint, and Run Commands

Run from `backend/`:

```powershell
# Compile check without Docker:
cargo test --locked --features finance-db,calendar-api --test qa_smoke --no-run
cargo clippy --locked --features finance-db,calendar-api --all-targets -- -D warnings
cargo fmt --all -- --check

# Run offline harness self-tests (skips infra tests when PORTAL_TEST_MODE != 1):
cargo test --locked --features finance-db,calendar-api --test qa_smoke

# Run against isolated Docker/Supabase stack on Linux:
PORTAL_TEST_MODE=1 PORTAL_DB_CONTAINER=supabase_db_luminovia-portal-test-<hex> \
  cargo test --locked --features finance-db,calendar-api --test qa_smoke
```

## 2. Environment Contract

| Variable | Meaning |
|---|---|
| `PORTAL_TEST_MODE` | Must be `"1"` for DB/API tests to execute; otherwise `qa::require_portal_test_mode` prints `SKIP ...` and returns `false`. |
| `PORTAL_DB_CONTAINER` | Target Postgres container (default `supabase_db_luminovia-portal`, validated against `^supabase_db_luminovia-portal(?:-test(?:-[a-zA-Z0-9_-]+)?)?$`). |
| `PORTAL_TEST_DB_TEMPLATE` | Pre-migrated template DB (`^portal_test_template_[a-f0-9]{8}$`). When set and `migrations_through` is `None`, `TestDatabase` clones via `CREATE DATABASE ... TEMPLATE ...`. |
| `PORTAL_TEST_DATABASE_URL` / `DATABASE_URL` | Optional Postgres URL. When set, `qa::db` uses `sqlx` pools directly; otherwise it falls back to `docker exec -i <container> psql`. |
| `PORTAL_TEST_RANDOM_SERVICE_PORTS` | When `"1"`, `ApiFixture` verifies randomized Kong & Mailpit ports via `supabase/config.toml` and `docker port`. |
| `PORTAL_TEST_ROOT` | Optional workspace root override (used by `candidate-check` to point `supabase/config.toml` and `.env.test.local` at the isolated scratch tree). |
| `PORTAL_CANDIDATE_OWNER` | Candidate project ID (`luminovia-portal-test-<24hex>`); switches `ApiFixture` to HTTPS candidate mode, checks `org.luminovia.candidate` container label, and reads `PORTAL_APP_ORIGIN` / `E2E_MAILPIT_URL` / `SSL_CERT_FILE`. |

---

## 3. API Cheat-Sheet

### `qa` (`backend/tests/qa/mod.rs`)

- `qa::is_portal_test_mode() -> bool`
- `qa::require_portal_test_mode(suite: &str) -> bool`
- `qa::QaError` (re-export of `qa::util::QaError`)

### `qa::db` (`scripts/testing/database.mjs`)

- `quote_sql(value: &str) -> String` and alias `q(value: &str) -> String`
- `TestDatabaseOptions`:
  - `TestDatabaseOptions::default()` (`migrations_through: None`, `verbose: true`)
  - `TestDatabaseOptions::migrations_through("YYYYMMDDHHMMSS")`
  - `.verbose(bool)`
- `with_default_test_database(prefix, |db: Arc<TestDatabase>| async move { ... }) -> Result<T, QaError>`
- `with_test_database(prefix, options, |db: Arc<TestDatabase>| async move { ... }) -> Result<T, QaError>`
- `TestDatabase::start(prefix, options) -> Result<TestDatabaseGuard, QaError>` (drops DB on `Drop` or `.cleanup().await?`)
- Methods on `db: &TestDatabase`:
  - `db.sql(text: &str) -> Result<String, QaError>`
  - `db.sql_on(target_database: &str, text: &str) -> Result<String, QaError>`
  - `db.sql_json(text: &str) -> Result<serde_json::Value, QaError>`
  - `db.actor(user_id: &str, text: &str) -> Result<String, QaError>` (sets `role authenticated`, `aal = "aal1"`)
  - `db.actor_with_aal(user_id: &str, aal: &str, text: &str) -> Result<String, QaError>`
  - `db.actor_json(user_id: &str, text: &str) -> Result<serde_json::Value, QaError>`
  - `db.upgrade_to_latest() -> Result<(), QaError>` (when `migrations_through` was set)
  - `db.apply_password_only_permission_policy() -> Result<(), QaError>`
  - `db.database() -> &str`, `db.container() -> &str`
- Cluster & fixture helpers:
  - `prepare_test_database_template(container, template, database_url: Option<&str>) -> Result<String, QaError>`
  - `drop_test_database_template(container, template, database_url: Option<&str>) -> Result<(), QaError>`
  - `with_migration_replay_lock(container, database_url: Option<&str>, || async { ... }) -> Result<T, QaError>`
  - `replay_fixture_history(container, database, sources: Option<&BTreeMap<String, String>>, before: Option<&str>, setup: Option<FixtureSetupFn>) -> Result<(), QaError>`
  - `container_sql(container, database, text, verbose) -> Result<String, QaError>`
  - `execute_url_sql(database_url, database, text) -> Result<String, QaError>`

### `qa::api` (`api.mjs`, `password-only.mjs`, `company-participant.mjs`, `realtime.mjs`)

- `with_api_fixture(|fixture: Arc<ApiFixture>| async move { ... }) -> Result<T, QaError>`
- `checked<T>(response: ApiResponse<T>, label: &str) -> Result<T, QaError>`
- `test_actor_headers(actor: &TestActor, origin: &str) -> Result<HeaderMap, QaError>`
- `assert_password_only(client: &SupabaseClient) -> Result<(), QaError>`
- `ApiFixture` fields & methods:
  - `fixture.service: SupabaseClient`, `fixture.suffix: String`, `fixture.url: String`, `fixture.anon_key: String`, `fixture.recovery_endpoints: RecoveryEndpoints`
  - `fixture.actor(name, role) -> Result<TestActor, QaError>`
  - `fixture.actor_with_locale(name, role, Some("de" | "en")) -> Result<TestActor, QaError>`
  - `fixture.anon_client() -> Result<SupabaseClient, QaError>`
  - `fixture.sql(text) -> Result<String, QaError>`
  - `fixture.defer(async move { ... })` (LIFO cleanup before user deletion)
  - `fixture.seed_active_contract(owner_id) -> Result<String, QaError>`
  - `fixture.seed_clean_cv(owner_id) -> Result<(), QaError>`
  - `fixture.password_only(&client) -> Result<(), QaError>`
  - `fixture.enable_premium_and_link_participant(&admin, &company, &learner, org_id) -> Result<(), QaError>`
- `SupabaseClient` methods:
  - `client.rpc(name, json!({...})) -> Result<ApiResponse<Value>, QaError>`
  - `client.rpc_empty(name) -> Result<ApiResponse<Value>, QaError>`
  - `client.rpc_get(name, &[("k", "v")]) -> Result<ApiResponse<Value>, QaError>`
  - `client.from(table)` / `client.schema(schema).from(table)` -> `.select(...)`, `.insert(...)`, `.update(...)`, `.delete()`, `.eq(k, v)`, `.neq(k, v)`, `.filter_null(k)`, `.in_list(k, &[...])`, `.order(k, asc)`, `.limit(n)`, `.single()`, `.execute().await?`
  - `client.request_json(method, path, origin, extra_headers, body) -> Result<ApiResponse<Value>, QaError>`
  - `client.request_raw(method, path, headers, body) -> Result<(u16, HeaderMap, Vec<u8>), QaError>`
  - `multipart_body(boundary, &[("field", "val")], &[("file", "a.pdf", "application/pdf", bytes)]) -> Vec<u8>`
  - `client.sign_in_with_password(email, password)`, `client.get_user()`, `client.mfa_assurance_level()`, `client.mfa_list_factors()`, `client.admin_create_user(...)`, `client.admin_delete_user(...)`
  - `client.storage_upload(...)`, `client.storage_download(...)`, `client.storage_remove(...)`
- `ApiResponse<T>`: `.status: u16`, `.data: Option<T>`, `.error: Option<ApiErrorBody>`, `.is_ok()`, `.error_code() -> Option<&str>`, `.into_result(label)`
- Realtime:
  - `subscribe_to_room(client, room, table, &["INSERT", "UPDATE"], events: Arc<Mutex<Vec<Value>>>) -> Result<RealtimeSubscription, QaError>`
  - `eventually(|| predicate, label, timeout_opt) -> Result<(), QaError>`

### `qa::academy` (`academy-installation.mjs`, `academy-licence.mjs`, `academy-migrations.mjs`)

- Structs: `AcademyTerms`, `AcademyLimits`, `AcademyExpected`, `AcademyBrand`, `AcademyKeyPair`, `AcademyStatusOptions`, `PrepareAcademyOptions`, `AcademyCourseAccessOptions`, `AcademyInstallationStatus`, `PreparedAcademyInstallation`, `AcademyCourseAccessReceipt`, `AcademyMigrationSource`, `AcademyMigrationInventory`
- Functions:
  - `AcademyKeyPair::generate() -> Result<AcademyKeyPair, QaError>`
  - `validate_academy_licence_terms(&terms) -> Result<[i64; 3], QaError>`
  - `sign_academy_licence(&terms, &signing_key) -> Result<String, QaError>`
  - `verify_academy_licence(envelope, &verifying_key, &expected, observed_ms) -> Result<AcademyLicenceVerified, QaError>`
  - `verify_academy_licence_renewal(prev, curr, &verifying_key, &expected, observed_ms) -> Result<AcademyLicenceRenewalVerified, QaError>`
  - `prepare_academy_installation(&db, &opts) -> Result<PreparedAcademyInstallation, QaError>`
  - `read_academy_installation_status(&db, &opts) -> Result<AcademyInstallationStatus, QaError>`
  - `configure_academy_course_access(&db, &opts) -> Result<AcademyCourseAccessReceipt, QaError>`
  - `renew_academy_installation_licence(&db, prev, curr, &vk, &expected, now_ms) -> Result<(), QaError>`
  - `clean_receipt(&receipt, &target, operational) -> Result<(), QaError>`
  - `load_academy_migrations() -> Result<Vec<AcademyMigrationSource>, QaError>`
  - `academy_migration_inventory(&migrations) -> Result<AcademyMigrationInventory, QaError>`
  - `synthetic_academy_fixture(edition, release_commit) -> Result<(AcademyTerms, AcademyKeyPair, String, i64), QaError>`
  - `format_utc_millis(epoch_ms) -> Result<String, QaError>`, `now_ms() -> i64`

### `qa::takeover` (`takeover-fixtures.mjs`)

- `takeover_lecturer_fixtures(&db, &[&lecturer_id], with_contract: bool) -> Result<(), QaError>`
- `takeover_company_fixture(&db, owner, company) -> Result<(), QaError>`

### `qa::contracts` (`openapi-contract.mjs`, `premium-lms-contract.mjs`, Zod JSON Schemas)

- Embedded JSON snapshots under `backend/src/contracts/` (regenerated via `src/features/developer-api/export-contracts.test.ts`):
  - `ContractValidator::portal()` -> `portal-openapi.generated.json`
  - `ContractValidator::academy()` -> `academy-openapi.generated.json`
  - `ContractValidator::accounts()` -> `accounts.json`
  - `ContractValidator::zod()` -> `zod-schemas.generated.json`
- Validator methods:
  - `.validate_rpc_request(name, &value)`, `.validate_rpc_response(name, status, &value)`
  - `.validate_path_request(path, method, &value)`, `.validate_path_response(path, method, status, &value)`
  - `.validate_zod(schema_name, &value)`
  - `.validate_against(&schema, &value)`
  - `.request_schema(path, method)`, `.response_schema(path, method, status)`, `.paths()`
- Free functions:
  - `assert_lms_response(name, &response) -> Result<(), QaError>`
  - `rpc_request(name, &body) -> Result<(), QaError>`
  - `rpc_response(name, status, &payload) -> Result<(), QaError>`
  - `portal_json_response(path, status, &payload) -> Result<(), QaError>`
  - `account_response(path, method, status, &payload) -> Result<(), QaError>`
  - `verify_account_http_response(relative_path, method, status, &payload) -> Result<(), QaError>`
  - `assert_zod_schema(schema_name, &payload) -> Result<(), QaError>`
  - `documented_rpc(&client, name, args, expected_status, expected_code: Option<&str>) -> Result<Value, QaError>`
  - `validate_schema(&schema, &value) -> Result<(), QaError>`
  - `ecma_regex_matches(pattern, haystack) -> Result<bool, QaError>`

### `qa::util` (`migration-files.mjs`, `accounting-pdf.mjs`, `utf8-stream.mjs`, `run-bounded.mjs`)

- `QaError` (`err.code()`, `err.matches("42501")`, `err.status`, `err.sqlstate`)
- `random_uuid() -> String`, `sha256_hex(&[u8]) -> String`, `repo_root() -> PathBuf`
- `migration_names() -> Result<Vec<&'static str>, QaError>`
- `read_migration_text(name) -> Result<&'static str, QaError>`
- `migration_map() -> Result<&'static BTreeMap<String, String>, QaError>`
- `accounting_test_pdf(label: Option<&str>) -> Vec<u8>`
- `seed_accounting_evidence_document(&db, owner, status, same_hash: Option<&str>) -> Result<AccountingEvidenceSeed, QaError>`
- `run_bounded(items, limit, |item, idx| async move { ... }) -> Result<(), QaError>`
- `Utf8StreamCollector`, `collect_utf8(reader).await`
- `load_env_file(path)`, `parse_loopback_http_url(raw, label)`

---

## 4. Mechanical JS -> Rust Translation Rules

| Node / JS Pattern | Rust Equivalent |
|---|---|
| `import { withTestDatabase, quoteSql as q } from "./testing/database.mjs"` | `use crate::qa::db::{q, with_default_test_database};` |
| `import { withApiFixture } from "./testing/api.mjs"` | `use crate::qa::api::{checked, with_api_fixture};` |
| `randomUUID()` | `qa::util::random_uuid()` |
| `assert.equal(a, b)` / `assert.deepEqual(a, b)` | `assert_eq!(a, b);` |
| `assert.ok(cond, msg)` | `assert!(cond, "{msg}");` |
| `await assert.rejects(fut, /42501/)` | `let err = fut.await.expect_err("expected failure"); assert!(err.matches("42501"), "{err}");` |
| `(await client.rpc(name, args)).error?.code` | `client.rpc(name, args).await?.error_code()` |
| `JSON.parse(await sql("..."))` | `db.sql_json("...").await?` |
| `JSON.parse(await actor(id, "..."))` | `db.actor_json(&id, "...").await?` |
| `await Promise.all([f1, f2])` | `let (r1, r2) = tokio::join!(f1, f2);` |
| `z.fromJSONSchema(paths[route].post.responses["200"]...).parse(v)` | `qa::contracts::ContractValidator::academy().validate_path_response(route, "post", 200, &v)?` |
| `academyBrandingSettings.parse(v)` | `qa::contracts::assert_zod_schema("academyBrandingSettings", &v)?;` |

---

## 5. Before / After Examples

### Example A: DB Test (`scripts/company-lms-activation-db-tests.mjs` -> `db_company_lms_activation`)

**Before (JS):**
```js
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { withTestDatabase, quoteSql as q } from "./testing/database.mjs";

await withTestDatabase("company_lms_activation", async ({ sql, actor }) => {
  const org = randomUUID(), client = randomUUID();
  await sql(`insert into public.organisations(id,name) values (${q(org)},'Example training')`);
  const read = async (id, orgId = org) =>
    JSON.parse(await actor(id, `select public.company_lms_activation(${q(orgId)})`));
  assert.deepEqual(await read(client), { entitled: false, active: false, delegated: false, can_delegate: false, version: 0 });
  await assert.rejects(() => read(client, other), /42501/);
});
```

**After (Rust, in `backend/tests/qa_smoke.rs`):**
```rust
#[tokio::test]
async fn db_company_lms_activation() {
    if !qa::require_portal_test_mode("db_company_lms_activation") {
        return;
    }
    qa::db::with_default_test_database("company_lms_activation", |db| async move {
        let org = qa::util::random_uuid();
        let client = qa::util::random_uuid();
        db.sql(&format!("insert into public.organisations(id,name) values ({},'Example training')", qa::db::q(&org))).await?;
        let val = db.actor_json(&client, &format!("select public.company_lms_activation({})", qa::db::q(&org))).await?;
        assert_eq!(val, json!({ "entitled": false, "active": false, "delegated": false, "can_delegate": false, "version": 0 }));
        let err = db.actor_json(&client, &format!("select public.company_lms_activation({})", qa::db::q(&other))).await.unwrap_err();
        assert!(err.matches("42501"), "{err}");
        Ok(())
    }).await.expect("db_company_lms_activation failed");
}
```

### Example B: API Check (`scripts/welcome-api-check.mjs` -> `api_welcome_progress`)

**Before (JS):**
```js
import assert from "node:assert/strict";
import { withApiFixture } from "./testing/api.mjs";

await withApiFixture(async ({ service, actor, checked }) => {
  const first = await actor("welcome-first", "lecturer");
  assert.deepEqual(await checked(first.client.rpc("get_welcome_progress")), {
    step: "welcome", status: "active", version: 0,
  });
  assert.equal((await first.client.rpc("save_welcome_progress", {
    p_step: "security", p_status: "paused", p_expected_version: 1,
  })).error?.code, "22023");
});
```

**After (Rust, in `backend/tests/qa_smoke.rs`):**
```rust
#[tokio::test]
async fn api_welcome_progress() {
    if !qa::require_portal_test_mode("api_welcome_progress") {
        return;
    }
    qa::api::with_api_fixture(|fixture| async move {
        let first = fixture.actor("welcome-first", "lecturer").await?;
        let initial = qa::api::checked(first.client.rpc_empty("get_welcome_progress").await?, "read")?;
        assert_eq!(initial, json!({ "step": "welcome", "status": "active", "version": 0 }));
        let invalid = first.client.rpc("save_welcome_progress", json!({
            "p_step": "security", "p_status": "paused", "p_expected_version": 1,
        })).await?;
        assert_eq!(invalid.error_code(), Some("22023"));
        Ok(())
    }).await.expect("api_welcome_progress failed");
}
```

---

## 6. Modules & Invariants Requiring Hand-Ported Rust Logic

When porting the files below, JSON Schema validation in `zod-schemas.generated.json` covers structural types/patterns/bounds, **but** runtime `.refine()` / `.superRefine()` predicates and pure TS helpers must be asserted explicitly in Rust:

1. **Pure TS helpers imported by `*-db-tests.mjs`** (not JSON schemas):
   - `src/features/commercial/invoice-due.ts` (`invoicesDueFirst`) — `lecturer-invoice-history-db-tests.mjs`
   - `src/features/commercial/training-preview.ts` (`previewTrainingPlan`) — `training-commercial-db-tests.mjs`
   - `frontend/app/lib/portal-brand.ts` (`internalInstallationBrand`) — `api-surface-db-tests.mjs`, `learning-analytics-db-tests.mjs`
   - `src/features/developer-api/portal-http-contract.ts` (`portalHttpAliasPrefix = "/functions/v1/portal-api/v1/"`) — `academy-instructor-db-tests.mjs`
2. **Zod `.refine()` / `.superRefine()` invariants** (`unrepresentable: "any"` in `z.toJSONSchema`):
   - `accountingInvoiceSchema` & `customerSettlementSchema` (`src/features/accounting/schema.ts`): original/paid/outstanding/refund arithmetic and `can_manage` disclosure checks.
   - `programmeCurriculum` (`src/features/learning/learning-program-schema.ts`): step count `2..=30`, at least one `required: true`, `elective_count <= optional_count`.
   - `courseXapiArchiveSchema` (`src/features/learning/xapi-schema.ts`): uniqueness of `statements[*].id`.
   - `academyTimetableRequestSchema` (`src/features/learning/academy-timetable-schema.ts`): `p_from >= "0001-01-01"`, span `< 31` days, paired `p_after_start`/`p_after_id`.
   - `attentionPayloadSchema` / `deliveryPayloadSchema` / `inboxPageSchema` (`src/features/notifications/schema.ts`): `start_time != end_time`, `attention_count <= unread_count`.
