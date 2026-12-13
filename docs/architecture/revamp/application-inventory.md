# Application inventory — phase 1 discovery

Reference checkout: `01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6` on `codex/terra-a-inventory`.

This is a static source inventory for P1-01–10. It maps application entry points, visible consumers and responsibility boundaries for later characterization. Line references refer to this reference checkout. A source declaration or comment establishes intended source structure only; it does not establish deployed routing, effective database authorization, runtime results, provider delivery or production configuration.

## Runtime and trust boundaries

| Surface | Source evidence | Inventory finding |
| --- | --- | --- |
| Browser application | [README.md](../../../README.md#luminovia-portal), [src/app/app.tsx](../../../src/app/app.tsx#L175), [src/lib/supabase.ts](../../../src/lib/supabase.ts#L1) | React/TypeScript Vite PWA; one browser Supabase client is constructed from public URL and publishable key. Feature modules use Auth, PostgREST table/RPC calls, Storage, and Realtime. `src/app/app.tsx` renders edition-selected routes; it is not the API server. |
| Auth/session and query ownership | [src/features/auth/auth-context.tsx](../../../src/features/auth/auth-context.tsx#L49), [src/lib/supabase.ts](../../../src/lib/supabase.ts#L13) | Auth events update actor state and clear the query client on sign-out/identity change; the initial session lookup is revision-guarded. This is browser-side session/cache behavior. Database policies and current membership remain the authorization source; static client logic cannot prove those policies. |
| Supabase services | [supabase/config.toml](../../../supabase/config.toml#L1), [supabase/config.toml](../../../supabase/config.toml#L31) | Local config exposes public/graphql schemas through API, configures PostgreSQL 17, Auth, Realtime and Storage. This file is one local configuration, not evidence of hosted project settings or every supported install overlay. |
| Deno HTTP functions | [supabase/functions](../../../supabase/functions/accounts/index.ts#L1) | Source contains account, calendar-feed, company-integration, course-documents, files, human-login/recovery, invite-lecturer, learning-lti, mail-admin, portal-api and website-enquiries handlers. Their `index.ts` files bind handlers to Deno and environment-backed clients; inspect individual handlers and SQL callers before moving any route. |
| First-party worker / deployment runtime | [scripts/notification-mail-worker.py](../../../scripts/notification-mail-worker.py#L1), [scripts/notification-push-worker.mjs](../../../scripts/notification-push-worker.mjs#L1), [deploy/hostinger/selfhost/runtime/worker-dispatch.mjs](../../../deploy/hostinger/selfhost/runtime/worker-dispatch.mjs#L10) | Mail and push workers are Python and Node; self-host runtime has a worker dispatcher. These are distinct from browser code and Edge Functions. Presence in source does not establish timer installation or execution. |

## Route and client-consumer inventory

| Boundary | Source anchors | Responsibility and consumers |
| --- | --- | --- |
| Shared HTTP alias registry | [portal-http-methods.ts](../../../supabase/functions/_shared/portal-http-methods.ts#L1), [portal-api/index.ts](../../../supabase/functions/portal-api/index.ts#L1) | Registry maps operation names to allowed HTTP verbs, including GET projections for Academy, accounting, calendar, chat, course/LMS, jobs, files, finance and notifications. The Deno entry passes the method, PUT-target and version registries to the handler. Original POST routes are explicitly retained by the registry comment. |
| Alias dispatch and validation | [portal-api/handler.ts](../../../supabase/functions/portal-api/handler.ts#L17), [portal-api/handler.ts](../../../supabase/functions/portal-api/handler.ts#L144), [bounded-body.ts](../../../supabase/functions/_shared/bounded-body.ts#L16) | Handler parses only registered `/portal-api/v1/<operation>` paths, derives `Allow`, enforces registered methods and action values, distinguishes native bearer sessions from restricted account tokens, and bounds request bodies before forwarding. It is an adapter to upstream RPCs, not an independent domain implementation. Static code does not establish edge gateway aliases or effective upstream grants. |
| Account HTTP API | [accounts/index.ts](../../../supabase/functions/accounts/index.ts#L1), [accounts/openapi.ts](../../../supabase/functions/accounts/openapi.ts#L1), [accounts/handler.ts](../../../supabase/functions/accounts/handler.ts#L1) | Separate account façade publishes OpenAPI and handles account/admin actions; handler uses scoped clients and server-side Auth administration where needed. External consumers and all installed URL aliases are not enumerated by this source-only review. |
| Other HTTP integrations | [calendar-feed/index.ts](../../../supabase/functions/calendar-feed/index.ts#L1), [company-integration/index.ts](../../../supabase/functions/company-integration/index.ts#L1), [learning-lti/index.ts](../../../supabase/functions/learning-lti/index.ts#L1), [website-enquiries/index.ts](../../../supabase/functions/website-enquiries/index.ts#L1) | Dedicated endpoints exist for calendar feeds, company webhooks/integration, LTI 1.3 workflows and website enquiry intake. These are external protocol boundaries and must be inventoried separately from browser RPC callers. |
| Auth invitation / login / mail administration | [invite-lecturer/index.ts](../../../supabase/functions/invite-lecturer/index.ts#L1), [human-login/index.ts](../../../supabase/functions/human-login/index.ts#L1), [mail-admin/index.ts](../../../supabase/functions/mail-admin/index.ts#L1) | Deno adapters exist for invitation, human login and relay connection tests. `human-recovery` is an explicit retired endpoint returning 410 and directing recovery through native Auth ([index.ts](../../../supabase/functions/human-recovery/index.ts#L1)). |

## Static route and API reconciliation

Reconciliation source checkout: `f7e43bb4a9537eb650987909ea6a679ef169af0b`.
These are source/build-contract counts, not counts of installed routes or
successful runtime calls.

| Source surface | Reconciled count and counting rule | Evidence / limits |
| --- | --- | --- |
| Browser route declarations | Internal: 111 React Router `<Route>` nodes (95 with `path`, 5 with `index`, 11 layout-only). Academy: 24 nodes (21 with `path`, 1 with `index`, 2 layout-only). Counts include catch-all and redirect routes; they count declarations, not unique resolved URLs. | `scripts/edition-modules.json` selects `src/app/portal-routes.tsx` or `src/app/academy-routes.tsx`; the counts are TypeScript JSX AST node/attribute counts in those files. Route matching, redirects, authorization gates and deployed ingress are not evaluated. |
| `portal-api` HTTP aliases | `portalHttpMethods` has 402 operation–verb pairs: GET 290, PUT 84, PATCH 4, DELETE 24. `portalHttpActions` adds 27 action-scoped pairs: PUT 13, PATCH 3, DELETE 11. | [`portal-http-methods.ts`](../../../supabase/functions/_shared/portal-http-methods.ts#L1) and [`portal-api/index.ts`](../../../supabase/functions/portal-api/index.ts#L1). Counts are literal operation/method entries in the two source maps (429 map entries combined); action-scoped methods are separately validated by the handler. The source explicitly retains POST routes. These are source dispatch declarations, not deployed endpoints or external callers. |
| Account API OpenAPI | 15 path keys / 19 operation keys: GET 6, POST 7, PUT 2, PATCH 2, DELETE 2. | [`accounts/openapi.ts`](../../../supabase/functions/accounts/openapi.ts#L221) `accountOpenApi.paths`; each standard HTTP method property is counted once. This source contract is distinct from the generated portal document and from runtime enforcement. |
| Generated portal OpenAPI | Internal full document: 1,054 paths / 1,093 operations; internal explorer: 1,011 / 1,049; Academy full: 288 / 301; Academy explorer: 273 / 284. Paths are object keys returned by `portalOpenApi(backend, includeNonInteractive, brand)`; operations are own `get`, `put`, `post`, `patch`, `delete`, `options` or `head` properties. | [`contract.ts`](../../../src/features/developer-api/contract.ts#L8018) builds edition/mode-specific documents, and [`portal-http-contract.ts`](../../../src/features/developer-api/portal-http-contract.ts#L135) adds only aliases with a documented native POST contract. These counts were obtained by loading the source module with Vite SSR, calling it with `includeNonInteractive` true/false and internal/customer-managed brand editions, then counting the returned object. They do not prove that a deployed build serves the same document. |
| Browser Supabase/Edge call sites | A TypeScript AST scan of 892 non-test `.ts`/`.tsx` files under `src/` found 634 `.rpc(...)` call expressions, 581 distinct literal RPC names and 10 RPC call sites whose first argument is not a string literal. It found 18 distinct literal `.from(...)` names and 7 `functions.invoke(...)` call expressions (3 literal function names; 1 computed name). | Syntax-only scan excludes basenames matching `.test.*`/`.spec.*`. The name sets are a starting point for consumer mapping; generated wrappers, computed names, raw `fetch`/URL construction, Auth, Realtime and Storage APIs are not represented by these three method counts. No SQL object, effective grant or deployed caller is inferred. |
| Edge Function source entry points | 12 `supabase/functions/*/index.ts` entry files. | Static directory count only. Entry-file presence does not establish a deployed function, alias, gateway route, timer, or active environment. |

To reproduce the source counts, use the TypeScript compiler API to walk the two
edition router files and the non-test `src/**/*.{ts,tsx}` files; identify JSX
`Route` nodes and inspect `path`/`index` attributes, and classify client call
expressions by property name and literal first argument. Count alias literals
inside the `portalHttpMethods` initializer. For OpenAPI, load the module through
Vite's `ssrLoadModule`, invoke the exported builder for both editions and both
`includeNonInteractive` modes, then apply the path/operation rule in the table.
The account contract can be counted directly from `accountOpenApi.paths` with
the same operation-property rule. These procedures are source-level and
deliberately do not make a hosted or production request.

Unresolved coverage includes installed Supabase function names and URL aliases,
edge gateway rewrites, client and partner identities, raw-fetch route builders,
computed RPC/Edge names, and whether every documented operation is callable
under current configuration. Those questions require additional source-call
mapping and read-only deployment or catalogue evidence; static counts alone do
not establish access, delivery, or runtime availability.

### RPC name and overload reconciliation (source-only)

The reconciled snapshot at `01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6`
contains 44 dynamic-name RPC candidates: 24 browser and 20 Edge Function
calls. This scan includes tests; browser dynamic examples include
`src/features/accounting/api.ts:188`, `company-invoice-intake-api.ts:37`,
`commercial/finance.tsx:276`, `jobs/manual-assignment-dialog.tsx:128`, and
the generic forwarding helper `src/lib/rpc.ts:8`. Static unions constrain
some operation sets. Source-visible bounds are: accounting writes at
`accounting/api.ts:175` are `register_customer_invoice`,
`register_customer_credit_note`, `apply_customer_invoice_credit_note`,
`reverse_customer_invoice_credit_note`, `record_customer_invoice_refund`,
`reverse_customer_invoice_refund`, `record_customer_invoice_payment`, and
`reverse_customer_invoice_payment`; intake at
`company-invoice-intake-api.ts:19` is `client_organisations`,
`accounting_access`, `company_invoice_intake_candidates_page`,
`company_invoice_intakes`, `submit_company_invoice_intake`, and
`review_company_invoice_intake`. Other bounded production unions/branches:
`chat/transfer-api.ts:6` allows `export_chat_history`,
`import_chat_message_drafts`, `export_chat_archive`, `import_chat_archive`,
`list_chat_archives`, `read_chat_archive`, `delete_chat_archive`;
`manual-assignment-dialog.tsx:36` allows `manual_assign_job`,
`manual_assign_job_with_exception`, `replace_job_lecturer`;
`learning/api.ts:506` chooses `academy_learning_action` or
`course_workspace_action`; `commercial/finance.tsx:276` chooses
`submit_invoice_series_entry`, `submit_exception_invoice`, or `submit_invoice`;
the two calls in `course-closeout-followup.tsx:156,178` each choose their
training-escalation or course-closeout counterpart:
`training_escalation_detail` / `course_closeout_followup` and
`set_training_escalation_state` / `set_course_closeout_followup_state`; and
`h5p-question-import-panel.tsx:38` chooses `course_h5p_collection_import` or
`course_h5p_question_import`. Course-document handler dispatch at
`supabase/functions/course-documents/handler.ts:96-224` bounds its `name`
variable to `own_qualification_passport`, `course_document_access`,
`retained_course_file_access`, `course_chat_attachment_access`,
`wiki_attachment_access`, `client_request_document_access`,
`course_submission_access`, `learning_portfolio_evidence_access`,
`course_teaching_outline_access`, `assignment_confirmation`, or
`finance_statement`; the calls at handler lines 313/339 reuse this selected
name. `company-invoice-intake-api.ts:37` also explicitly forwards its bounded
union. These bounds are source-level name sets, not evidence that every branch
is reachable, resolves to a particular overload, or is authorized.
The generic `callRpc` helper at `src/lib/rpc.ts:8` has these visible literal
production callers: `moderate_course_review`
([people.tsx](../../../src/features/people/people.tsx#L256)),
`save_profile_details`
([profile-details.tsx](../../../src/features/people/profile-details.tsx#L43)),
`submit_course_review` and `delete_course_review`
([reviews.tsx](../../../src/features/people/reviews.tsx#L55)), and
`edit_resource_comment`, `withdraw_resource_comment`,
`moderate_resource_comment`
([comments.tsx](../../../src/features/comments/comments.tsx#L66)). This is the caller set found
by source search, not proof there are no indirect callers.

The report does not evaluate data-flow, payload keys or branch conditions; the
44 are unresolved by name-only reconciliation, not 44 proven unknown routines.
The other 625 browser candidates carry literal
names (604 reconcile to a unique public name; 21 candidates map to 11
overloaded names). Literal name matching bounds the name, not necessarily the
resolved signature or the runtime caller.

The remaining dynamic-name candidates are explicitly not bounded here by an
enumerated caller set. Browser test doubles forward runtime names at
`src/features/admin/course-offer.test.tsx:64`,
`src/features/admin/people.test.tsx:69`,
`src/features/auth/installation-access.test.tsx:29`,
`src/features/calendar/calendar.test.tsx:104`,
`src/features/calendar/offline-store.test.ts:23`,
`src/features/chat/replies.test.tsx:16`,
`src/features/chat/topic-message-pins.test.tsx:26`,
`src/features/comments/comments.test.tsx:25`,
`src/features/files/archived-personal.test.tsx:14`,
`src/features/knowledge/forum-quote.test.tsx:34`,
`src/features/learning/course-submissions.test.tsx:25,27`, and
`src/features/qualifications/evidence.test.tsx:46`; these are mocks, not
additional production consumers. The simulated operation selection at
`src/features/admin/course-offer.test.tsx:265` is bounded in that test to
`create_training_offer_from_preset` or `create_course_run_job` (line 271 uses
literal `create_capacity_job`). Production/helper sites whose call graph or
dispatch name set was not enumerated in this addendum are
`src/lib/rpc.ts:8`, `supabase/functions/accounts/handler.ts:487,516,895`,
`supabase/functions/accounts/index.ts:88,92`, and
`supabase/functions/files/index.ts:403,416,437,471,488,551,563,582,681,900,1281`.
The accounts and files operation names and their caller/route relationship
remain unresolved by this static pass. The accounts handler's explicit
conditional invitation reservation at line 895 selects
`reserve_class_participant_invitation` or
`reserve_company_participant_invitation`, but that does not bound its other
generic call sites.

The 11 overloaded browser RPC names and catalogue candidate signatures are:

| RPC name | Candidate signatures | Caller evidence / distinction |
| --- | --- | --- |
| `client_requests` | `p_organisation_id uuid`; `p_organisation_id uuid, p_request_id uuid` | Commission API conditionally adds the request ID ([commission-api.ts](../../../src/features/commercial/commission-api.ts#L181)); source comment says PostgREST resolves by named args. |
| `course_exam_state` | `p_run_id uuid`; `p_run_id uuid, p_projection text` | Timed exam API has a base state read and a navigation projection ([timed-exam-api.ts](../../../src/features/learning/timed-exam-api.ts#L19)). |
| `course_lesson_log_list` | `p_scope text, p_before_at timestamptz, p_before_id uuid, p_limit integer`; same plus `p_course_run_id uuid` | Caller always supplies nullable course-run ID ([course-lesson-log-api.ts](../../../src/features/changes/course-lesson-log-api.ts#L29)); null/omission behavior still needs SQL resolution evidence. |
| `course_workspace` | `p_run_id uuid`; `p_run_id uuid, p_projection text` | Browser and compact projections are explicit at callers ([api.ts](../../../src/features/learning/api.ts#L263)). |
| `course_workspace_navigation` | `p_run_id uuid`; `p_run_id uuid, p_include_syllabus boolean` | Caller omits the boolean when undefined, otherwise supplies it ([api.ts](../../../src/features/learning/api.ts#L317)). |
| `finance_forecast` | `p_from date, p_until date, p_pipeline_probability numeric`; `p_from date, p_until date, p_projection text, p_pipeline_probability numeric` | Workbench conditionally adds projection to an otherwise same argument object ([finance-api.ts](../../../src/features/workbench/finance-api.ts#L41)); this distinguishes forecast projections, not who may see or mutate financial data. |
| `job_discovery` | `p_filters jsonb, p_cursor jsonb, p_limit integer`; `p_projection text, p_filters jsonb, p_cursor jsonb, p_limit integer` | Discovery caller supplies projection `card` ([discovery-api.ts](../../../src/features/jobs/discovery-api.ts#L89)). |
| `my_course_workspaces` | no args; `p_after_starts_at timestamptz, p_after_id uuid, p_search text` | API exposes separate unpaged and paged reads ([api.ts](../../../src/features/learning/api.ts#L225)). |
| `notification_inbox` | `p_unread_only boolean, p_before_at timestamptz, p_before_id uuid, p_limit integer`; `p_window_pages integer, p_unread_only boolean, p_before_at timestamptz, p_before_id uuid` | Preview supplies only `p_limit`; full inbox supplies cursor/window fields ([notifications/api.ts](../../../src/features/notifications/api.ts#L49)). |
| `publish_course_welcome_content` | `p_run_id uuid, p_description text, p_objectives text, p_joining_instructions text, p_expected_version integer`; `p_run_id uuid, p_payload jsonb, p_expected_version integer` | Current UI sends the JSON payload form ([welcome-content.tsx](../../../src/features/learning/welcome-content.tsx#L127)); the alternate signature may represent a compatibility caller. |
| `published_course_exam_results` | `p_user_id uuid, p_organisation_id uuid`; same plus `p_run_id uuid` | Caller supplies run ID only for a scoped request ([timed-exam-api.ts](../../../src/features/learning/timed-exam-api.ts#L58)). |

The candidate names and signatures above are exact matches from the supplied
reconciliation artifact, not proof PostgREST selects the intended overload.
Argument object shape gives useful static evidence for several branches, but
spread objects, nullable values, omitted/defaulted parameters and generated
client serialization need resolution against the active SQL declarations and
PostgREST behavior. In particular, finance projections are reads whose
visibility and tenant scoping remain database questions. Accounting's
`accounting_access` read is a UI/API projection, not an authorization grant;
its dynamic write wrappers and the explicitly session-bound company invoice
intake path need their full operation-to-argument-to-authorization mapping
checked against SQL identity checks, grants/RLS and effective Supabase role
inheritance. Source comments, UI gating, `requireOnline()`, session capture and
client-side schemas do not establish permission enforcement or effective
caller identity. This static slice does not resolve caller ownership, deployed
service roles, external consumers, grants, RLS or actual actor visibility.

## P1-01–10 operation and consumer map

| Task / domain | Browser and service consumers | Source-grounded responsibilities and anchors | Unknowns / characterization boundary |
| --- | --- | --- | --- |
| P1-01 Deno routes and shared utilities | Deno `index.ts` entry points; shared request wrappers | `boundedBytes` checks declared and streamed length before parsing ([bounded-body.ts](../../../supabase/functions/_shared/bounded-body.ts#L10)); request logging emits generated request IDs, method, operation/status and timing without inspecting request content ([request-logging.ts](../../../supabase/functions/_shared/request-logging.ts#L1)); `portal-api` and per-function entry points wrap handlers. | Installed per-route limits, cancellation behavior at the platform edge, gateway timeout/body limits, and actual log sink/redaction configuration require runtime/deployment inspection. Source-level tests do not establish installed behavior. |
| P1-02 HTTP aliases, OpenAPI and external clients | Browser feature API modules use direct Supabase RPCs; the HTTP façade exposes registered operations to other clients | Alias names and verbs are centralized in `portal-http-methods.ts`; `createPortalHttpHandler` checks path, operation, method, body, auth mode and forwarding ([portal-api/handler.ts](../../../supabase/functions/portal-api/handler.ts#L144)). Account API's published contract is separately defined in `accounts/openapi.ts`. | Inventory of deployed aliases, DNS/gateway rewrites, client applications, partner calls and compatibility history is not available in this checkout. Do not equate method registry with deployed routes or OpenAPI with runtime enforcement. |
| P1-03 Browser RPC, REST and Realtime consumers | `db()` client imported across `src/features/**`; Auth provider; chat Realtime subscriptions | Shared client uses public key and PKCE session persistence ([supabase.ts](../../../src/lib/supabase.ts#L7)); Auth state clears actor-private query cache when identity changes ([auth-context.tsx](../../../src/features/auth/auth-context.tsx#L51)); chat subscribes to messages and actor membership changes and drops cached room data on observed removal ([realtime.ts](../../../src/features/chat/realtime.ts#L142)). Feature APIs call RPCs and direct table queries; calendar is an example of actor-filtered, overlapping-window REST reads ([calendar-window-api.ts](../../../src/features/calendar/calendar-window-api.ts#L10)). | Complete consumer-to-object map, effective grants/RLS, Realtime publication and revocation latency, all Storage calls, and all non-frontend clients need catalogue/deployment review. Client filtering is not proof of security. |
| P1-04 Course, job, lecturer and assignment lifecycle | Marketplace/job detail UI, lifecycle API, course operations and assignment views | Job screen consumes discovery and lifecycle APIs and invokes `claim_job` ([jobs.tsx](../../../src/features/jobs/jobs.tsx#L3), [jobs.tsx](../../../src/features/jobs/jobs.tsx#L338)); lifecycle API documents server-owned state/capacity/history and calls RPCs for lifecycle, dispatch, offer management and cancellation ([lifecycle-api.ts](../../../src/features/jobs/lifecycle-api.ts#L1), [lifecycle-api.ts](../../../src/features/jobs/lifecycle-api.ts#L73)). Course operations source is independently present at `src/features/operations/courses.tsx`. | Effective atomic claim behavior, capacity lock scope, idempotency, all side effects, course/job linkage, and concurrency result require active SQL, triggers and isolated concurrent tests. UI comments are not evidence of transaction guarantees. |
| P1-05 Finance, commission, contracts and invoices | Commercial, accounting, analytics, workbench and client portal feature APIs | Commission APIs define private gross/platform/net projections and original-currency request data ([commission-api.ts](../../../src/features/commercial/commission-api.ts#L1)); commercial API calls access, contract, earnings, invoice and payment RPCs ([api.ts](../../../src/features/commercial/api.ts#L49)); settlement helper parses decimal text into cents rather than binary floating-point ([invoice-settlement.ts](../../../src/features/commercial/invoice-settlement.ts#L1)). | SQL rounding parity, currency edge cases, immutable persisted snapshots, permission filters, reconciliation and real accounting implications require SQL/catalogue plus characterization. UI calculations alone are not authoritative. |
| P1-06 LMS, Academy, editions and entitlements | Learning routes/features, Academy-specific edition routes and account licence screens | Internal platform LMS availability is queried via `installation_capabilities` ([platform-lms-access.ts](../../../src/features/learning/platform-lms-access.ts#L1)); Academy licence receipt is a separate API consumer ([academy-licence-api.ts](../../../src/features/accounts/academy-licence-api.ts#L1)); source also has course, attendance, program, exam, SCORM, H5P, LTI and xAPI feature modules. | Full edition matrix, feature-switch enforcement on every mutation, licence expiry/grace semantics, and database grants need cross-check against active SQL and build-time edition routing. Static callers cannot prove enforcement. |
| P1-07 Calendar, collaboration, chat and notifications | Calendar UI/API, chat rooms and Realtime, comments, announcements, notification inbox/preferences | Calendar reads own personal events with strict interval overlap predicates (`starts_at < to`, `ends_at > from`) ([calendar-window-api.ts](../../../src/features/calendar/calendar-window-api.ts#L10)); chat realtime handles message and own-membership updates ([realtime.ts](../../../src/features/chat/realtime.ts#L142)); notifications page through inbox RPC and use explicit preference/read-state mutations ([notifications/api.ts](../../../src/features/notifications/api.ts#L1)). | Effective membership revocation, every audience projection, notification trigger sources, durable queue state and timing require database and runtime evidence. Realtime source observes selected tables only. |
| P1-08 Files, PDF, SCORM/H5P and external integrations | Browser file API; `files`, `course-documents`, `learning-lti`, `calendar-feed`, `company-integration` Deno functions; local SCORM preflight/runtime | File API binds upload context to actor/session, requires online transfer and directs private bytes outside PWA cache ([files/api.ts](../../../src/features/files/api.ts#L1)); file gateway source describes reserve/quarantine/validate/promote and current-access download checks ([files/index.ts](../../../supabase/functions/files/index.ts#L1)); SCORM package module performs bounded browser-local archive preflight ([scorm-package.ts](../../../src/features/learning/scorm-package.ts#L1)); separate LTI handler modules implement protocol pieces. | Storage policies, actual scanning mode, exact-version lifecycle, PDF provider/renderer, remote LTI interoperability, browser-origin isolation and hosted asset delivery are not proven by this inventory. SCORM browser JS is not a server migration target. |
| P1-09 Workers, timers, retries and delivery | Python mail worker, Node push worker, self-host worker dispatcher, SQL queue/outbox RPCs, external scheduler | Mail worker says leases and prepare RPC supply recipients and ambiguous SMTP completion is fenced uncertain ([notification-mail-worker.py](../../../scripts/notification-mail-worker.py#L1)); push worker is server-side ([notification-push-worker.mjs](../../../scripts/notification-push-worker.mjs#L1)); dispatcher can retry an eligible retired-worker error during worker creation regardless of request body; after creation, it retries a fetch failure only for a bodyless request ([worker-dispatch.mjs](../../../deploy/hostinger/selfhost/runtime/worker-dispatch.mjs#L10)). | Actual timer/service installation, environment values, queue leases, retry schedules, provider acceptance and monitored production state require host-specific read-only evidence. No worker should be treated as running from its source presence. |
| P1-10 Domain dependencies and shared types | Shared `src/lib/types.ts`, feature-local DTO/schema modules, Supabase generated types/API boundary | Shared types define profile, topic, expertise and job-session DTOs ([types.ts](../../../src/lib/types.ts#L1)); comments explicitly distinguish profile fields from capability authority. Feature APIs often validate RPC responses locally (e.g. Zod in lifecycle, files, calendar). | Exhaustive type-to-database-column and producer/consumer map, nullability/version compatibility, generated contract status and malformed-value behavior remain unverified. TypeScript types do not validate wire payloads unless runtime schemas execute. |

## Cross-cutting responsibility boundaries

- Browser components own presentation, navigation, local input validation, query caching and orchestration. They are consumers, not the authority for identity, current permission, resource membership, accepted price or transactional state ([src/lib/supabase.ts](../../../src/lib/supabase.ts#L25); [docs/PRODUCT.md](../../PRODUCT.md#roles-and-privacy-boundaries)).
- Deno handlers own HTTP/protocol adaptation, request validation, scoped client construction and selected server-only integration work. They call Supabase Auth/PostgREST/Storage and do not replace PostgreSQL policy or transactional invariants ([portal-api/handler.ts](../../../supabase/functions/portal-api/handler.ts#L1); [AGENTS.md](../../../AGENTS.md#working-on-luminovia-portal-with-an-ai-agent)).
- PostgreSQL/Supabase owns relational persistence, set queries, RLS/grants, constraints, locking, atomic invariants and durable state. This inventory does not classify SQL routines or assert effective authorization; those require the separate migration replay/catalogue audit called for by G1 ([REVAMP_ROADMAP.md](../../../REVAMP_ROADMAP.md#62-database-reconstruction)).
- External boundaries include Auth email, SMTP/IMAP relay, Web Push providers, website enquiry intake/webhooks, calendar subscription consumers, LTI platforms and Storage. Their deployed callers and provider settings cannot be inferred from local source alone.

## Evidence limits and unresolved questions

1. This was static inspection at the pinned reference SHA. No local stack, database replay, service, browser journey, hosted project, production system or third-party provider was queried. No runtime behavior or phase acceptance is claimed.
2. `tasks.json` source anchors are preparation anchors, not a complete consumer graph. The route/API counts above reconcile declarations and syntax-visible client calls at the pinned source checkout; dynamic names, raw URL/fetch consumers, Storage/Auth/Realtime coverage and alias clients still prevent a complete consumer graph.
3. There is no active PostgreSQL catalogue in this evidence. Function overloads, callers, ownership, effective ACLs, RLS, triggers, constraints, locks, scheduler state and migration chronology remain open for the database audit.
4. Route registries and local `supabase/config.toml` do not establish deployed function aliases, edge gateway configuration, hosted edition overlays or external callers.
5. Worker files do not establish installed timers, service states, credentials, queue contents, delivered messages or operational monitoring. These are environment-specific unknowns.
6. API types, comments and docs express contracts or intent. Confirm contracts against producers, SQL definitions, tests and actual wire behavior before moving a responsibility.
7. P1-01–10 proposed behavior tests in `tasks.json` remain unexecuted in this discovery slice. Their boundaries (limits/cancellation, aliases, session races, claim atomicity, rounding, edition switches, revocation, scanner retry, delivery ambiguity and nullable DTOs) should become characterization cases after G1 evidence is assembled.

## References inspected

`AGENTS.md`, `README.md`, `docs/PRODUCT.md`, `docs/GUIDE.md`, `REVAMP_ROADMAP.md`, `docs/architecture/revamp/STATUS.md`, `docs/architecture/revamp/tasks.json`, `CONTRIBUTING.md`, `supabase/config.toml`, `supabase/functions/**`, and representative frontend feature APIs/routes and worker entry points listed above.
