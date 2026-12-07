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
});

export type CourseWorkspaceNavigation = z.infer<
  typeof courseWorkspaceNavigationSchema
>;
