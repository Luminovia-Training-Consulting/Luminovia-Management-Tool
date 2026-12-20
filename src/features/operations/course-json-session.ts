import { courseJsonContext } from "./course-json-context";

/** Stop the whole batch only for session failures, not per-course permissions. */
export function isCourseJsonSessionFailure(error: unknown) {
  if (courseJsonContext(error).status === 401) return true;
  if (
    error instanceof Error &&
    (error.message === "account_changed" ||
      error.message === "authentication_required")
  )
    return true;
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    (error.code === "PT401" ||
      error.code === "PGRST301" ||
      error.code === "PGRST302")
  );
}
