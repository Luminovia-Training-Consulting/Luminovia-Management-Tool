import { z } from "zod";
import { validZone } from "../../lib/dates";

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
export const runSchema = z.object({
  template_id: z.uuid(),
  organisation_id: z.string(),
  time_zone: z.string().refine(validZone),
  delivery_type: z.enum(["online", "onsite"]),
  venue: z.string().max(500),
  teaching_language: z.enum(["", "de", "en"]).optional(),
  exam_required: z.boolean().optional(),
  archived: z.boolean(),
  sessions: z
    .array(
      z.object({
        starts_at: z.string().min(1),
        ends_at: z.string().min(1),
        // Form-local identity follows a retained row through remove/reorder.
        // It is never included in the normalized server session payload.
        source_session_id: z.string().optional(),
      }),
    )
    .min(1)
    .max(60),
});

/** Use the complete reviewed company draft and its revision as one form input. */
export const companyCourseDraftSnapshot = z.object({
  revision: z.string().regex(/^[0-9a-f]{64}$/),
  run: z.object({
    id: z.uuid(),
    template_id: z.uuid(),
    organisation_id: z.uuid(),
    time_zone: z.string(),
    delivery_type: z.enum(["online", "onsite"]),
    venue: z.string(),
    teaching_language: z.enum(["de", "en"]).nullable(),
    published: z.literal(false),
    archived_at: z.string().nullable(),
    creation_origin: z.literal("company"),
    course_sessions: z.array(
      z.object({ id: z.uuid(), starts_at: z.string(), ends_at: z.string() }),
    ),
  }),
});
