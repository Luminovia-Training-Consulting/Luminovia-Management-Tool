import { z } from "zod";

export const courseWorkspaceNavigationSchema = z.strictObject({
  access: z.strictObject({
    manager: z.boolean(),
    teacher: z.boolean(),
    learner: z.boolean(),
    client: z.boolean(),
    staff: z.boolean(),
  }),
  lms_enabled: z.boolean(),
  ended: z.boolean(),
  has_sessions: z.boolean(),
  exam_required: z.boolean(),
  course: z
    .strictObject({
      id: z.uuid(),
      title: z.string(),
      time_zone: z.string(),
      starts_at: z.iso.datetime({ offset: true }).nullable(),
      organisation_name: z.string().nullable(),
      syllabus: z.string().optional(),
    })
    .optional(),
});

export type CourseWorkspaceNavigation = z.infer<
  typeof courseWorkspaceNavigationSchema
>;
