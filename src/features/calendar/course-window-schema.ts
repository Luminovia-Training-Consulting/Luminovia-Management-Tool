/** Shared published-course calendar result for the browser and Internal OpenAPI. */
import { z } from "zod";
import { validZone } from "../../lib/dates.ts";

const calendarCourseRunSchema = z.strictObject({
  id: z.uuid(),
  template_id: z.uuid(),
  organisation_id: z.uuid().nullable(),
  time_zone: z.string().refine(validZone),
  course_sessions: z.array(
    z.strictObject({
      id: z.uuid(),
      starts_at: z.iso.datetime({ offset: true }),
      ends_at: z.iso.datetime({ offset: true }),
    }),
  ),
  course_templates: z
    .strictObject({
      title: z.string(),
      course_template_topics: z.array(
        z.strictObject({
          topics: z
            .strictObject({
              id: z.uuid(),
              label_de: z.string(),
              label_en: z.string(),
            })
            .nullable(),
        }),
      ),
    })
    .nullable(),
  organisations: z.strictObject({ name: z.string() }).nullable(),
  lecturers: z.array(
    z.strictObject({
      id: z.uuid(),
      display_name: z.string(),
    }),
  ),
});

/** Relations remain null when hidden by the caller's policies. */
export const calendarCourseRunsPageSchema = z.strictObject({
  items: z.array(calendarCourseRunSchema).max(250),
  next_after: z.uuid().nullable(),
});

export type CalendarCourseRun = z.infer<typeof calendarCourseRunSchema>;
