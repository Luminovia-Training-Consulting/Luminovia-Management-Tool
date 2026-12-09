# Run a Portal JSON plan from the terminal

Use Node.js 22.12 or later and the API server from your **internal Portal** OpenAPI documentation. Set `LUMINOVIA_API_BASE_URL` to that server or pass it as `--url`. Set `LUMINOVIA_PUBLISHABLE_KEY` to the publishable key and `LUMINOVIA_ACCESS_TOKEN` to the current access token of your signed-in account. Permission and MFA checks are the same as in the Portal. Keep both values in the environment. [Portal guide](../../../docs/GUIDE.md#platform-as-json)

The linked example creates a fictional company, its template and an unpublished course. The read example uses fictional UUIDs. Replace them with records you can access in your installation. [Linked create example](create-course-draft.example.json) · [Read example](read-records.example.json)

## Rehearse and apply

Run a rehearsal first. The JSON result is written to standard output. The request ID and any diagnostics are written to standard error.

```bash
node scripts/examples/platform-json/portal-plan.mjs \
  --file scripts/examples/platform-json/create-course-draft.example.json \
  > rehearsal.json
```

Review the result and the plan you intend to run. Use the same ID and unchanged file if the outcome of an apply is uncertain. Choose a new ID after editing the plan.

```bash
request_id=$(node -p "require('node:crypto').randomUUID()")
node scripts/examples/platform-json/portal-plan.mjs \
  --file reviewed-plan.json --request-id "$request_id" --apply
```

The example sends one `POST /rest/v1/rpc/platform_json_plan` request with the script's file as `p_document`, a UUID as `p_request_id` and an explicit Boolean `p_apply`. The server validates up to 25 operations and a 512 KiB plan. A read-only plan performs no writes. Rehearsal can return provisional IDs and values. Apply commits permitted ordinary mutations together and returns their structural receipts. Read results can include the values visible to the active account. [API reference](../../../API_REFERENCE.md)

## Permanent deletion

First run a rehearsal using a single operation with `action: "delete"`, an exact record ID, and the supported resource kind. Leave `revision` and `values` out of this first plan. Review the returned `counts`, `blockers` and `can_confirm`. Copy the returned fingerprint into `revision` of the same operation and set `values` to `{"confirmation":"DELETE"}` before applying.

The result includes `values.operation_id` and the current native deletion status. Apply queues the operation for the existing Accounts deletion workflow. The Portal shows pending and failed operations; its normal resume action or `POST /functions/v1/accounts/v1/deletions/operations/{id}` with an empty JSON object continues an authorised operation. Completion requires the native status `completed`. [Accounts API](../../../API_REFERENCE.md)

## Local verification

```bash
node --test scripts/runtime-platform-json-example.test.mjs
```

The tests use a temporary loopback HTTP fixture with fictional credentials. They exercise the exact request and result envelopes, explicit apply, unchanged retries, deletion review and confirmation, rejection of privileged credentials, and handling of redirects and error responses.
