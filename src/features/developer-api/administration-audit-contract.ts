import { z } from "zod";

const instant = z.iso.datetime({ offset: true });
const auditEvent = z.strictObject({
  id: z.uuid(),
  actor_name: z.string(),
  action: z.string(),
  resource_id: z.uuid().nullable(),
  created_at: instant,
  resource_kind: z.string().optional(),
  changed_fields: z.array(z.string()).optional(),
  payment: z
    .strictObject({ amount: z.string(), currency: z.string().length(3) })
    .optional(),
});
const auditPage = z.strictObject({
  items: z.array(auditEvent).max(100),
  has_more: z.boolean(),
  next_cursor: z.strictObject({ at: instant, id: z.uuid() }).nullable(),
  from: instant,
  to: instant,
  actions: z.array(z.string()),
  can_clear: z.boolean().optional(),
});

const query = z.strictObject({
  p_from: instant.nullable().optional(),
  p_to: instant.nullable().optional(),
  p_action: z.string().optional(),
  p_search: z.string().max(160).optional(),
  p_before_at: instant.nullable().optional(),
  p_before_id: z.uuid().nullable().optional(),
  p_limit: z.number().int().min(1).max(100).optional(),
});

const exportQuery = z.strictObject({
  p_from: instant,
  p_to: instant,
  p_action: z.string(),
  p_search: z.string().max(160),
});
const auditExport = z.strictObject({
  format: z.literal("luminovia.audit.export"),
  version: z.literal(1),
  items: z.array(auditEvent).max(1000),
  from: instant,
  to: instant,
});
const exportResponses = {
  "200": {
    description: "Authorised operational log snapshot",
    content: { "application/json": { schema: z.toJSONSchema(auditExport) } },
  },
  "400": { description: "Invalid audit filters" },
  "500": {
    description:
      "Matching rows exceed 1,000 (SQLSTATE 54000), or the export failed",
  },
  "401": { description: "An authenticated session is required" },
  "403": { description: "The current account cannot export the audit trail" },
};
const exportDescription =
  "Uses the same filters, retention, role, redaction and licence rules as the administration log. If more than 1,000 events match, narrow the date range or filters and retry.";

export const administrationAuditPaths = {
  "/rest/v1/rpc/export_admin_audit_events": {
    get: {
      operationId: "native_export_admin_audit_events_get",
      tags: ["Administrative audit"],
      summary: "Export the filtered administration log as JSON",
      description: exportDescription,
      parameters: Object.entries(exportQuery.shape).map(([name, schema]) => ({
        in: "query",
        name,
        required: true,
        schema: z.toJSONSchema(schema),
      })),
      responses: exportResponses,
    },
    post: {
      operationId: "native_export_admin_audit_events",
      tags: ["Administrative audit"],
      summary: "Export the filtered administration log as JSON",
      description: exportDescription,
      requestBody: {
        required: true,
        content: {
          "application/json": { schema: z.toJSONSchema(exportQuery) },
        },
      },
      responses: exportResponses,
    },
  },
  "/rest/v1/rpc/admin_audit_events": {
    post: {
      operationId: "native_admin_audit_events",
      tags: ["Administrative audit"],
      summary: "Read the 30-day administration audit trail",
      description:
        "Requires current administration or management audit authority. The requested half-open date range and cursor query only events retained within the last 30 days. Payments show amounts and currency only with the corresponding current finance authority. Course file shares and preparation changes expose the action, actor and course ID. Private file names, access details and teaching content are omitted. Use both fields of next_cursor.",
      requestBody: {
        required: false,
        content: { "application/json": { schema: z.toJSONSchema(query) } },
      },
      responses: {
        "200": {
          description: "Current audited activity",
          content: {
            "application/json": { schema: z.toJSONSchema(auditPage) },
          },
        },
        "400": { description: "Invalid date range, action, search or cursor" },
        "401": { description: "An authenticated session is required" },
        "403": {
          description: "The current account cannot read the audit trail",
        },
        "503": { description: "The audit trail is temporarily unavailable" },
      },
    },
  },
  "/rest/v1/rpc/clear_administration_activity": {
    post: {
      operationId: "native_clear_administration_activity",
      tags: ["Administrative audit"],
      summary: "Clear the administration activity trail",
      description:
        "Permanently clears the 30-day operational trail after explicit confirmation by an active administrator or owner with an active licence where applicable. The call preserves underlying business receipts.",
      requestBody: {
        required: true,
        content: {
          "application/json": {
            schema: z.toJSONSchema(
              z.strictObject({ p_confirm: z.literal(true) }),
            ),
          },
        },
      },
      responses: {
        "200": {
          description: "Number of deleted activity entries",
          content: {
            "application/json": {
              schema: z.toJSONSchema(
                z.strictObject({ removed: z.number().int().nonnegative() }),
              ),
            },
          },
        },
        "400": { description: "Explicit confirmation is required" },
        "401": { description: "An authenticated session is required" },
        "403": { description: "The current account cannot clear activity" },
      },
    },
  },
};
