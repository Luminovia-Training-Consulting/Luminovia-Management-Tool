/** Keep private browser exports attached to the native session that started them. */
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { sessionCacheBoundary } from "./session-cache-boundary";

/** Call before the authorised read and again before releasing its result. */
export async function requireExportSession(
  actor: string,
  boundary: string | null,
) {
  requireOnline();
  const { data, error } = await db().auth.getSession();
  if (
    boundary === null ||
    error ||
    data.session?.user.id !== actor ||
    sessionCacheBoundary(data.session.access_token) !== boundary
  ) {
    throw new Error("account_changed");
  }
  return data.session;
}
