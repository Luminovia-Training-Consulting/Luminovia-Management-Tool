/** Internal training-block import contracts for the authenticated native explorer and downloads. */
const uuid = { type: "string", format: "uuid" };
const nullableUuid = { ...uuid, type: ["string", "null"] };
const text = { type: "string" };
const nullableText = { type: ["string", "null"] };
const boolean = { type: "boolean" };
const instant = { ...text, format: "date-time" };
const nullableInstant = { ...instant, type: ["string", "null"] };
const date = { ...text, format: "date" };
const count = { type: "integer", minimum: 0 };
const version = { ...count, minimum: 1 };
const cents = { ...count, type: ["integer", "null"], maximum: 999999999999 };
const sha256 = { ...text, pattern: "^[a-f0-9]{64}$" };
const externalId = { ...text, minLength: 1, maxLength: 160 };
const delivery = { ...text, enum: ["online", "onsite"] };
const response = { ...text, enum: ["interested", "reserved"] };
const reason = { ...text, maxLength: 1000 };

function object(
  properties: Record<string, unknown>,
  required = Object.keys(properties),
) {
  return { type: "object", properties, required, additionalProperties: false };
}
function array(
  items: Record<string, unknown>,
  limits: { minItems?: number; maxItems?: number } = {},
) {
  return { type: "array", items, ...limits };
}

const sessions = array(object({ starts_at: instant, ends_at: instant }), {
  minItems: 1,
  maxItems: 60,
});
const documentFields = {
  name: text,
  path: text,
  bytes: { ...count, minimum: 1, maximum: 10485760 },
  sha256,
};
const privateDocument = object(
  {
    ...documentFields,
    document_id: nullableUuid,
    document_version_id: nullableUuid,
    release_to_lecturers: boolean,
  },
  ["name", "path", "bytes", "sha256", "document_id", "document_version_id"],
);
const approvedDocument = object({
  name: text,
  document_id: uuid,
  document_version_id: uuid,
});
const sourceFields = {
  customer_fee_cents: cents,
  target_margin_cents: cents,
  lecturer_budget_cents: cents,
  standard_fee_cents: cents,
  review_flags: array(text, { maxItems: 60 }),
  source_notes: {
    type: "object",
    description:
      "Private structured notes from the normalized package. Omitted from lecturer projections.",
  },
};
const planningFields = {
  external_id: externalId,
  title: text,
  code: nullableText,
  provisional_code: nullableText,
  role: text,
  first_date: date,
  last_date: date,
  sessions,
  source_gap: nullableText,
  calendar_title: text,
  is_external_listing: boolean,
};
const normalizedPackage = object(
  {
    schema_version: { type: "integer", const: 2 },
    source_key: { ...text, pattern: "^[a-z0-9_-]{1,80}$" },
    source_version: { ...text, minLength: 1, maxLength: 120 },
    jobs: array(
      object(
        {
          external_id: externalId,
          module_key: text,
          title: text,
          code: nullableText,
          provisional_code: nullableText,
          description: nullableText,
          department: text,
          provisional: boolean,
          document_status: text,
          ...sourceFields,
          sessions,
          documents: array(object(documentFields), { maxItems: 24 }),
        },
        [
          "external_id",
          "module_key",
          "title",
          "department",
          "provisional",
          "document_status",
          "sessions",
        ],
      ),
      { minItems: 1, maxItems: 250 },
    ),
    internal_schedule: array(
      object(
        {
          ...planningFields,
          documents: array(object(documentFields), { maxItems: 24 }),
        },
        ["external_id", "title", "role", "first_date", "last_date", "sessions"],
      ),
      { maxItems: 500 },
    ),
  },
  ["schema_version", "source_key", "source_version", "jobs"],
);
const decisions = { ...text, enum: ["new", "unchanged", "changed"] };
const previewFields = {
  review_token: sha256,
  blocks: array(
    object({
      external_id: externalId,
      job_id: nullableUuid,
      decision: { ...text, enum: [...decisions.enum, "review_existing"] },
      session_count: count,
      provisional: boolean,
      candidate_count: count,
      review_warning: {
        type: ["string", "null"],
        enum: ["existing_title_and_sessions", "parallel_candidates", null],
      },
      changed_fields: array(text),
    }),
  ),
  internal_rows: count,
  internal_changes: array(
    object({ external_id: externalId, decision: decisions }),
  ),
};
const listing = {
  job_id: uuid,
  code: nullableText,
  department: text,
  status: text,
  provisional: boolean,
  session_count: count,
  scheduled_minutes: { type: "number", minimum: 0 },
  starts_at: nullableInstant,
  ends_at: nullableInstant,
};
const planningProjection = array(
  object({ ...planningFields, documents: array(privateDocument) }, [
    "external_id",
    "title",
    "role",
    "first_date",
    "last_date",
    "sessions",
    "documents",
  ]),
);
const reviewFields = {
  job_id: uuid,
  version,
  status: text,
  title: text,
  code: nullableText,
  department: text,
  description: text,
  terms: nullableText,
  provisional: boolean,
  document_status: text,
  sessions,
  scheduled_minutes: listing.scheduled_minutes,
  lecturer_fee_cents: cents,
  currency: { ...text, const: "EUR" },
  rate_unit: { ...text, const: "fixed_total" },
  contact: text,
  course_assistance: { type: "null" },
  response: { ...text, enum: ["none", ...response.enum] },
  eligibility: {
    ...text,
    enum: ["interest", "reserve", "self_claim", "unavailable"],
  },
  delivery_type: {
    ...delivery,
    type: ["string", "null"],
    enum: [...delivery.enum, null],
  },
  location: nullableText,
};
const managementReview = object({
  ...reviewFields,
  management: { type: "boolean", const: true },
  documents: array(privateDocument),
  external_id: externalId,
  source_version: text,
  module_key: text,
  provisional_code: nullableText,
  code_reviewed_unknown: boolean,
  ...sourceFields,
  publication_ready: boolean,
  responses: array(object({ lecturer_id: uuid, name: nullableText, response })),
});
const lecturerReview = object({
  ...reviewFields,
  management: { type: "boolean", const: false },
  documents: array(approvedDocument),
});
const reviewResult = {
  anyOf: [managementReview, lecturerReview, { type: "null" }],
};
const documentLinks = array(
  object(
    {
      sha256,
      document_version_id: uuid,
      release_to_lecturers: boolean,
      confirm_current_version: boolean,
    },
    ["sha256", "document_version_id", "release_to_lecturers"],
  ),
  { maxItems: 24 },
);
const administrator =
  "Requires a current administrator with assignment management authority. ";
const importParameters = {
  p_organisation_id: uuid,
  p_package: normalizedPackage,
};

export const trainingBlockOperationDocumentation = {
  preview_training_block_import: {
    summary: "Review a normalized training-block package",
    description:
      administrator +
      "POST a private normalized manifest without embedding file bytes. Compares immutable source keys, exact teaching sessions and existing same-company schedules. Returns a review token and private difference decisions. Preview does not create assignments or send notifications.",
    parameters: importParameters,
    result: object(previewFields),
  },
  import_training_blocks: {
    summary: "Import reviewed teaching drafts and separate internal planning",
    description:
      administrator +
      "Confirm the exact normalized package and review token. Creates draft blocks with the supplied sessions, skips existing identities and keeps the separate internal schedule private. No publication, allocation, billing or invitation occurs. Review a new preview if the proposed import has changed.",
    parameters: { ...importParameters, p_review_token: sha256 },
    result: object({ ...previewFields, imported: count }),
  },
  list_training_block_imports: {
    summary: "List imported block drafts and their schedules for one company",
    description:
      administrator +
      "Returns current source-linked assignments, including drafts, dates and session counts. Internal source keys stay within this administrator projection.",
    parameters: { p_organisation_id: uuid },
    result: array(object({ ...listing, external_id: externalId, title: text })),
  },
  list_training_block_offers: {
    summary: "Read safe training-block metadata for a set of visible offers",
    description:
      "Provide at most 100 current job IDs. Returns dates, session counts, reviewed codes and categories only for published or filled blocks the current account may read. It never includes internal pricing, planning, attachments or source identifiers.",
    parameters: { p_job_ids: array(uuid, { maxItems: 100 }) },
    result: array(object(listing), { maxItems: 100 }),
  },
  training_block_internal_schedule: {
    summary: "Read private company planning and its exact document references",
    description:
      administrator +
      "Returns the separate internal schedule for one company, with only the exact file identities linked to each row. Download through the current authorized private files gateway.",
    parameters: { p_organisation_id: uuid },
    result: planningProjection,
  },
  bind_training_block_internal_documents: {
    summary: "Bind clean private PDF versions to internal planning rows",
    description:
      administrator +
      "Select exact clean PDF versions already uploaded through the private gateway. Hash, size, current version and row ownership are checked. Internal bindings never grant lecturers access.",
    parameters: {
      p_organisation_id: uuid,
      p_links: array(
        object({ external_id: externalId, sha256, document_version_id: uuid }),
        { maxItems: 500 },
      ),
    },
    result: planningProjection,
  },
  training_block_review: {
    summary: "Read a teaching block's actor-scoped review and eligibility",
    description:
      "Administrators can read the private source, review flags and planned values. Eligible lecturers see only currently authorized public terms, their own response and any exact released document versions. Returns null for a regular or unavailable assignment.",
    parameters: { p_job_id: uuid },
    result: reviewResult,
  },
  review_training_block: {
    summary: "Stage, publish or withdraw the reviewed version of a block",
    description:
      administrator +
      "Apply only supplied review fields against the observed review version. Publishing requires reviewed content, delivery and an approved fixed module fee. Provisional holds require explicit clearance and a reason. Granting lecturer PDF access requires current-version confirmation and never removes the confirmed-allocation check.",
    parameters: {
      p_job_id: uuid,
      p_expected_version: version,
      p_action: { ...text, enum: ["review", "publish", "withdraw"] },
      p_details: object(
        {
          title: text,
          code: text,
          code_reviewed_unknown: boolean,
          description: text,
          terms: text,
          lecturer_fee_cents: { ...count, minimum: 1, maximum: 999999999999 },
          clear_provisional: boolean,
          reason,
          document_links: documentLinks,
          delivery_type: delivery,
          location: text,
        },
        [],
      ),
    },
    result: managementReview,
  },
  respond_to_training_block: {
    summary: "Register interest or request first-block review",
    description:
      "The current lecturer acts on their own behalf. Interest and a first-block reservation are nonbinding. The service rechecks the published block and the actor's current eligibility.",
    parameters: {
      p_job_id: uuid,
      p_action: { ...text, enum: ["interest", "reserve"] },
    },
    result: { anyOf: [lecturerReview, managementReview] },
  },
  set_training_module_qualification: {
    summary: "Review one lecturer's capability for the imported block's module",
    description:
      administrator +
      "Records qualification, documented successful first use, or revocation for the exact module. Requires a reason and existing confirmed history where applicable.",
    parameters: {
      p_job_id: uuid,
      p_lecturer_id: uuid,
      p_state: { ...text, enum: ["qualified", "completed", "revoked"] },
      p_reason: reason,
    },
    result: object({
      state: { ...text, enum: ["qualified", "completed", "revoked"] },
    }),
  },
  confirm_training_block_assignment: {
    summary: "Approve the reviewed first teaching block",
    description:
      administrator +
      "Uses the observed review version and a retry-stable UUID. Atomically rechecks the nonbinding reservation, exact role, approved compensation and native session conflicts. Only a confirmed receipt is a binding assignment.",
    parameters: {
      p_job_id: uuid,
      p_lecturer_id: uuid,
      p_version: version,
      p_request_id: uuid,
      p_reason: reason,
    },
    result: object({ status: text, claim_id: uuid }, ["status"]),
  },
};
