/** Standalone schemas shared by the browser and the API explorer generator. */
import { z } from "zod";

const time = z.iso.datetime({ offset: true });
export const signedLessonSchema = z.object({
  revision: z.number().int().positive(),
  lecturer_name: z.string(),
  scheduled_start: time,
  scheduled_end: time,
  time_zone: z.string(),
  topic: z.string(),
  description: z.string(),
  signed_at: time,
});
export const lessonLogItemSchema = z.object({
  session_id: z.uuid(),
  course_run_id: z.uuid(),
  title: z.string(),
  lecturer_name: z.string(),
  scheduled_start: time,
  scheduled_end: time,
  time_zone: z.string(),
  can_sign: z.boolean(),
  expected_revision: z.number().int().nonnegative().nullable(),
  signed: signedLessonSchema.nullable(),
  history: z.array(signedLessonSchema),
});
export const lessonLogPageSchema = z.object({
  items: z.array(lessonLogItemSchema),
  has_more: z.boolean(),
});

export type LessonLogItem = z.infer<typeof lessonLogItemSchema>;
export type SignedLesson = z.infer<typeof signedLessonSchema>;
export const lessonLogScopes = ["own", "management", "customer"] as const;
export type LessonLogScope = (typeof lessonLogScopes)[number];
