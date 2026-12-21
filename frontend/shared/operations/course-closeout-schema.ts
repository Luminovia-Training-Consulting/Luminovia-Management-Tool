import { z } from "zod";

const uuid = z.uuid();
const date = z.iso.datetime({ offset: true });
export const courseCloseoutKind = z.enum(["attendance", "grade", "submission"]);
export const courseCloseoutRequest = z.strictObject({
  p_course_run_id: uuid,
  p_review_token: z.string().regex(/^[a-f0-9]{32}$/),
  p_assignees: z.partialRecord(courseCloseoutKind, uuid),
});
export const courseCloseoutResponse = z.object({
  can_close: z.boolean(),
  review_token: z.string().regex(/^[a-f0-9]{32}$/),
  items: z.array(
    z.object({
      kind: courseCloseoutKind,
      person_id: uuid,
      person: z.string(),
      session_id: uuid.nullable(),
      session_start: date.nullable(),
    }),
  ),
  staff: z.array(z.object({ id: uuid, name: z.string() })),
  confirmed_at: date.nullable(),
  followups: z.partialRecord(
    courseCloseoutKind,
    z.object({
      task_id: uuid,
      name: z.string(),
      state: z.enum(["open", "doing", "done", "cancelled"]),
    }),
  ),
});

export const courseCloseoutFollowupSchema = z.object({
  course_run_id: uuid,
  title: z.string(),
  state: z.enum(["open", "doing", "done", "cancelled"]),
  due_at: date.nullable(),
  time_zone: z.string(),
  version: z.number().int().positive(),
  can_update: z.boolean(),
});

export const trainingEscalationDetailSchema =
  courseCloseoutFollowupSchema.extend({ description: z.string() });
export const cursorSchema = z.object({
  at: z.iso.datetime({ offset: true }),
  id: z.uuid(),
});
export const overviewSchema = z.object({
  items: z
    .array(
      courseCloseoutFollowupSchema
        .pick({ title: true, state: true, due_at: true, time_zone: true })
        .extend({
          id: z.uuid(),
          course_title: z.string(),
        }),
    )
    .max(30),
  next_cursor: cursorSchema.nullable(),
});
