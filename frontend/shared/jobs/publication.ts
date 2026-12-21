import { z } from "zod";
export const audienceSchema = z.enum(["marketplace", "selected", "priority"]);
export const personSchema = z.object({ id: z.uuid(), name: z.string() });
export const planSchema = z.object({
  version: z.number().int().positive(),
  time_zone: z.string(),
  can_schedule: z.boolean(),
  state: z
    .enum([
      "scheduled",
      "active",
      "released",
      "expired",
      "cancelled",
      "blocked",
    ])
    .nullable(),
  audience: audienceSchema.nullable(),
  opens_at: z.iso.datetime({ offset: true }).nullable(),
  selection_ends_at: z.iso.datetime({ offset: true }).nullable(),
  invitees: z.array(
    personSchema.extend({
      status: z.enum([
        "accepted",
        "cancelled",
        "expired",
        "scheduled",
        "available",
      ]),
    }),
  ),
});
export type Audience = z.infer<typeof audienceSchema>;
export type Person = z.infer<typeof personSchema>;
export type Schedule = {
  audience: Audience;
  opens_at: string | null;
  selection_ends_at: string | null;
  lecturer_ids: string[];
};
export type Action =
  | { kind: "schedule"; payload: Schedule }
  | { kind: "cancel"; payload: Record<string, never> }
  | { kind: "cancel_invitation"; payload: { lecturer_id: string } };
