/** Document the dedicated server-to-server planning routes and account token management. */
import { z } from "zod";
import {
  platformDocumentSchema,
  platformPlanResultSchema,
  platformTargetsSchema,
} from "../platform-json/contracts.ts";

const uuid = { type: "string", format: "uuid" };
const timestamp = { type: "string", format: "date-time" };
const optionalTimestamp = { ...timestamp, type: ["string", "null"] };
const scopes = {
  type: "array",
  maxItems: 2,
  uniqueItems: true,
  items: { enum: ["planning.read", "planning.write"] },
};
const object = (
  properties: Record<string, unknown>,
  required = Object.keys(properties),
) => ({ type: "object", additionalProperties: false, required, properties });
const json = (schema: unknown) => ({ "application/json": { schema } });
const success = (description: string, schema: unknown) => ({
  "200": { description, content: json(schema) },
});

const metadata = object({
  id: uuid,
  label: { type: "string", minLength: 1, maxLength: 120 },
  scopes: { ...scopes, minItems: 1 },
  created_at: timestamp,
  expires_at: timestamp,
  last_used_at: optionalTimestamp,
  revoked_at: optionalTimestamp,
});
const overview = object({
  eligible: { type: "boolean" },
  scopes,
  tokens: { type: "array", maxItems: 100, items: metadata },
});

/** Use exact projections in the reference, especially the single response carrying a secret. */
export const accountApiTokenDocumentation = {
  account_api_access: {
    summary: "Read account planning API access and token metadata",
    description:
      "Requires an active internal administrator's native session with current account management access. Returns the target account's current eligibility, allowed scopes and token metadata. Token credentials and digests are absent.",
    result: overview,
  },
  set_account_api_access: {
    summary: "Set the allowed planning scopes of an account",
    description:
      "Only an internal administrator can grant scopes. An empty list switches off API access. Removing a scope revokes affected tokens. Supply p_expected_scopes from the last read to catch concurrent changes.",
    parameters: { p_scopes: scopes, p_expected_scopes: scopes },
    result: overview,
    errors: { "409": "The scope configuration has changed. Read it again." },
  },
  issue_account_api_token: {
    summary: "Issue a time-limited account planning API token",
    description:
      "Returns the token once. Keep it in a secret manager and use it only as the Bearer credential for its dedicated planning routes. Select scopes already granted to the eligible active account. Sign in normally for native session routes.",
    parameters: {
      p_label: { type: "string", minLength: 1, maxLength: 120 },
      p_scopes: { ...scopes, minItems: 1 },
      p_days: { type: "integer", minimum: 1, maximum: 90 },
    },
    result: object({
      token: metadata,
      credential: {
        type: "string",
        format: "password",
        pattern: "^lvp_[0-9a-f-]{36}_[0-9a-f]{64}$",
      },
    }),
  },
  revoke_account_api_token: {
    summary: "Revoke the selected account's planning API token",
    description:
      "An internal administrator can revoke a token by its ID and owning user ID. Replay returns the current revoked metadata. Revocation applies immediately to the next authorised request.",
    result: metadata,
  },
};

const kinds = ["course_run", "course_template", "job"] as const;
const tokenAuth = [{ accountPlanningToken: [] }];
const rejected = (description: string) => ({
  description,
  content: json({
    oneOf: [
      object({ code: { type: "string" } }),
      object({ error: { type: "string" } }),
    ],
  }),
});
const errors = {
  "400": rejected("Invalid input or an unsupported planning operation"),
  "401": rejected(
    "Missing, invalid, expired or revoked token, or unavailable account",
  ),
  "403": rejected(
    "Scope or current resource access denied, or browser request",
  ),
  "409": rejected("The edit conflicts with the current planning revision"),
  "429": rejected("The token's request budget is exhausted"),
  "503": rejected("Planning API unavailable"),
};

/** Token routes use a separate credential and appear only in the Internal OpenAPI download. */
export const accountPlanningTokenPaths = {
  "/functions/v1/portal-api/v1/token_planning_targets": {
    get: {
      operationId: "tokenPlanningTargets",
      tags: ["Account planning API"],
      summary: "List course and assignment records with a planning token",
      description:
        "Requires planning.read. Send the JSON arguments in the input query parameter. For another page pass next_cursor as p_after_id. Use a server client without an Origin header.",
      security: tokenAuth,
      parameters: [
        {
          name: "input",
          in: "query",
          required: true,
          content: json(
            object(
              {
                p_kind: { enum: kinds },
                p_query: { type: ["string", "null"], maxLength: 120 },
                p_after_id: { ...uuid, type: ["string", "null"] },
                p_limit: {
                  type: ["integer", "null"],
                  minimum: 1,
                  maximum: 50,
                  default: 20,
                },
              },
              ["p_kind"],
            ),
          ),
        },
      ],
      responses: {
        ...success(
          "Page of IDs and labels with current native planning access",
          z.toJSONSchema(platformTargetsSchema),
        ),
        ...errors,
      },
    },
  },
  "/functions/v1/portal-api/v1/token_planning_plan": {
    patch: {
      operationId: "tokenPlanningPlan",
      tags: ["Account planning API"],
      summary: "Read or update existing planning records with a token",
      description:
        "Read operations require planning.read. An update, including a rehearsal, requires planning.write and the current revision. Use p_apply=false to rehearse. Keep the same request ID and payload when retrying an uncertain apply. Course templates, courses and assignments use the existing validation and audit rules. Use a server client without an Origin header.",
      security: tokenAuth,
      requestBody: {
        required: true,
        content: json(
          object({
            p_document: {
              ...platformDocumentSchema(
                kinds.map((kind) => ({ kind, actions: ["read", "update"] })),
              ),
              description:
                "Ordered reads and updates of existing course templates, courses or assignments only.",
            },
            p_request_id: uuid,
            p_apply: { type: "boolean" },
          }),
        ),
      },
      responses: {
        ...success(
          "Current planning or the rehearsed or committed update",
          z.toJSONSchema(platformPlanResultSchema),
        ),
        ...errors,
      },
    },
  },
};
