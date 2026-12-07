/** API contract for the portal's versioned teaching evidence. */
import { z } from "zod";
import {
  deliveryDraftSchema,
  deliveryHistorySchema,
  deliveryPageSchema,
  deliveryReviewActions,
  deliveryScopes,
  deliverySessionSchema,
} from "../changes/delivery-schema.ts";
import {
  lessonLogItemSchema,
  lessonLogPageSchema,
  lessonLogScopes,
  signedLessonSchema,
} from "../changes/course-lesson-log-schema.ts";
import { nativeExplorerPaths } from "./native-contract.ts";

const session = { p_session_id: z.uuid() };
const mutation = {
  ...session,
  p_expected_version: z.number().int().min(0).max(2147483647),
  p_request_id: z
    .uuid()
    .describe("Reuse only for a retry of the identical action."),
};
const listFilters = {
  p_scope: z.enum(deliveryScopes).optional().meta({ default: "own" }),
  p_limit: z.number().int().min(1).max(100).optional().meta({ default: 50 }),
};
const listInput = z.union([
  z.strictObject({
    ...listFilters,
    p_before_at: z.null().optional(),
    p_before_id: z.null().optional(),
  }),
  z.strictObject({
    ...listFilters,
    p_before_at: z.iso.datetime({ offset: true }),
    p_before_id: z.uuid(),
  }),
]);
const error = z.object({
  code: z.string(),
  message: z.string(),
  hint: z.string().nullable().optional(),
  details: z.string().nullable().optional(),
});

const json = (schema: z.ZodType, io: "input" | "output" = "output") => ({
  "application/json": { schema: z.toJSONSchema(schema, { io }) },
});

function operation(
  name: string,
  description: string,
  input: z.ZodType,
  output: z.ZodType,
  tag = "Delivery evidence",
) {
  const path = `/rest/v1/rpc/${name}` as const;
  const native = nativeExplorerPaths[path]?.post;
  const fault = (description: string) => ({
    description,
    content: json(error),
  });
  return [
    path,
    {
      post: {
        ...native,
        operationId: `native_${name}`,
        summary: name.replaceAll("_", " "),
        description,
        tags: [tag],
        requestBody: {
          required: name !== "delivery_sessions",
          content: json(input, "input"),
        },
        responses: {
          ...native?.responses,
          "200": {
            description:
              "Authorised current evidence or an exact write receipt.",
            content: json(output),
          },
          "400": fault(
            "Invalid input, unavailable transition or changed replay payload.",
          ),
          "401": fault("Authentication required."),
          "403": fault(
            "Current scope, teaching ownership or independent review authority required.",
          ),
          "404": fault("Arguments do not identify the delivery RPC."),
          "409": fault("The reviewed version has changed."),
        },
      },
    },
  ] as const;
}

export const deliveryEvidencePaths = Object.fromEntries([
  operation(
    "course_lesson_log_list",
    "List completed teaching sessions that the current lecturer can record, or signed entries in the current management or own-company scope. Send both cursor values to advance. To filter by course, send p_course_run_id, an explicit limit and both cursor values (null on the first page).",
    z.union([
      z.strictObject({
        p_scope: z.enum(lessonLogScopes),
        p_limit: z
          .number()
          .int()
          .min(1)
          .max(50)
          .optional()
          .meta({ default: 25 }),
        p_before_at: z.null().optional(),
        p_before_id: z.null().optional(),
      }),
      z.strictObject({
        p_scope: z.enum(lessonLogScopes),
        p_limit: z
          .number()
          .int()
          .min(1)
          .max(50)
          .optional()
          .meta({ default: 25 }),
        p_before_at: z.iso.datetime({ offset: true }),
        p_before_id: z.uuid(),
      }),
      z.strictObject({
        p_scope: z.enum(lessonLogScopes),
        p_limit: z.number().int().min(1).max(50),
        p_before_at: z.null(),
        p_before_id: z.null(),
        p_course_run_id: z.uuid(),
      }),
      z.strictObject({
        p_scope: z.enum(lessonLogScopes),
        p_limit: z.number().int().min(1).max(50),
        p_before_at: z.iso.datetime({ offset: true }),
        p_before_id: z.uuid(),
        p_course_run_id: z.uuid(),
      }),
    ]),
    lessonLogPageSchema,
    "Class log",
  ),
  operation(
    "course_lesson_log_detail",
    "Read a scheduled class-log entry and up to 24 earlier permitted signatures. Current company members receive only entries signed for their own course and company.",
    z.strictObject(session),
    lessonLogItemSchema,
    "Class log",
  ),
  operation(
    "sign_course_lesson_log",
    "Explicitly sign the reviewed lesson topic and description with the current assigned lecturer's account. The server stores the exact scheduled interval, revision, signer and time. Repeat only identical input with the same request ID.",
    z.strictObject({
      ...session,
      p_expected_revision: z.number().int().min(0).max(2147483647),
      p_expected_start: z.iso.datetime({ offset: true }),
      p_expected_end: z.iso.datetime({ offset: true }),
      p_topic: z.string().min(1).max(200),
      p_description: z.string().min(1).max(4000),
      p_request_id: z.uuid(),
    }),
    signedLessonSchema,
    "Class log",
  ),
  operation(
    "delivery_sessions",
    "Find retained teaching evidence in the current own, management or customer scope. Send both cursor values to advance a page.",
    listInput,
    deliveryPageSchema,
  ),
  operation(
    "delivery_session",
    "Read the exact session and existing retained evidence. Customer views contain only confirmed evidence with protected notes removed.",
    z.strictObject(session),
    deliverySessionSchema,
  ),
  operation(
    "delivery_history",
    "Read retained versions and matching decision events under the current evidence scope.",
    z.strictObject(session),
    deliveryHistorySchema,
  ),
  operation(
    "save_delivery_draft",
    "Edit a retained evidence draft or correct an independently reopened submission. Submitted revisions and agreed teaching times remain immutable.",
    z.strictObject({
      ...mutation,
      p_payload: deliveryDraftSchema,
    }),
    deliverySessionSchema,
  ),
  operation(
    "submit_delivery",
    "Submit the exact saved teaching evidence as a new retained revision.",
    z.strictObject(mutation),
    deliverySessionSchema,
  ),
  operation(
    "review_delivery",
    "An independent reviewer confirms or reopens the current evidence. A dispute or correction requires a reason of at least five characters.",
    z.discriminatedUnion("p_action", [
      z.strictObject({
        ...mutation,
        p_action: z.literal(deliveryReviewActions[0]),
        p_note: z.string().max(2000),
      }),
      z.strictObject({
        ...mutation,
        p_action: z.literal(deliveryReviewActions[1]),
        p_note: z.string().min(5).max(2000),
      }),
      z.strictObject({
        ...mutation,
        p_action: z.literal(deliveryReviewActions[2]),
        p_note: z.string().min(5).max(2000),
      }),
    ]),
    deliverySessionSchema,
  ),
  operation(
    "confirm_customer_delivery",
    "The assigned customer can acknowledge the current confirmed submission once.",
    z.strictObject(mutation),
    deliverySessionSchema,
  ),
]);
