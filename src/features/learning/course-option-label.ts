/** Identify a scheduled run in compact pickers using its already authorised catalogue fields. */
import { dateTimeOrNull } from "../../lib/dates";
import type { CourseOverview } from "./api";

export type CourseOption = Pick<CourseOverview, "title" | "organisation_name"> &
  Partial<Pick<CourseOverview, "starts_at" | "time_zone">>;

/** Place the short start date first so long, repeated titles cannot hide it. */
export function courseOptionLabel(course: CourseOption, language: string) {
  const start =
    course.starts_at && course.time_zone
      ? dateTimeOrNull(course.starts_at, language, course.time_zone, "short")
      : null;
  return [start, course.title, course.organisation_name]
    .filter(Boolean)
    .join(" · ");
}
