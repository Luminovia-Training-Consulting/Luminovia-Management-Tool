# Integration examples

## Edition-bound Academy clients

Download **TypeScript** or **Python** from the Academy API explorer or standalone Swagger page. Each client is generated from that installation's signed `/api/openapi.json`. It contains the Academy edition, installation ID, API base, OpenAPI version and callable operation IDs. Keep the matching OpenAPI document for request and response schemas. Webhook receivers are documented separately.

Use Node.js 22.12+ with TypeScript stripping or Python 3.8+. Supply the publishable key, current account access token or integration key required by the operation. The generated client returns the original status and response data, including binary document contents. Callers handle pagination, retries, expired sessions and rotating keys explicitly.

```ts
import { installation, request } from "./client.ts";

const result = await request("readAcademyInstallationCapabilities", {
  credentials: { apiKey: process.env.ACADEMY_PUBLISHABLE_KEY },
});
console.log(installation.openApiVersion, result.status, await result.json());
```

```python
import os
from client import INSTALLATION, request

result = request(
    "readAcademyInstallationCapabilities",
    api_key=os.environ["ACADEMY_PUBLISHABLE_KEY"],
)
print(INSTALLATION["openApiVersion"], result.status, result.json())
```

After an upgrade, download the new contract and clients together. Additive releases preserve existing operation IDs and request shapes. Check the `deprecated` flag in the generated operation catalogue and the matching OpenAPI operation description before moving to a replacement. Keep the previous signed package and matching client for supported rollback. Historic signed packages from before client distribution still provide the contract and can use the manual examples below.

Read your organisation’s published course index with [curl](course-index.sh) or [Rust (`luminovia-ops --example-course-index`)](../../backend/crates/luminovia-ops/src/ops/examples_cli.rs). Use the server address in your installation’s OpenAPI download, for example `https://academy.example.invalid/backend`. Create a course-index key in the integration settings and store it on the server running your client.

Choose one command below. The response includes course IDs, titles and time zones under `items`. Pass `next_cursor` as the sole argument for the next page. `null` indicates the last page. `HTTP 401` with `invalid_credential` means the installation rejected the key. Check that the key belongs to this installation and is still current.

```bash
export LUMINOVIA_API_BASE_URL='https://academy.example.invalid/backend'
read -rs LUMINOVIA_INTEGRATION_KEY
export LUMINOVIA_INTEGRATION_KEY

bash scripts/examples/course-index.sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-course-index

unset LUMINOVIA_INTEGRATION_KEY
```

Node.js 22.12+ · curl 7.55+

## Enrolment and reports

Use a separate key for each operation. Enrolment requires an existing confirmed organisation membership, the participant's account identifier and a published course. An enrolled participant returns the same receipt on retry. A removed or completed enrolment returns HTTP 409. The reporting key returns only the course ID and aggregate counts.

```bash
export LUMINOVIA_API_BASE_URL='https://academy.example.invalid/backend'
course_id='9c0c48a1-8bde-41d4-835a-f66a4cfbe378'
participant_id='LV-1111-2222-3333-4444-5555'

# Use the enrolments.write key for this command.
read -rs LUMINOVIA_INTEGRATION_KEY
export LUMINOVIA_INTEGRATION_KEY
bash scripts/examples/course-index.sh enrol "$course_id" "$participant_id"

# Replace it with the reports.read key for this command.
read -rs LUMINOVIA_INTEGRATION_KEY
bash scripts/examples/course-index.sh report "$course_id"
unset LUMINOVIA_INTEGRATION_KEY
```

## Academy invitations and course drafts

The [Academy client](../../backend/crates/luminovia-ops/src/ops/examples_cli.rs) uses the API base from your installation's OpenAPI document, its public API key and a short-lived access token from the documented human sign-in. Use an authorised staging Academy with active course access. Load the token for the specific actor before each command. Account invitations use an authorised Academy administrator or manager. Learner invitations from a course use a confirmed contact for the course's company. Course drafts use an authorised course manager.

```bash
export LUMINOVIA_API_BASE_URL='https://academy.example.invalid/backend'
read -rs LUMINOVIA_PUBLISHABLE_KEY
read -rs LUMINOVIA_ACCESS_TOKEN
export LUMINOVIA_PUBLISHABLE_KEY LUMINOVIA_ACCESS_TOKEN
```

### Invite accounts

Use fictional accounts and replace the example IDs with approved staging values. An administrator can invite a lecturer without an organisation. A company contact supplies the ID of their own course. The company invitation returns only `requested`. It does not confirm mail delivery or enrol anyone. Keep the same idempotency key and request when retrying either command.

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow invite-account <<'JSON'
{"idempotency_key":"a1111111-1111-4111-8111-111111111111","display_name":"Fictional Teacher","email":"teacher@example.invalid","mode":"invite","role":"lecturer","organisation_id":null}
JSON

# Load the company contact's access token before the next command.
read -rs LUMINOVIA_ACCESS_TOKEN
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow invite-learner <<'JSON'
{"idempotency_key":"a2222222-2222-4222-8222-222222222222","display_name":"Fictional Learner","email":"learner@example.invalid","course_id":"a3333333-3333-4333-8333-333333333333"}
JSON
```

### Author a course draft

Find the organisation and template first. Use their returned IDs in the next request, or send a new template title with `p_template_id` set to `null`. Supply a time zone and offset-aware session timestamps. Creation returns the draft and template IDs without publication. Retain the request ID for an identical retry.

```bash
# Load the course manager's access token before these commands.
read -rs LUMINOVIA_ACCESS_TOKEN
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow draft-options <<'JSON'
{"p_organisation_query":"Training","p_template_query":"Intro"}
JSON

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow create-draft <<'JSON'
{
  "p_request_id": "a4444444-4444-4444-8444-444444444444",
  "p_organisation_id": "a5555555-5555-4555-8555-555555555555",
  "p_template_id": "a6666666-6666-4666-8666-666666666666",
  "p_template_title": null,
  "p_payload": {
    "time_zone": "Europe/Berlin",
    "delivery_type": "online",
    "venue": "",
    "sessions": [{"starts_at":"2030-05-06T10:00:00+02:00","ends_at":"2030-05-06T12:00:00+02:00"}]
  }
}
JSON
```

### Edit, staff and publish the draft

Keep the returned course ID. Read the schedule before editing. Send the returned revision and all sessions, retaining their IDs. Use `null` for a new session ID. A stale revision returns HTTP 409. Read the new schedule before deciding whether to repeat the edit.

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow draft-schedule <<'JSON'
{"p_course_id":"a7777777-7777-4777-8777-777777777777"}
JSON

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow save-draft-schedule <<'JSON'
{
  "p_course_id": "a7777777-7777-4777-8777-777777777777",
  "p_expected_revision": 1,
  "p_payload": {
    "time_zone": "Europe/Berlin",
    "delivery_type": "online",
    "venue": "",
    "sessions": [
      {"id":"a8888888-8888-4888-8888-888888888888","starts_at":"2030-05-06T11:00:00+02:00","ends_at":"2030-05-06T13:00:00+02:00"}
    ]
  }
}
JSON
```

Find an eligible instructor and inspect the assignment result. Publish only after the assignment returns `confirmed`. Publishing the same capacity is repeatable. A different capacity on an already published course uses the separate capacity-change operation.

```bash
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow instructor-candidates <<'JSON'
{"p_course_id":"a7777777-7777-4777-8777-777777777777","p_search":"Teacher"}
JSON

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow assign-instructor <<'JSON'
{"p_course_id":"a7777777-7777-4777-8777-777777777777","p_instructor_id":"a9999999-9999-4999-8999-999999999999","p_request_id":"b1111111-1111-4111-8111-111111111111"}
JSON

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow publish-course <<'JSON'
{"p_course_id":"a7777777-7777-4777-8777-777777777777","p_capacity":12}
JSON
```

## Internal Portal invitations and courses

Use the internal Portal's server address, public key and current actor's access token. Staff invitations require user and role management. Omitting `role` selects lecturer. Use the separate Premium invitation for a participant and provide their company's ID. Read the returned status. `requested` acknowledges a company request. `sent` and `already_sent` confirm the recorded staff-invitation state. Retain the original invitation ID key and fields across retries.

```bash
export LUMINOVIA_API_BASE_URL='https://portal.example.invalid/backend'
read -rs LUMINOVIA_PUBLISHABLE_KEY
read -rs LUMINOVIA_ACCESS_TOKEN
export LUMINOVIA_PUBLISHABLE_KEY LUMINOVIA_ACCESS_TOKEN

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow invite-portal-account <<'JSON'
{"email":"teacher@example.invalid","display_name":"Fictional Teacher","idempotency_key":"b2222222-2222-4222-8222-222222222222"}
JSON

# Load the scoped company actor's token for the participant invitation.
read -rs LUMINOVIA_ACCESS_TOKEN
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow invite-portal-participant <<'JSON'
{"email":"participant@example.invalid","display_name":"Fictional Participant","organisation_id":"b3333333-3333-4333-8333-333333333333","idempotency_key":"b4444444-4444-4444-8444-444444444444"}
JSON
```

Create a template with the course manager's token. Use its returned ID to create a scheduled course. The CMS save operations have no request key for creation. After an ambiguous network failure, check the course list before creating another record. Set `published` to `false` to keep your first save in draft.

```bash
read -rs LUMINOVIA_ACCESS_TOKEN
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow create-portal-template <<'JSON'
{"p_id":null,"p_payload":{"title":"Fictional Portal Course"}}
JSON

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow create-portal-run <<'JSON'
{
  "p_id": null,
  "p_payload": {
    "template_id": "b5555555-5555-4555-8555-555555555555",
    "organisation_id": null,
    "time_zone": "Europe/Berlin",
    "delivery_type": "online",
    "venue": "",
    "published": false,
    "sessions": [{"starts_at":"2030-05-06T10:00:00+02:00","ends_at":"2030-05-06T12:00:00+02:00"}]
  }
}
JSON
unset LUMINOVIA_ACCESS_TOKEN LUMINOVIA_PUBLISHABLE_KEY
```

Run `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops examples_cli` to check the client against the real Accounts request handler and an OpenAPI-validated draft fixture on loopback. The [Academy course creation database suite](../../backend/tests/db/academy_course_creation.rs) checks the actual draft transaction and current-role boundary.

## Internal Portal permissions and scoped actions

Use your Internal Portal OpenAPI server URL and the publishable key. Load the current user's token. Inspect their permissions and list the members of a chat they can access. Acknowledge the published revision currently visible to that user. For cancellation, load the token of a current contact of the request's company or an authorised gross-finance account. Use your own disposable unpublished request as this action changes its state.

```bash
export LUMINOVIA_API_BASE_URL='https://portal.example.invalid/backend'
read -rs LUMINOVIA_PUBLISHABLE_KEY
read -rs LUMINOVIA_ACCESS_TOKEN
export LUMINOVIA_PUBLISHABLE_KEY LUMINOVIA_ACCESS_TOKEN

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow portal-permissions <<'JSON'
{}
JSON

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow portal-chat-members <<'JSON'
{"p_room_id":"e1111111-1111-4111-8111-111111111111"}
JSON

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow acknowledge-portal-announcement <<'JSON'
{"p_revision_id":"e2222222-2222-4222-8222-222222222222"}
JSON

read -rs LUMINOVIA_ACCESS_TOKEN
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --example-academy-workflow cancel-portal-course-request <<'JSON'
{"p_request_id":"e3333333-3333-4333-8333-333333333333"}
JSON
unset LUMINOVIA_ACCESS_TOKEN LUMINOVIA_PUBLISHABLE_KEY
```

Replace example IDs with records visible to the test user. Permissions and members are JSON arrays. Acknowledging the same visible revision again returns the original timestamp. Successful cancellation and its retry return HTTP 204 with an empty body. On HTTP errors the client writes the status and any recognised error code to stderr and exits with code 1.

## Local verification

```bash
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops examples_cli
```

The test runs both index clients, plus the curl enrolment and report commands, on a temporary loopback listener with the Edge request handler and fictional credentials. The scripts print the exact JSON body and return a nonzero exit status for HTTP errors. The [database tests](../../backend/tests/db/academy_course_index.rs) cover the persisted organisation boundaries and actual key lifecycle.

## Signed course webhook receiver

The [receiver](../../backend/crates/luminovia-ops/src/ops/webhook_receiver.rs) runs via `luminovia-ops --webhook-receiver` and opens a durable local inbox for one subscription. In **Admin → Companies → API integrations → Company webhooks** or **Academy administration → Signed course webhooks**, create a subscription for an operator-approved receiver alias. For internal customer accounting, choose **Customer accounting** and configure a separate receiver. Copy the one-time subscription signing key to the receiver's private secret store.

Customer accounting delivers separate events for a credit application, its reversal, a refund and its reversal. The receiver validates five fields before storing the event. These are the event ID, type, timestamp, version and affected customer invoice ID.

Start the receiver with the command below. For real deliveries, configure an HTTPS reverse proxy to forward `POST /course-events` and preserve its original body and signature headers. Set the full public HTTPS URL in the [worker destination map](README.md). Match the event ID in the portal delivery history to the receiver receipt’s `id`. The `receipts` command shows the latest 50 receipts. To rotate the key, revoke the old subscription, create a new subscription and restart the receiver with its signing key.

`204` acknowledges a durable entry or a verified repeat of the same event ID. Changed payload under the same ID returns `409`. Invalid signatures, expired timestamps and mismatched IDs return `401`. If the inbox cannot commit a write, `503` requests a retry. Delivery order can differ from `occurred_at`. Downstream consumers can use the event ID to make their writes idempotent. Back up the inbox and retain its entries for as long as deliveries or downstream work can be replayed.

```bash
receiver_state="$HOME/.local/state/luminovia-course-sync"
install -d -m 700 "$receiver_state"
export LUMINOVIA_WEBHOOK_RECEIVER_DB="$receiver_state/events.sqlite"
read -rs LUMINOVIA_WEBHOOK_RECEIVER_SECRET
export LUMINOVIA_WEBHOOK_RECEIVER_SECRET
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --webhook-receiver
unset LUMINOVIA_WEBHOOK_RECEIVER_SECRET

cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --webhook-receiver receipts
```

The default bind address is `127.0.0.1:8788`. Use `LUMINOVIA_WEBHOOK_RECEIVER_PORT` for a different local port.

Example HTTPS proxy

```caddyfile
events.example.invalid {
  @course_event {
    path /course-events
    method POST
  }
  handle @course_event {
    reverse_proxy 127.0.0.1:8788
  }
  handle {
    respond 404
  }
}
```

Local verification

```bash
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops webhook_receiver
```

The suites cover raw-byte HMAC verification, replay after restart, conflicting event IDs, invalid input and temporary SQLite failure. The internal and Academy PostgreSQL suites run the actual worker and the same receiver over loopback.
