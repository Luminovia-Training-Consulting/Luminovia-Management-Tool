import type { Session } from "@supabase/supabase-js";
import { saveBlob } from "../../lib/blob-download";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";

/** Save the reviewed JSON with the caller's portable filename. */
export function downloadCourseJson(value: unknown, filename: string) {
  saveBlob(
    new Blob([JSON.stringify(value, null, 2) + "\n"], {
      type: "application/json",
    }),
    filename,
  );
}

/** Scope React dialog state to both user ID and active session cache boundary. */
export function sessionKey(session: Session) {
  return `${session.user.id}:${sessionCacheBoundary(session.access_token) ?? "local"}`;
}
