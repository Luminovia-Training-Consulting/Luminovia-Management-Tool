/** Check the initiating session before dispatch so multi-step writes can pin its current token. */
import type { Session } from "@supabase/supabase-js";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { matchesNativeSession } from "./session-cache-boundary";

export async function checkedMutationSession(
  actor: string,
  expected: Session | null,
) {
  requireOnline();
  if (!expected || expected.user.id !== actor)
    throw new Error("account_changed");
  const client = db();
  const {
    data: { session },
    error,
  } = await client.auth.getSession();
  if (error || !session || !matchesNativeSession(expected, session))
    throw new Error("account_changed");
  return { client, session };
}
