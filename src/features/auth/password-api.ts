/** Change the password through native Auth without rewriting the browser session. */
import type { Session } from "@supabase/supabase-js";
import { checkedMutationSession } from "./mutation-session";
import { matchesNativeSession } from "./session-cache-boundary";

/** Pin the initiating native session on the write and verify its current receipt. */
export async function saveNativePassword(expected: Session, password: string) {
  const { client, session } = await checkedMutationSession(
    expected.user.id,
    expected,
  );
  const backend = import.meta.env.VITE_SUPABASE_URL;
  const key = import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY;
  if (!backend || !key) throw new Error("backend_not_configured");
  // The SDK's updateUser saves its captured session after the request settles.
  // Use the same native endpoint without writing old credentials after logout.
  const response = await fetch(`${backend.replace(/\/+$/, "")}/auth/v1/user`, {
    method: "PUT",
    headers: {
      apikey: key,
      Authorization: `Bearer ${session.access_token}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ password }),
    credentials: "omit",
    cache: "no-store",
    redirect: "error",
    signal: AbortSignal.timeout(15_000),
  });
  if (!response.ok) {
    void response.body?.cancel().catch(() => undefined);
    throw new Error("password_change_unconfirmed");
  }
  const user: unknown = await response.json();
  if (
    !user ||
    typeof user !== "object" ||
    !("id" in user) ||
    user.id !== expected.user.id
  )
    throw new Error("password_change_unconfirmed");
  const latest = await client.auth.getSession();
  if (latest.error || !matchesNativeSession(session, latest.data.session))
    throw new Error("account_changed");
}
