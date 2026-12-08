import { z } from "zod";

const instant = z.iso.datetime({ offset: true }).nullable();

export const courseDirectoryRequest = z.strictObject({
  p_after_starts_at: instant,
  p_after_id: z.uuid().nullable(),
  p_search: z.string().nullable(),
});

export const courseDirectoryPage = z.strictObject({
  items: z
    .array(
      z.strictObject({
        id: z.uuid(),
        title: z.string(),
        time_zone: z.string(),
        lms_enabled: z.boolean(),
        starts_at: instant,
        ends_at: instant,
        organisation_name: z.string().nullable(),
        instructor_names: z.array(z.string()),
        session_count: z.number().int().nonnegative(),
        elapsed_session_count: z.number().int().nonnegative(),
      }),
    )
    .max(40),
  next_cursor: z.strictObject({ at: instant, id: z.uuid() }).nullable(),
});
