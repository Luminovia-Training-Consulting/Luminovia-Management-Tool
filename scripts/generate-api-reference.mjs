/**
 * Generates API references from real replayed PostgreSQL migrations.
 * Documented signatures and grants come from the temporary database catalogue.
 */
import {readFile, writeFile} from "node:fs/promises";
import {readMigrationSourceInventory} from "./migration-source-inventory.mjs";
import {format} from "prettier";
import ts from "typescript";
import {withTestDatabase} from "./testing/database.mjs";

/** Load the actual published account contract without maintaining a second route list. */
async function accountOperations() {
    const source = await readFile(
        new URL("../supabase/functions/accounts/openapi.ts", import.meta.url),
        "utf8",
    );
    const compiled = ts.transpileModule(source, {
        compilerOptions: {
            module: ts.ModuleKind.ESNext,
            target: ts.ScriptTarget.ES2022,
        },
    }).outputText;
    const {accountOpenApi} = await import(
        `data:text/javascript;base64,${Buffer.from(compiled).toString("base64")}`
        );
    return Object.entries(accountOpenApi.paths).flatMap(([path, methods]) =>
        Object.entries(methods).map(([method, operation]) => ({
            method: method.toUpperCase(),
            path: path.replace(/^\/v1/, "") || "/",
            purpose: operation.summary,
        })),
    );
}

await withTestDatabase("api_reference", async ({sql}) => {
    const rows = JSON.parse(
        await sql(
            `select jsonb_agg(jsonb_build_object('name', p.proname, 'args', pg_get_function_arguments(p.oid), 'result', pg_get_function_result(p.oid), 'authenticated', has_function_privilege('authenticated', p.oid, 'EXECUTE'), 'anon', has_function_privilege('anon', p.oid, 'EXECUTE'), 'service', has_function_privilege('service_role', p.oid, 'EXECUTE'), 'definer', p.prosecdef) order by p.proname, pg_get_function_identity_arguments(p.oid))
             from pg_proc p
                      join pg_namespace n on n.oid = p.pronamespace
             where n.nspname = 'public'
               and p.prokind = 'f'
               and not exists(select 1 from pg_depend d where d.classid = 'pg_proc'::regclass and d.objid = p.oid and d.deptype = 'e')`,
        ),
    );
    const restRows = JSON.parse(
        await sql(`select coalesce(jsonb_agg(jsonb_build_object(
      'name',c.relname,
      'kind',case when c.relkind in ('v','m') then 'view' else 'table' end,
      'rls',c.relrowsecurity,
      'select',has_table_privilege('authenticated',c.oid,'SELECT') or has_any_column_privilege('authenticated',c.oid,'SELECT'),
      'insert',has_table_privilege('authenticated',c.oid,'INSERT') or has_any_column_privilege('authenticated',c.oid,'INSERT'),
      'update',has_table_privilege('authenticated',c.oid,'UPDATE') or has_any_column_privilege('authenticated',c.oid,'UPDATE'),
      'delete',has_table_privilege('authenticated',c.oid,'DELETE'),
      'columns',(select coalesce(jsonb_agg(a.attname order by a.attnum),'[]'::jsonb)
        from pg_attribute a where a.attrelid=c.oid and a.attnum>0 and not a.attisdropped
        and (has_column_privilege('authenticated',c.oid,a.attname,'SELECT')
          or has_column_privilege('authenticated',c.oid,a.attname,'INSERT')
          or has_column_privilege('authenticated',c.oid,a.attname,'UPDATE')))
    ) order by c.relname),'[]'::jsonb)
    from pg_class c join pg_namespace n on n.oid=c.relnamespace
    where n.nspname='public' and c.relkind in ('r','p','v','m')
      and not exists(select 1 from pg_depend d where d.classid='pg_class'::regclass and d.objid=c.oid and d.deptype='e')
      and (has_table_privilege('authenticated',c.oid,'SELECT,INSERT,UPDATE,DELETE')
        or has_any_column_privilege('authenticated',c.oid,'SELECT,INSERT,UPDATE'))`),
    );
    const migrations = await readMigrationSourceInventory(
        new URL("../supabase/migrations/", import.meta.url),
    );
    const accountRoutes = await accountOperations();
    // Defaults are PostgreSQL expressions; escape table delimiters rather than changing signatures.
    const cell = (value) =>
        String(value).replaceAll("|", "\\|").replaceAll("\n", " ");
    const grant = (row) =>
        [
            row.authenticated && "authenticated",
            row.anon && "anon",
            row.service && "service_role",
        ]
            .filter(Boolean)
            .join(", ") || "No listed API role";
    const text = `# Platform API reference

The [native route registry](architecture/revamp/native-api.md) lists the Rust endpoints, methods and required gateway settings. The SQL signature inventory below describes the compatibility baseline. It is generated from a disposable replay of **${migrations.count} migration files** through version **${migrations.latestVersion}**, containing **${rows.length} application public functions** and **${restRows.length} authenticated REST relations**. It excludes extension-owned functions and relations. Source fingerprint (SHA-256 of the ordered JSON version/source-hash list): \`${migrations.fingerprint}\`.

Regenerate with \`PORTAL_DB_CONTAINER=<owned-test-container> node scripts/generate-api-reference.mjs\`. The generator creates and drops a random database; it never inspects user records. Use an owned isolated test container, following [local setup](README.md#run-locally). Replay uses SQL Auth helpers, so this inventory alone does not verify native Auth, HTTP gateway availability, business eligibility or deployment. [Validation workflow](CONTRIBUTING.md#set-up-and-check) and current QA results define that evidence.

## Base URLs and authentication

Open /api while signed in to find the documentation, a read-only Swagger reference and the OpenAPI download. **Open example** selects the read for your own settings. The explorer at /api/docs starts with requests disabled. Authorization uses the current account's short-lived access token and the configured publishable key. Copyable Swagger commands omit the injected credentials. A direct operation link carries its HTTP method and documented path between /api/docs and /api/swagger. Download the document from /api/openapi.json. It includes reviewed HTTP and Premium LMS contracts plus the native RPCs discovered in browser calls and verified against the migrated database. Credential exchange, backend integrations and RPCs that issue secrets or accept mail credentials appear in the download. Use the catalogue below for other native signatures.

The generated schemas describe named arguments, omission of database-defaulted arguments, SQL result types and the REST gate for participant and guest sessions. The Internal OpenAPI adds operation-specific authority, input rules, success forms and error descriptions. Where an old SQL default cannot satisfy current business validation, the contract identifies the parameter callers must supply. To refresh the machine-readable native catalogue, run \`PORTAL_DB_CONTAINER=<owned-test-container> node scripts/native-rpc-catalogue.mjs\` after changing a browser RPC call, argument, result, grant or REST role gate. The isolated API surface check compares the checked-in catalogue with a fresh replay.

Send POST /functions/v1/human-login with JSON fields identifier and password. The identifier must be the existing verified email address. Use the returned access_token for subsequent API calls and protect the refresh_token. Invalid credentials return 401 and exhausted attempt budgets return 429. For password recovery, request a link using the verified email address through native Auth.

Paths below are relative to the configured Supabase API URL, not necessarily the website origin. Local development normally uses \`http://127.0.0.1:54321\`; a selfhost gateway can expose the API beneath \`/backend\`. Read \`VITE_SUPABASE_URL\` from the approved environment rather than hard-coding a deployment hostname.

Use Supabase Auth for invitation-only password login, recovery, sessions and password/email changes. The portal submits authenticated password changes with the initiating account's native session and validates the returned account before updating the screen. Protected operations check the current active account, database role and resource scope. Authenticated API requests carry the public \`apikey\` and \`Authorization: Bearer <user-access-token>\`. Service-role keys are server-only. Database roles, active status and current resource membership remain authoritative on every operation; neither user metadata nor a submitted user ID grants access.

## HTTP methods for Portal workflows

The Swagger method filters count all matching operations in the current edition, including matches on later pages. Use GET for reads, PUT for updates to a known record or setting, PATCH for supported partial changes and DELETE for supported removals and revocations. Creation, publishing, claims and finance commands keep their established POST contracts. Existing POST clients remain compatible. Reads that record an audit receipt also keep POST.

Reviewed HTTP aliases are relative to the configured Supabase API URL:

| Method | Example path | Input |
| --- | --- | --- |
| GET | /functions/v1/portal-api/v1/course_workspace | One optional URL-encoded JSON object named input. Supply the RPC arguments required by the operation. |
| PUT | /functions/v1/portal-api/v1/save_ui_preferences | JSON object with the current update parameters. When the same RPC can also create, PUT requires an existing record ID. |
| PATCH | /functions/v1/portal-api/v1/mark_notifications | JSON containing the IDs or cutoff and the requested read state. For versioned edits such as manage_job_offer, send the current version and the documented edit action. |
| DELETE | /functions/v1/portal-api/v1/delete_forum_post | JSON object with the exact target and required revision. The operation keeps its domain-specific deletion or withdrawal behavior. |
| DELETE | /functions/v1/accounts/v1/deletions/confirm | JSON object with plan_id, request_id and confirmation set to DELETE. Create the actor-bound preview first. |

Multi-action workflows can expose PUT and DELETE on the same path with a method-specific action field. For example, manage_wiki_attachment uses p_remove=false with PUT and p_remove=true with DELETE. For subscribe_forum_thread, use p_subscribed=true with PUT and false with DELETE. Course enrolment removal, course material removal and completion revocation have explicit DELETE branches. A conflicting action is rejected with 400 before the database operation is called.

The native-session aliases pass the original RPC arguments through the caller's live session and existing authorization rules. They never grant table-level CRUD or replace permission checks. Scope, conflict handling, audit and reviewed deletion dependencies stay with their existing operations. Authenticated clients must use the current publishable API key and user bearer token. Sensitive inputs and credential issuance keep their original POST contracts. Consult the edition-specific schema and operation descriptions for the full list. Alias responses include a server-generated \`X-Request-Id\` for restricted operator diagnostics. Native failures retain the HTTP status and stable PostgreSQL or PostgREST \`code\`; upstream messages, hints and details are omitted. Serialization conflicts keep their HTTP 409 mapping.

### Account planning API tokens

An internal administrator can grant planning scopes and issue or revoke expiring tokens for an eligible account under **Administration → Accounts → API access**. Copy the full credential at issue and store it in a secret manager. The credential is for server requests. Current account activation, native permissions, token expiry, revocation and configured privileged MFA requirements apply on every call. Removing a scope revokes affected tokens.

| Method | Path | Scope and input |
| --- | --- | --- |
| GET | /functions/v1/portal-api/v1/token_planning_targets | planning.read. Send the JSON arguments in the input query parameter. |
| PATCH | /functions/v1/portal-api/v1/token_planning_plan | planning.read for reads and planning.write for updates, including rehearsals. Send p_document, p_request_id and p_apply as JSON. |

Send \`Authorization: Bearer <account-planning-token>\` and omit the browser Origin header. These routes cover existing course templates, courses and assignments. Updates require native revisions and remain subject to the action's authority and audit. Creation, publication, archiving and deletion use the native signed-in workflows. Use \`p_apply: false\` to rehearse, and keep the original request ID and payload to retry an uncertain apply. Inspect the download at \`/api/openapi.json\` for request and response schemas. [Account planning API guide](GUIDE.md#account-planning-api-tokens)

## Account HTTP facade

Base: \`/functions/v1/accounts/v1\`. Machine-readable OpenAPI: \`/functions/v1/accounts/openapi.json\`; owning contract: [openapi.ts](../supabase/functions/accounts/openapi.ts), enforced by [handler.ts](../supabase/functions/accounts/handler.ts).

| Method | Path relative to facade base | Purpose |
| --- | --- | --- |
${accountRoutes.map(({method, path, purpose}) => `| ${cell(method)} | ${cell(path)} | ${cell(purpose)} |`).join("\n")}

The facade permits allowlisted browser Origins; authenticated non-browser clients may omit Origin. This exception does **not** apply to all Edge Functions: files and course-documents require an exact approved Origin. The account handler returns safe errors and checks request bodies before forwarding caller-scoped RPCs. Role editing, activation, deletion and own-account changes have distinct current-authority guards; consult the operation schema and owning handler. A send timeout retains its invitation reservation for reconciliation; it does not imply delivery or authorise an automatic resend.

For a reviewed role change, send the last-read role set as \`expected_roles\` with the desired \`roles\`. If the role set changed, HTTP 409 with \`account_access_conflict\` leaves the account and optional placement unchanged. Reload the account and review the change before resubmitting. Callers using the native API can submit the same comparison through \`set_account_roles_checked\`.

## Permanent deletion

Permanent deletion requires current database capability and live resource authority. In the internal portal, staff with company management permission can request deletion of an individual organisation contact through the same preview and confirmation. Eligible active course and dispatch contact references can be reassigned to a replacement in the same company or explicitly cleared with \`reassign_organisation_contact\`. Request a fresh preview after applying the choice. Preview and confirmation recheck actor-bound dependencies; accepted financial references and private-resource ACLs remain authoritative. The account Edge facade uses a database-issued execution permit for exact all-version native Storage cleanup and Auth hard deletion, drains active writer leases and returns completed only after verified absence. Pending receipts survive reload through the own permitted operations projection. Company jobs require consistent current organisation links; former lecturer claims do not grant staff job/file access. No trash or restore is provided. Read [the deletion contract](GUIDE.md#section-permanent-deletion).

## Integration-only website enquiries

\`POST /functions/v1/website-enquiries\` is an explicitly configured server-to-server intake, separate from the bearer-authenticated management facade. The normal gateway public-key/JWT boundary remains enabled; the function additionally requires a private \`X-Luminovia-Integration-Token\` header. Never embed that credential in a browser bundle, public Website or \`VITE_\` variable. The feature starts disabled; reviewed private token, exact Website origin and privacy-notice version are required to enable it. It issues no CORS permission. Server calls may omit Origin; an Origin that is present must exactly match the configured value.

The closed JSON payload contains a stable \`submission_id\` UUID, bounded company/contact/email/topic/message/preferences fields, recognised IANA time zone, \`de\`/\`en\` locale, the configured \`privacy_notice_version\` and literal \`consent: true\`. Actual streamed bodies are limited to 24,000 bytes. Only a confirmed durable database result returns \`202 {"received":true,"receipt":"<submission-id>"}\`; no internal enquiry or customer ID is exposed. Identical retries return the original receipt; changed retries return 409. Persistent sender limits reject new submissions over 10 per minute or 100 per rolling day.

Management uses current capability-protected \`enquiry_context\`, \`enquiry_inbox\`, \`enquiry_detail\` and versioned decision/conversion RPCs from the inventory below. Read [WEBSITE_ENQUIRIES](GUIDE.md#section-website-enquiries) and the [deployed handler](../supabase/functions/website-enquiries/handler.ts) for exact fields, error envelopes, permissions and public-activation prerequisites. The download includes the server-only intake contract. The separate [Website relay](https://github.com/Luminovia-Training-Consulting/Website/tree/main/integrations/portal-enquiry) keeps the intake secret on the server and has independent activation settings.

## Native RPC use

Send \`POST /rest/v1/rpc/{name}\` with a JSON object whose keys match the parameter names below, or call \`supabase.rpc(name, args)\`. Defaults are shown as SQL expressions; omit optional JSON keys to use them. SQL \`NULL\` corresponds to JSON \`null\`. UUIDs and instants are JSON strings; arrays are JSON arrays. \`jsonb\` payload validation is defined by the owning migration/feature contract, not inferred from the SQL type. PostgREST returns structured errors; Edge Functions use their own safe error envelopes. Do not treat every 2xx response as a business confirmation: claim RPCs return semantic outcomes such as filled, conflict or terms-changed inside their result.

The OpenAPI distinguishes HTTP 204 with no body from a result returned as JSON. Read the operation's error code as well as the HTTP status. A stale \`manage_job_offer\` version returns SQLSTATE \`40001\` through PostgREST's HTTP 500 mapping. Reload the resource and review its new state before submitting a fresh request. Keep the original request UUID for an identical retry where the operation supports idempotency. See the [PostgREST status mapping](https://docs.postgrest.org/en/v14/references/errors.html#http-status-codes) and [Internal Portal examples](../scripts/examples/README.md#internal-portal-permissions-and-scoped-actions--berechtigungen-und-aktionen-im-internen-portal).

Example (existing authorised job and reviewed current quote required):

\`\`\`ts
const { data, error } = await supabase.rpc("claim_job", {
  p_job_id: selectedJobId,
  p_idempotency_key: operationId,
  p_terms_version: reviewedTermsVersion,
});
if (error) throw error;
// Inspect the returned status before showing confirmed allocation.
\`\`\`

Keep a retry's operation UUID and reviewed payload stable. Version/cursor conflicts require a fresh authorised read and renewed consent where applicable. Accepted rates, currencies, contract versions and session snapshots are immutable. Monetary values remain in their original currency. See [job lifecycle](GUIDE.md#section-job-lifecycle), [role-specific pricing](GUIDE.md#section-delegated-roles-pricing) and [discovery](GUIDE.md#section-job-discovery).

## Implemented feature and configuration entry points

The same account JWT can call the listed public RPCs, the account facade, and RLS-protected REST tables where the owning feature uses them. These are representative entry points, not an assertion that every target requirement is implemented. Function signatures and effective grants appear below; the current actor's permission, membership, version and business result must still be checked. The [feature catalogue](FEATURES.md) records missing product capabilities.

| Product area | Read / action API | Configuration API or current limit |
| --- | --- | --- |
| Dashboard and discovery | \`job_dashboard\`, \`teaching_day\`, \`unified_search\` | \`dashboard_preferences\`, \`save_dashboard_preferences\` |
| Accounts and profiles | Account HTTP facade, \`person_profile\`, \`own_profile_details\` | \`save_profile_details\`, \`save_managed_profile\`, \`save_contact_visibility_preferences\`; no public self-registration |
| Taxonomy | \`taxonomy_catalogue\` | \`save_taxonomy_topic\`, \`set_taxonomy_topic_archived\` under current management authority |
| Organisations and contacts | \`client_organisations\`, \`save_organisation\`, \`save_organisation_contact\` | Account organisation membership uses the facade; private contact visibility remains scoped |
| Organisation onboarding | \`create_account_organisation\` | Creates a standard profile with current organisation-management authority. A repeated request for the same actor and name returns the same organisation ID, which the account facade uses for membership. |
| Courses and requests | \`course_workspace\`, \`save_course_template\`, \`save_course_run\`, \`create_course_run_job\`, \`client_requests\` | \`set_course_visibility\` and current resource permissions govern publication and access |
| Course preparation and class log | \`course_readiness_overview\`, \`course_readiness\`, \`course_lesson_log_list\`, \`course_lesson_log_detail\` | The readiness overview returns compact progress cards for authorised managers and lecturers. Its history option includes eligible courses that ended in the last 30 days. Use the exact \`course_readiness\` read for tasks and documents. \`save_course_teaching_outline\` links the assigned lecturer's scanned version. An authored written exam, a scheduled exam, a linked clean exam paper or an explicit decision through \`confirm_course_without_exam\` completes the exam check. \`sign_course_lesson_log\` stores a reviewed lesson entry. Company access is limited to signed entries for its courses. |
| Jobs and allocation | \`job_discovery\`, \`job_detail\`, \`claim_job\`, \`manual_assignment_candidates\`, \`manual_assign_job\` | \`manage_job_offer\`, \`save_job_view\`; subjects OR within selection, history is opt-in, upcoming offers default to next-start order; only a confirmed complete-block transaction allocates |
| Calendar and availability | \`global_calendar_events\`, \`my_availability\`, \`import_my_calendar\`, \`export_my_calendar\` | \`manage_global_event\`, \`save_lecturer_availability\`; import creates private appointments, not a continuing feed |
| Chat and collaboration | \`chat_rooms_list\`, \`chat_messages\`, \`send_message\`, \`chat_mention_candidates\` | \`update_chat_group_settings\`, \`set_chat_pin\`, \`set_topic_invitation_only\`; membership is authoritative |
| Files and documents | \`document_discovery\`, \`reserve_document\`, files and course-documents gateways | \`save_document_organisation\`; private bytes require current version access and format validation |
| Contracts | \`contract_records\`, \`acknowledge_contract\`, \`assignment_confirmation\` | \`register_executed_contract\`, \`set_contract_status\`; receipt is not an electronic signature |
| Wiki and forum | \`wiki_pages_list\`, \`wiki_page\`, \`wiki_course_templates\`, \`forum_threads_list\` | \`save_wiki_page\`, \`manage_wiki_course_template\`, \`save_knowledge_category\`, \`moderate_forum_thread\` |
| Finance | \`finance_earnings\`, \`finance_forecast\`, \`invoice_records\`, \`invoice_record\`, \`invoice_payments\`, \`finance_statement\`, \`submit_invoice\` | \`lecturer_compensation\`, \`save_lecturer_compensation\`, \`request_invoice_review\`, finance-only \`invoice_review_cases\`/\`resolve_invoice_review_request\`, \`record_invoice_payment\`; no bank transfer or tax engine |
| Notifications | \`notification_inbox\`, \`attention_preferences\`, \`announcements\` | \`save_notification_preferences\`, \`save_attention_preferences\`, \`manage_announcement\`; external delivery needs separately operated workers |
| Personal UI | \`ui_preferences\`, \`get_my_calendar_color_preferences\` | \`save_ui_preferences\`, \`save_my_calendar_color_preferences\` changes only the caller's validated event palette with an expected version |
| Administration | \`admin_audit_events\`, \`control_center\`, deletion facade | Current role rules, 30-day operational audit and separate confirmed administrator clear |

### Recent settings and action contracts

- \`dashboard_financial_summary\` without arguments returns totals. For managers with gross-finance access, the native summary includes priced internal work once per job at the first confirmed assignment with an unreleased slot. The platform amount deducts the applicable lecturer fee. With \`p_projection: "inputs"\`, group the entire array by kind, organisation and currency, adding amount and accepted_gross separately in cents. Company users and snapshots above 512 source records retain complete grouped totals. No personal identities or job details are returned.
- \`finance_forecast\` preserves the full monthly scenario and payment projection. Use \`p_projection: "confirmed"\` to return the currencies and totals for accepted work in the selected window. The browser_confirmed and browser_payments projections require probability zero and omit open positions. For these projections the browser subtracts priced_lecturer_cost from accepted_gross_known using integer cents. Only browser_payments includes invoice payments of the two. All projections check current finance permission. Gross amounts and margin additionally require gross-finance permission.
- \`invoice_record(p_invoice_id,p_all)\` returns an array with the matching invoice, or an empty array when it is unavailable in the requested scope. The scope defaults to the caller’s own invoices. Set \`p_all\` to true with current \`finance.manage\` authority. Its row uses the same contract as \`invoice_records\`. Gross-finance staff use \`accounting_customer_settlement(p_invoice_id)\` for one company invoice’s reference, authorised PDF identifiers, payment entries and reversals alongside its current net balance. The company-scoped settlement response exposes its current balances. The file download rechecks document access.
- \`invoice_history\` reads filtered invoice pages with the same own or \`finance.manage\` scope. Pass a local date for due-priority sorting or null for a chronological export. Pass \`next_cursor\` unchanged with the same filter and date until the cursor is null. \`invoice_history_overview\` supplies complete currency totals and labels separately from the page, with up to twelve recent issue months for each currency.
- \`finance_earnings_snapshot\` returns the complete earnings projection as one JSON array. Omit \`p_claim_id\` for the authorised list or provide the claim ID for one assignment. The signed-in lecturer's own scope is the default. \`p_all: true\` requires \`finance.manage\`. The table-valued \`finance_earnings\` remains available for existing integrations, and the snapshot accepts filters in a POST body.
- \`assignment_change_cases_page\` returns up to 40 permitted case summaries and the next cursor. Use \`p_history\` to select open or resolved cases, or pass null with an exact \`p_job_id\` or \`p_claim_id\` to see both. Continue with the paired \`p_after_at\` and \`p_after_id\` and the same scope. \`p_company_only\` narrows the read to the current company path. Use \`assignment_changes(p_id)\` for a permitted case's complete detail.
- \`commission_report_snapshot\` reads the full commission report within the existing gross-finance permission as one JSON array. Add an organisation ID in the POST body to restrict the report to that company. The original table-valued \`commission_report\` remains available for integrations.
- \`finance_earnings_export\` returns the complete authorised earnings list with the seven CSV source fields. It uses the same personal or \`finance.manage\` scope as \`finance_earnings\`. Amounts are exact decimal strings in their original currency.
- \`job_discovery\` with \`p_projection: "card"\` returns description excerpts and appointment counts with the same filters and cursor as the detailed page. Read \`job_detail(p_job_id)\` for the authorised exact offer and its terms. Omitting the projection retains the existing detailed page.
- \`accounting_customer_claims_page\` searches eligible customer invoice agreements by assignment title or company name and requires \`finance.gross.read\`. The default size is 40. When \`has_more\` is true, continue with the last row’s \`accepted_at\` and \`claim_id\` as \`p_before_at\` and \`p_before_id\`. Restart the cursor when changing the search.
- \`accounting_invoice_search\` searches the same authorised register as \`accounting_invoices\` by invoice number or customer company name. It selects a bounded page before reading invoice evidence. Continue with the last record’s \`created_at\` and \`id\` and keep the source and literal search unchanged until starting a new cursor.
- \`course_exam_state\` accepts \`p_projection: "navigation"\` for the availability and grading flags. The default projection returns the permitted details. Current course, licence and role rules apply to both projections. The course workspace's \`browser_compact\` projection defers the reviewed-file options until the sharing action is opened.
- \`my_course_workspaces\` retains the authorised no-argument list. Send \`p_after_starts_at\`, \`p_after_id\`, and \`p_search\` as named JSON parameters to page through up to 40 visible courses per response. Send both cursor fields as null on the first page. Pass the returned cursor timestamp and UUID unchanged to continue, or restart with both null when changing the search.
- \`wiki_course_templates(p_page_id)\` selects the current draft revision for the page owner or a current \`wiki.manage\` actor, and the published revision for other permitted readers. Every returned template is filtered by the caller's current template permission. \`manage_wiki_course_template(p_page_id,p_revision,p_template_id,p_remove)\` changes only an unpublished draft at the observed revision; callers must be able to edit the wiki page and read the template. The 20-reference limit, revision check and published-snapshot boundary are enforced by the database.

- \`lecturer_compensation(p_user_id)\` returns the current private mode, percent, daily rate, currency, version and \`is_customized\` flag only to an authorised gross-finance administrator. With no personal override, the percentage inherits the current regular- or senior-lecturer policy (50 percent only when no policy is configured); the fixed daily fallback is EUR 200. \`save_lecturer_compensation\` requires \`p_mode\` \`percent\` or \`daily\`, percent 0–100 with two decimals, nonnegative daily rate with two decimals, \`EUR\`, \`AUD\`, \`USD\` or \`CHF\`, and the observed \`p_expected_version\`. Quotes for published role-split offers use their captured lecturer/senior percentage unless a personal override exists. A version conflict requires reload; saved settings never edit accepted deals. A daily-rate currency/budget mismatch makes a quote unavailable.
- \`staff_lecturer_finance_assignments\` reads confirmed teaching assignments overlapping the inclusive date range in the signed-in finance actor's time zone. Send the lecturer ID and dates in the JSON body. When \`next_cursor\` is returned, pass its \`at\` and \`claim_id\` as \`p_after_at\` and \`p_after_claim_id\` to continue the same selection. The first page includes counts by delivery state and full agreed fees by currency for all matching assignments. Named assignments show the unchanged recorded customer price and the platform share from the latest accepted financial amendment or original agreement. These amounts require \`finance.gross.read\` and remain empty when no recorded prices exist. Each page carries \`can_gross\` as the current gross access indicator. Use \`staff_lecturer_finance_report\` for monthly amounts attributed to the first active session, invoice issue date or actual payment date. Monthly customer prices and platform shares use the original ledger. A job ID is supplied for navigation when the current actor can read that job.
- Lecturer finance downloads use \`luminovia.lecturer-finance/2\`. Both formats contain the full assignment list and monthly figures in their original currencies. CSV uses \`record_type=assignment\` for named assignment rows. JSON places them at \`assignments.items\` and their totals at \`assignments.summary\`. Each named assignment shows its whole fee. The \`fee_in_period\` flag indicates whether its first active session and the corresponding fee fall within the selected period for monthly reporting. The download checks current finance access after reading the assignment pages. [Lecturer finance report](GUIDE.md#lecturer-finance-report)
- \`manual_assignment_candidates(p_job_id,p_search)\` returns at most 50 active lecturer candidates with eligibility, quote where permitted and the current terms version. \`manual_assign_job\` requires the selected lecturer, reviewed terms version, observed job lifecycle version and stable request UUID. Inspect \`status\`: \`confirmed\` with \`claim_id\`, or a refusal such as \`filled\`, \`conflict\`, \`not_eligible\`, \`terms_changed\`, \`quote_unavailable\` or \`unavailable\`. A 2xx transport response alone is not allocation.

Teaching subjects, languages and qualification evidence inform matching. Ordinary acceptance and direct assignment require the applicable active lecturer or company agreement, current terms, capacity and a conflict-free schedule. A missing agreement is reported as \`prerequisite_missing\` on ordinary allocation paths. Publication audience and existing explicitly authorized exception rules continue to apply.
- \`import_my_calendar(p_events)\` accepts an array of 1–500 reviewed appointments. Each object supplies UID, title, start/end instants and IANA time zone; optional description is bounded. It returns \`created\` and \`skipped\` counts. The server derives the owner from the JWT, ignores duplicate import identities and rolls back the entire batch on invalid input or confirmed-assignment overlap. Recurrence expansion and preview are client-side; no subscription is created.
- \`POST /functions/v1/accounts/v1/users\` creates one account with email, display name, transient password, role and idempotency UUID; company accounts additionally need an organisation. Passwords must be 8–128 characters and include uppercase/lowercase letters, a digit and one supported symbol, matching the configured Auth character classes. Its \`201\`/\`200\` response confirms the current request, while \`409\` indicates unresolved/conflicting creation and \`502\` means creation was not confirmed. It sends no invitation. Refer to the machine-readable schema for exact fields and role values.
- \`GET /functions/v1/accounts/v1/me\` includes the caller's stable \`luminovia_user_id\` in the own-profile projection. \`GET /functions/v1/accounts/v1/users\` includes that same field in its bounded \`users.manage\`-authorized directory; the ID is a display reference, not an account lookup or proof of permission. Permission-filtered \`people_directory\` and \`person_profile\` projections include IDs only for profiles the caller may already read.
- Mail administration is restricted by the current \`mail.settings.manage\` permission. \`get_mail_configuration()\` returns versioned SMTP/optional IMAP metadata and credential-presence flags, never usernames or passwords. \`save_mail_configuration(p_expected_version,p_smtp,p_imap)\` validates approved public DNS names, paired ports/TLS, sender metadata and version conflicts; credentials are written to Vault and are write-only. \`queue_mail_connection_test(p_protocol)\` creates a short-lived audited request. The authenticated \`mail-admin\` Edge operation checks SMTP/IMAP through the private relay. An SMTP request with send_to_self set to true sends a fixed test message to the authenticated caller’s confirmed account address. The response contains an allowlisted result code. Its GET method reports the configured relay and invitation switches for authorized administrators. \`get_mail_delivery_transport()\`, \`claim_mail_connection_test\` and \`complete_mail_connection_test\` are service-role-only internal relay contracts and are not browser operations.
- \`submit_invoice(p_number,p_claim_ids,p_document_version_id,p_issued_on,p_due_on,p_client_id)\` requires an owned accepted block, a clean exact PDF version and the final scheduled assigned-session end. Attendance and quizzes are not prerequisites; cancelled, partially released or schedule-mismatched blocks return \`invoice_review_required\`. When \`p_due_on\` is omitted it defaults to issue date plus 30 days; an explicit valid date is preserved. \`my_invoice_review_candidates()\` and \`request_invoice_review(p_claim_id,p_request_id)\` expose/request only the lecturer's own review cases; \`invoice_review_cases()\` and \`resolve_invoice_review_request(p_request_id,p_note)\` require current \`finance.manage\`. Review resolution records a note only; it does not create an invoice, change accepted amounts, or record payment.
- \`get_my_calendar_color_preferences()\` returns the caller's own light event-color palette and version; a missing row has safe light defaults. \`save_my_calendar_color_preferences(p_expected_version,p_personal_event_color,p_assignment_event_color,p_customer_event_color)\` accepts only one of the fixed contrast-tested swatches for each category and uses compare-and-set versioning. Color values are not visible to administrators or other accounts through the preference RPC.

\`ui_preferences()\` returns \`{language:"de"|"en",theme:"system"|"light"|"dark",sidebar_collapsed:boolean,version:number}\` for the authenticated account. \`save_ui_preferences(p_patch)\` accepts a nonempty object containing any subset of \`language\`, \`theme\` and \`sidebar_collapsed\`; unknown keys, nulls and invalid values fail. The actor is derived from the access token. A language patch also updates \`profiles.locale\`, which is used by email/push workers. The browser retains a best-effort local choice before login and if an API request fails; a successful account read supplies the next signed-in session's choices. Concurrent writes to the same personal field use last committed write, while patches to different fields preserve each other.

For the other implemented personal settings, read the matching getter first and use its returned \`version\` as \`p_expected_version\` where the save function requires one. Common JSON payload contracts:

| Read / save RPC | Save request shape | Owning validation |
| --- | --- | --- |
| \`dashboard_preferences\` / \`save_dashboard_preferences\` | \`p_payload:{widget_order:["teaching_day","activity","contracts","files","followups"],hidden_widgets:[]},p_expected_version:number\`; order is a permutation of the five IDs | [dashboard schema](../src/features/dashboard/personal-api.ts) |
| \`notification_preferences\` / \`save_notification_preferences\` | \`p_payload:{chat:boolean,forum:boolean,job_updates:boolean,reminders:boolean,events?:boolean,invoices?:boolean},p_expected_version:number\` | [notification schema](../src/features/notifications/api.ts) |
| \`notification_channel_preferences\` / \`save_notification_channel_preferences\` | \`p_payload:{email:{…},push:{…}},p_expected_version:number\`; read the available category switches and use version zero for the first save | [channel preferences schema](../src/features/notifications/channel-preferences-schema.ts) |
| \`attention_preferences\` / \`save_attention_preferences\` | \`p_payload:{enabled:boolean,start_time:"HH:mm",end_time:"HH:mm",time_zone:"Europe/Berlin"},p_expected_version:number\`; times must differ | [attention schema](../src/features/notifications/attention-api.ts) |
| \`delivery_preferences\` / \`save_delivery_preferences\` | \`p_payload:{email_enabled:boolean,quiet_start:null|"HH:mm",quiet_end:null|"HH:mm",time_zone:"Europe/Berlin"},p_expected_version:number\`; quiet times are both null or both distinct valid times | [delivery schema](../src/features/notifications/delivery-api.ts) |

The listed zone is an IANA example, not a required location. Save responses return the current settings and version. A stale version is a conflict requiring reload; supplied JSON still undergoes server-side validation. The source schemas and owning SQL define further constraints.

The \`get_welcome_progress\`/\`save_welcome_progress\` API retains private account welcome progress. Offline calendar snapshots and browser push permission/device state depend on the local device; authorized calendar data and push subscriptions are available through their respective APIs. ICS file parsing, recurrence preview and CSV/ICS byte generation are client-side transforms of authorized API data; external clients may submit the normalized \`import_my_calendar\` array and consume \`export_my_calendar\`/finance projections. These client transforms do not grant extra data access.

For private customer installation settings, \`POST /rest/v1/rpc/academy_customer_setup\` takes \`p_organisation_id\` on reads. The reply contains \`revision\` and \`settings\`, with zero and null for a new company. On writes send both \`p_expected_revision\` and the complete \`p_settings\` object. Its fields follow the [operator settings input](../deploy/academy/customer-draft.example.json), with \`purpose: customer\` and a reviewed external HTTPS origin. The server validates the selected company's initial administrator and rejects stale writes with 409. Only current internal administrators and owners may call it. Settings are operator input for the existing signed provisioning process.

## Replayed authenticated REST relations

For a direct Data API call, use \`/rest/v1/{relation}\` with the same JWT and public API key. The methods below reflect effective \`authenticated\` PostgreSQL table/column grants at replay time: GET=SELECT, POST=INSERT, PATCH=UPDATE, DELETE=DELETE. The column list is the grant-visible union for those methods, **not** a per-method write schema. RLS, current actor/resource checks, constraints and column-specific grants can further deny a row, operation or field; a listed method does not promise a successful call for every account. Views use their own security definition rather than table RLS. The runtime gateway's generated OpenAPI and owning migration define exact request/filter/response shapes.

| Relation | Kind | Granted methods | Table RLS | Grant-visible columns |
| --- | --- | --- | --- | --- |
${restRows.map((row) => `| ${cell(row.name)} | ${row.kind} | ${[row.select && "GET", row.insert && "POST", row.update && "PATCH", row.delete && "DELETE"].filter(Boolean).join(", ")} | ${row.kind === "view" ? "view definition" : row.rls ? "enabled" : "disabled"} | ${cell(row.columns.join(", "))} |`).join("\n")}

## Replayed public function inventory

The grants column reports effective PostgreSQL EXECUTE privileges for the three listed API roles, including inherited PUBLIC grants. It is **not** a permission grant to the current person and does not describe gateway routing. Private implementations are intentionally excluded. Application wrappers remain security-invoker; trusted server-only routines still require reviewed callers. SQL return types describe database shape; resource-specific JSON fields and error codes belong to the owning feature/migration.

| RPC | Parameters, SQL types and defaults | SQL result | Effective EXECUTE roles | Security |
| --- | --- | --- | --- | --- |
${rows.map((row) => `| ${cell(row.name)} | ${cell(row.args || "none")} | ${cell(row.result)} | ${grant(row)} | ${row.definer ? "DEFINER" : "INVOKER"} |`).join("\n")}

## Files and printable documents

All private responses use no-store semantics and current resource checks. IDs are selectors, never access tokens. The [files gateway](../supabase/functions/files/index.ts) accepts \`POST /functions/v1/files\` with an approved Origin and bearer JWT:

- For a multipart upload, send \`file\`, \`client_id\` and optionally \`scope\`, \`kind\`, \`room_id\`, \`job_id\`, \`replace_id\` and \`owner_id\`. Participant course chat attachments require \`scope=room\`, \`kind=chat\`, the current participant course \`room_id\`, \`message_only=true\` and \`course_chat=true\`. RPCs validate targets, rights, quotas and retry identity. Actual byte and format validation, exact stored-byte integrity and private quarantine precede file availability. Format validation is the default. An installation with required [malware scanning](FILE-MALWARE-SCANNING.md) releases only new uploads with a clean verdict. A blocked upload returns HTTP 422 with \`scan_rejected\`. An unavailable scanner returns HTTP 503 with \`scanner_unavailable\` and retains the private quarantined bytes for a retry with the same client ID.
- JSON exact-version download: \`{ "action": "download", "id": "<document-id>", "version_id": "<version-id>" }\`; omitting \`version_id\` selects the current version. Rights are rechecked around private Storage reads.
- Avatar: \`{ "action": "avatar", "user_id": "<profile-id>", "version_id": "<version-id>" }\` binds the response to the selected version; the optional field preserves compatibility for older callers. Stale requested versions are rejected before metadata or Storage reads, successful responses confirm \`X-Avatar-Version\`, and the current selection and visibility are rechecked after Storage.
- Qualification evidence: \`{ "action": "qualification_evidence_download", "evidence_id": "<evidence-id>" }\` uses its separate exact-version grant.
- Pending lecturer contract review: send \`action=contract_review_download\`, \`user_id\` and \`version_id\` to the files gateway. Only staff with contract management access may review the current pending clean PDF. Downloads are audited. Registration removes the review grant.
- Company contracts: send only \`file\`, \`client_id\`, \`kind=organisation_contract\` and \`contract_organisation_id\` for a PDF upload. Download with \`{ "action": "organisation_contract_download", "organisation_id": "<company-id>", "id": "<document-id>" }\`. An active member may access only their own current organisation; internal staff require both company-management and contract-management permissions. Upload, list, format receipt and download recheck current access, and only format-validated PDFs are listed. List with \`organisation_contracts\`, passing both cursor parts from the last entry to advance. The list includes \`can_review\` and per-file \`approved\`, \`valid_until\` and \`active\`. Authorised staff use \`review_organisation_contract\` with \`p_organisation_id\`, \`p_document_id\`, \`p_approved\` and an optional \`p_valid_until\` date. For company course editing, read \`has_framework_contract\` from \`client_organisations\`. These files are excluded from generic document search and file mutation operations.

\`POST /functions/v1/course-documents\` serves authorised course/client resources and renders attendance/completion documents, assignment confirmations, earnings statements and own qualification passports. Its closed, kind-specific JSON inputs and permission recheck are defined in [the handler](../supabase/functions/course-documents/handler.ts), with workflows in [course workspace](GUIDE.md#section-course-learning-workspace), [finance](GUIDE.md#section-timesheets-finance-control-center) and [qualification passport](GUIDE.md#section-qualification-passport). These PDFs do not assert a legal signature or professional certification.

For a company-published material or Premium report shared with another audience, \`course_workspace\` can return a company management row with \`can_download: false\`, \`version_id: null\` and \`sha256: null\`. Use its resource ID to remove the share with \`course_workspace_action\`. The course-document download still checks the audience.

Internal LMS company access requires exactly one current membership in an unarchived company. Course, class, roster, programme, attendance and reporting operations check that membership again when handling a company request. Direct reads of courses, sessions and templates and access to course chat protection settings use the same company scope. A foreign or ambiguous company context is denied, and company-only catalogue rows are omitted when scope cannot be resolved. Course managers, assigned lecturers and enrolled participants still have their own role-specific access. Explicit programme scope restricts the index and must match a requested programme. Existing audit events record authorised membership changes and course material withdrawals.

Company-scoped wiki editing checks the current membership and template ownership for the company explicitly selected in the request. Global wiki links continue to use catalogue visibility.

In the internal edition, use \`{kind:"resource"|"exam"|"completion"|"wiki_resource"|"assignment_confirmation",id:"<uuid>"}\` with the corresponding published resource, exam share, completion record, wiki attachment or assignment ID. Own qualification passports take \`{kind:"qualification_passport",locale:"de"|"en"}\`. For a company enquiry attachment, use \`{kind:"request_resource",id:"<version-uuid>",request_id:"<uuid>"}\`. Earnings statements take \`{kind:"earnings_statement",from:"YYYY-MM-DD",until:"YYYY-MM-DD",all?:boolean}\`. Course chat files use \`{kind:"course_chat_attachment",id:"<message-uuid>",version_id:"<version-uuid>"}\` or the reason-bound administrative variant in OpenAPI. A course-wide internal PDF uses \`{kind:"attendance",id:"<course-run-id>"}\`. An exact internal session uses \`{kind:"attendance_session",id:"<session-id>",format:"pdf"|"csv"}\`, with PDF as the default. Internal attendance evidence uses \`kind:"resource"\` with the resource ID. In a dedicated Academy, attendance uses the session ID with PDF or CSV, and \`kind:"attendance_evidence"\` uses the selected register evidence ID. Unknown keys and kinds are rejected. The gateway checks the actor and resource before and after reading or rendering; a valid ID alone grants nothing.

In the internal edition, \`course_workspace_action\` with \`resource_remove\` withdraws the course share while preserving the source document. Current access lets linked companies withdraw visible materials and reports; assigned lecturers can withdraw their own materials. Scoped course managers and administrators can manage course shares. Attendance evidence retains its own permissions. The workspace returns \`can_remove\` for each visible item.

For confidential course submissions, use \`GET /api/openapi.json\` for the running edition's request shapes. Enable the course intake under the current course team permissions, then upload using the dedicated multipart mode. Reuse the same client ID, scope and bytes on retry. Download \`{kind:"participant_submission",id:"<course-run-id>",version_id:"<submission-version-id>"}\` as the submitting learner or the current scoped course team. The response is private and the reviewed version is independent of shared course material and chat.

For private portfolio evidence, use \`POST /functions/v1/files?mode=portfolio-evidence\` with only \`file\` (up to 10 MiB) and \`client_id\`. Link the resulting clean \`document.current_version_id\` with \`learning_portfolio_command\`. To download, send \`{kind:"portfolio_evidence",id:"<entry-or-share-id>",revision:2,shared:false,version_id:"<version-uuid>"}\` to \`POST /functions/v1/course-documents\`. Owners use the entry ID and \`shared:false\`. The named current instructor uses the share receipt ID and \`shared:true\`. Revocation or archiving closes access to the share. The course gateway rechecks authorization after reading and verifying the file bytes.

An internal administrator investigating a company with Premium OFF can use \`inspect_retained_course_files\` and then download \`{kind:"retained_course_file",organisation_id:"<uuid>",run_id:"<uuid>",id:"<archive-link-id>",version_id:"<version-id>",file_kind:"exam"|"material",reason:"<audit-purpose>"}\`. The exact stored bytes, current authorisation and a fresh audit purpose are required. Storage paths are resolved inside the gateway.

The internal OpenAPI download documents the compatibility \`POST /functions/v1/invite-lecturer\` endpoint. It requires an approved browser Origin, bearer JWT, enabled invitation configuration and a JSON body with \`email\`, optional \`display_name\` and stable \`idempotency_key\` UUID (maximum 2,048 request bytes). Only \`status:"sent"\` confirms delivery; reservation conflicts, throttling, unavailable delivery and uncertain sends must be handled without an automatic second email. The account administration screen uses the account facade's current invitation route, with its own schema and permission checks.

## Dedicated Academy ingress errors

In both dedicated editions, the API gateway returns HTTP 429 with the plain-text body \`local_rate_limited\` when the installation-wide signed request allowance is exhausted. The bucket replenishes every 60 seconds. A maintenance window returns HTTP 503 with a bilingual plain-text message. Both responses include \`Retry-After: 60\` and occur before the request reaches the application handler. Respect the retry delay and keep the original idempotency key for any supported retry. The dedicated OpenAPI catalogue documents these transport responses alongside operation-specific JSON responses. An upstream error with the same status may omit the header.

## Realtime course activity and inbox

Authenticated clients can use Supabase Realtime Postgres Changes on \`public.course_chat_activity\`, filtered by \`room_id=eq.<uuid>\`, with \`INSERT\` and \`UPDATE\`. Use the same current user JWT and publishable API key as REST. Refresh the subscription JWT when Auth refreshes it. Obtain the room ID through \`course_chat_rooms\`, and refresh history through \`course_chat_messages\` after subscription or reconnect and on either event. Each event's new row contains only \`id\`, \`room_id\` and an opaque \`revision\`, all UUIDs. This is an invalidation signal. It carries no body, sender, attachment reference or notification receipt. An uncommitted write or an unpublished attachment does not produce an event. Revisions are neither a pagination cursor nor a durable replay stream.

The database rechecks current membership or authorised company read access for each event. Revoking access can leave the socket connected and silent. Clients must also revalidate the room list and history and discard retained private content after denial. Read permitted history through REST on reconnect. An authorised company contact can read permitted course messages without a raw message-table subscription. Private staff chat elsewhere in the internal Portal uses its separate, membership-scoped Realtime transport.

Use \`notification_inbox\` for the current actor's notification projection and cursor and \`mark_notifications\` to change permitted read state. Use the existing \`p_limit\` for individual pages. The additional POST form accepts \`p_window_pages\` from 2 to 20 in place of \`p_limit\`, with the same unread filter and cursor arguments. It returns up to 40 × \`p_window_pages\` entries in \`items\`, with the usual \`unread_count\` and \`as_of\` fields, after checking current access for the entire window. Use the last item’s \`created_at\` and \`id\` for the next cursor. Refresh the inbox separately from room activity. A notification or retained link never grants room history or file bytes. The current role and resource are checked when projecting inbox items and again when opening a link.

## API compatibility

The OpenAPI information version follows semantic versioning for the explicitly documented contracts. Add optional fields and new operations without changing current semantics. Keep an existing operation and its parser during a deprecation window. Give renamed fields or incompatible required inputs a new versioned operation and announce the replacement before removing the previous contract. Record changes with the release notes. The generated native catalogue lists implementation signatures and permission metadata. Published business behaviour remains subject to current actor, ownership, course and edition checks.

## Company integration keys

In **Companies → API integrations**, authorised managers and administrators can manage a key for one organisation and one scope. Company accounts can manage keys for their own current organisations from **Company portal → API integrations**. The internal API accepts a future expiry within 180 days or JSON null for no expiry. Dedicated Academy keeps expiring keys under **Academy administration → Course integrations**. Store the one-time secret on the consuming server. Rotation keeps the scope and invalidates the previous secret. Revocation, expiry, loss of the issuing account's authority, company archiving and an inactive Academy licence prevent use.

Call these server endpoints with \`Authorization: Bearer <integration-key>\` and without an Origin header. Requests share the key's allowance of 60 per minute. HTTP 429 includes \`Retry-After\`.

| Key scope | Endpoint | Result |
| --- | --- | --- |
| \`courses.read\` | \`GET /functions/v1/company-integration\` | Published course IDs, titles and time zones. Page with \`limit\` (1–50) and \`after\` from the previous \`next_cursor\`. |
| \`enrolments.write\` | \`POST /functions/v1/company-integration/enrolments\` | Enrol a confirmed company participant by \`course_id\` and their \`participant_id\` (Luminovia User ID). The same request returns the existing enrolment, while a removed or completed enrolment returns 409. |
| \`reports.read\` | \`GET /functions/v1/company-integration/participation?course_id=<uuid>\` | Counts of sessions, currently enrolled learners and completed learners. The response contains aggregate counts without learner-level records. |

Enrolment and reports require Premium LMS enabled for the internal company or an active dedicated Academy licence. The enrolment operation works with published courses and existing, confirmed memberships. Invitations and membership approval continue in the account workflows. Wrong scope returns 401. An unavailable course or participant returns 404 without distinguishing foreign resources. Invalid arguments return 400 and unsupported HTTP methods return 405 with the allowed method. Each route documents its JSON error shape. The [integration examples](../scripts/examples/README.md) include runnable requests.

## Company course webhooks

The [worker and receiver contract](../scripts/examples/README.md) describes scoped subscriptions, exact signed JSON, timestamp validation, delivery attempts and deduplication. The downloadable OpenAPI document includes the webhook receiver contract. Subscription creation returns a signing key once and is excluded from interactive Swagger requests. Publishing a text-exam revision and changing a published course title enqueue the existing exam and course events. Retries serialize timestamps consistently in UTC. Scheduled maintenance and the delivery worker remove expired course webhook history. After an Academy downgrade, pending Premium exam and formal-completion events no longer deliver.

In the internal installation, queued Premium LMS events require both the platform LMS and the company's active Premium entitlement at delivery. Updating only who can manage the company's LMS settings keeps existing deliveries eligible.

The internal download also includes the customer accounting receiver contract and the explicitly authorised \`company_accounting_webhook_subscribe\` operation. Each accounting event carries its customer invoice ID, occurrence time, version and event ID. Amounts and documents remain available through authorised portal accounting views.

## Customer visibility for teaching assignments

\`assignment_customer_settings()\` reads the policy and \`save_assignment_customer_settings(p_mode,p_lead_hours,p_expected_revision)\` changes it with \`jobs.manage\` and compare-and-set revision checks. Modes are \`scheduled\`, \`on_confirmation\` and \`management_only\`. Scheduled disclosure defaults to 168 elapsed hours before the first unreleased confirmed assignment session. Marketplace projections leave customer names and locations blank until disclosure is authorised, with \`customer_hidden\` and an optional own \`customer_reveal_at\` for job detail. Use the role-scoped RPCs for preparation. Raw REST relations containing customer data return rows only within the current disclosure authority.

## Assignment amendments, teaching evidence and settlement journal

Use \`assignment_changes_for_view(p_history)\` for open cases (\`false\`) or completed history (\`true\`). Each view returns its latest 250 authorized requests. Use \`assignment_changes(p_id)\` to read one case. A direct course or claim link can use \`changeable_assignments_for_link(p_job_id,p_claim_id)\` with at least one exact ID. Both reads enforce current access and field permissions.

Use \`save_assignment_change\` to save a versioned proposal. A company contact can submit eligible shared dates. A manager calls \`assignment_change_action\` with \`coordinate\` to request consent from each affected lecturer. Staff can include eligible lecturer-specific terms and compensation. Current versions and independent consent govern application. An obsolete version returns HTTP 409. Retry an uncertain result with the original request identifier and payload.

Teaching evidence reads and transitions use the \`delivery_sessions\`, \`delivery_session\`, \`delivery_history\`, \`save_delivery_draft\`, \`submit_delivery\`, \`review_delivery\` and \`confirm_customer_delivery\` RPCs. Reopening preserves every earlier submission and leaves the agreed schedule intact. Clients with current company scope receive the confirmed projection. Private drafts and correction reasons remain within their authorised scopes.

Internal finance can call \`accounting_settlement_journal\` with inclusive ISO calendar dates \`p_from\` and \`p_to\`. It returns \`luminovia.settlement-journal/1\`, with authorised original-currency movements and reversals. Timestamp-based reporting days use UTC. An invalid or wider-than-366-day period returns HTTP 400. A report over 5,000 movements returns HTTP 413 so callers can narrow the period. Existing invoice snapshots still use \`luminovia.accounting/1\`.

## Calendar feeds, source revisions and privacy

\`GET /functions/v1/calendar-feed?token=<private-token>\` is a distinct token-authorised iCalendar subscription, not a bearer-authenticated account endpoint. The high-entropy secret grants the selected private feed; store/share it accordingly. SQL stores its hash and the gateway repeats revocation checks. Teaching assignments are included only while the subscription owner has a current lecturer or senior-lecturer role and remains eligible under current company restrictions; role revocation omits those entries without deleting assignments or revoking an active subscription. Explicitly opted-in own private events remain available to an active account. [Calendar connections](GUIDE.md#section-calendar-connections) owns scope, expiry and revocation details.

Course-run job publication binds a trusted source revision and exact session references. A stale preview returns an error. The optional listing title and description override the template text in the marketplace. Company, sessions and source references come from the reviewed course. A current draft blocks another creation with HTTP 409 and course_run_draft_exists; the details field carries the existing draft UUID. An exact retry still returns its original job ID. [Course building blocks](GUIDE.md#section-course-building-blocks) and [staff comments](GUIDE.md#section-resource-comments) explain their separate resource rights. Client or learner access does not grant staff discussion access. [Repository layout](AGENTS.md) records the explicit opt-in minimal own offline teaching snapshot; generic authenticated responses and private file bytes are not cached offline.
`;
    // Use the pinned repository formatter so regeneration reproduces the committed bytes.
    await writeFile(
        "docs/API_REFERENCE.md",
        await format(text, {parser: "markdown"}),
    );
    console.log(
        `Generated authenticated API reference from ${rows.length} migrated public functions; no user data or credentials included.`,
    );
});
