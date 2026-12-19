# Run a Portal JSON plan from the terminal

Use the `luminovia-ops --example-portal-plan` CLI (Rust toolchain, no Node.js required) and the API server from your **internal Portal** OpenAPI documentation. Set `LUMINOVIA_API_BASE_URL` to that server or pass it as `--url`. Set `LUMINOVIA_PUBLISHABLE_KEY` to the publishable key and `LUMINOVIA_ACCESS_TOKEN` to the current access token of your signed-in account. Permission and MFA checks are the same as in the Portal. Keep both values in the environment. [Portal guide](../../../docs/GUIDE.md#platform-as-json)

## Examples

The files use fictional records. Replace example UUIDs with records you can access in your installation. Run the first rehearsals on a staging installation.

| Plan | What it exercises |
| --- | --- |
| [Publish an assignment](publish-assignment.example.json) | Rehearse a complete marketplace offer with sessions, terms and a defined price. Adjust the dates and destination company before apply. |
| [Change platform day rate](change-platform-day-rate.example.json) | Update `platform_share_per_teaching_day` on an existing unaccepted offer with a recorded revision and change reason. |
| [Linked course draft](create-course-draft.example.json) | Create a company, course template and unpublished course using earlier IDs through `$ref`. |
| [Read existing records](read-records.example.json) | Read one company and one course to obtain their current editable values and revisions. |
| [Course tools](read-course-tools.example.json) | Read preparation requirements, exam configuration and a quiz draft for the selected run. |
| [Training operations](create-training-operations.example.json) | Create a company's training venue and a personal preparation template. |
| [Personal preferences](read-personal-preferences.example.json) | Read the current account's interface, calendar colour and notification preferences. |

## Find record IDs

Use the directory for supported kinds such as `company`, `course_run` or `training_venue`. Search matches the visible name or UUID, case-insensitively. Results contain `items` with `id` and `label`, and `next_cursor` for the next page. Use the same search and limit when you add `--after-id` with that cursor. A `null` cursor ends pagination. The search accepts up to 120 characters. The default page size is 20 and the allowed range is 1–50.

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-portal-plan \
  --list course_run --query Tabellen --limit 10
```

The directory covers companies and their LMS and dispatch settings (`company`, `company_lms`, `company_dispatch_settings`), catalogue and teaching records (`course_template`, `course_run`, `job`, `lecturer`, `taxonomy_topic`), company classes and contacts (`company_class`, `company_contact`), programmes (`learning_program`), operations (`training_venue`, `work_template`, `training_operational_preset`) and announcement drafts and publication (`announcement_draft`, `announcement_publication`).

This sends a read-only `POST /rest/v1/rpc/platform_json_targets` with `p_kind`, `p_query`, `p_after_id` and `p_limit`. The plan still uses the selected UUID. For other scopes, use the ID visible in the Portal or its authorized native read endpoint.

## Rehearse and apply

Run a rehearsal first. The JSON result is written to standard output. The request ID and any diagnostics are written to standard error.

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-portal-plan \
  --file scripts/examples/platform-json/create-course-draft.example.json \
  > rehearsal.json
```

Review the result and the plan you intend to run. Use the same ID and unchanged file if the outcome of an apply is uncertain. Choose a new ID after editing the plan.

```bash
request_id=$(uuidgen)
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-portal-plan \
  --file reviewed-plan.json --request-id "$request_id" --apply
```

The example sends one `POST /rest/v1/rpc/platform_json_plan` request with the script's file as `p_document`, a UUID as `p_request_id` and an explicit Boolean `p_apply`. The server validates up to 25 operations and a 512 KiB plan. A read-only plan performs no writes. Rehearsal can return provisional IDs and values. Apply commits permitted ordinary mutations together and returns their structural receipts. Read results can include the values visible to the active account. [API reference](../../../docs/API_REFERENCE.md)

## Update and archive

Read the target first and copy the returned revision into the update or archive operation. Use the target ID for an individual record. Some settings use the current account and accept no ID. For example, after running the personal preferences sample, replace `REVISION_FROM_READ` with the returned interface revision in this plan.

```json
{
  "format": "luminovia.platform.plan",
  "version": 1,
  "operations": [
    {
      "key": "appearance",
      "kind": "ui_preferences",
      "action": "update",
      "revision": "REVISION_FROM_READ",
      "values": { "theme": "dark" }
    }
  ]
}
```

To archive a venue, read its `training_venue` record by ID and copy both its ID and returned revision. Then use an `archive` operation such as this one with your actual values.

```json
{
  "format": "luminovia.platform.plan",
  "version": 1,
  "operations": [
    {
      "key": "archive_venue",
      "kind": "training_venue",
      "action": "archive",
      "id": "00000000-0000-4000-8000-000000000003",
      "revision": "REVISION_FROM_READ"
    }
  ]
}
```

Rehearse the resulting plan before applying. A change to the record in the meantime requires a fresh read and review.

## Permanent deletion

First rehearse a single `delete` operation with the exact ID of a supported record. For example, replace the fictional UUID here with the course template you intend to review.

```json
{
  "format": "luminovia.platform.plan",
  "version": 1,
  "operations": [
    {
      "key": "remove_template",
      "kind": "course_template",
      "action": "delete",
      "id": "00000000-0000-4000-8000-000000000004"
    }
  ]
}
```

Review the returned `counts`, `blockers` and `can_confirm`. Copy the fingerprint into `revision` of the same operation and set `values` to `{"confirmation":"DELETE"}` before applying. This review also applies to supported topics and announcement drafts.

The result includes `values.operation_id` and the current native deletion status. Apply queues the operation for the existing Accounts deletion workflow. The Portal shows pending and failed operations; its normal resume action or `POST /functions/v1/accounts/v1/deletions/operations/{id}` with an empty JSON object continues an authorised operation. Completion requires the native status `completed`. [Accounts API](../../../docs/API_REFERENCE.md)

## Local verification

```bash
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops examples_cli
```

The tests use a temporary loopback HTTP fixture with fictional credentials. They exercise target lookup with pagination, the exact request and result envelopes, explicit apply, unchanged retries, deletion review and confirmation, rejection of privileged credentials, and handling of redirects and error responses.
