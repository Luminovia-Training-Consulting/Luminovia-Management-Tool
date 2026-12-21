import { teachingLink } from "../dashboard/personal-api";
import type { CourseWorkspace } from "./api";

import { isMeetingUrl } from "../../../frontend/shared/operations/meeting-url.ts";
export * from "../../../frontend/shared/operations/meeting-url.ts";
export function courseClassroom(course: CourseWorkspace) {
  if (
    course.delivery_type !== "online" ||
    course.meeting_link?.company_platform
  )
    return null;
  const published = course.meeting_link?.url;
  if (published) return isMeetingUrl(published) ? published : null;
  return teachingLink(course.venue);
}
