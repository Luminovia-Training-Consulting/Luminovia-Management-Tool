import { readFailure } from "../../lib/database-errors";
import { db } from "../../lib/supabase";

// A directory can mount dozens of avatars in one frame. Reserve server capacity
// for the page itself and discard queued work on navigation or session changes.
let activeReads = 0;
const details = new Set<() => void>();
const avatars = new Set<() => void>();
async function readSlot(signal: AbortSignal, avatar: boolean) {
  const waitingSelections = avatar ? avatars : details;
  signal.throwIfAborted();
  if (activeReads < 2) {
    activeReads++;
    return;
  }
  await new Promise<void>((resolve, reject) => {
    const cancel = () => {
      waitingSelections.delete(start);
      reject(signal.reason);
    };
    const start = () => {
      waitingSelections.delete(start);
      signal.removeEventListener("abort", cancel);
      resolve();
    };
    waitingSelections.add(start);
    signal.addEventListener("abort", cancel, { once: true });
  });
}

type Projection =
  | "profile_avatar"
  | "person_contact"
  | "person_profile"
  | "profile_courses"
  | "lecturer_reviews";

/** Only these read-only RPCs may retry. A retry rejoins the queue after its delay. */
export const profileReadPolicy = {
  retry: (count: number, error: unknown) =>
    count === 0 && readFailure(error)?.key === "readService",
  retryDelay: () => 350 + Math.floor(Math.random() * 250),
};

export async function profileRead<T>(
  projection: Projection,
  target: string,
  signal: AbortSignal,
) {
  await readSlot(signal, projection === "profile_avatar");
  try {
    signal.throwIfAborted();
    const { data, error, status } = await db()
      .rpc(projection, { p_user_id: target })
      .abortSignal(signal);
    signal.throwIfAborted();
    if (error) {
      // The client keeps the HTTP status outside the PostgREST error body.
      if ([401, 403, 429].includes(status))
        throw Object.assign(new Error("profile_rejected", { cause: error }), {
          status,
          code: error.code,
        });
      if ((status === 502 || status === 503) && !readFailure(error))
        throw Object.assign(
          new Error("profile_unavailable", { cause: error }),
          { status },
        );
      throw error;
    }
    return data as T;
  } finally {
    const next = (details.size ? details : avatars).values().next();
    if (next.done) activeReads--;
    else next.value();
  }
}
