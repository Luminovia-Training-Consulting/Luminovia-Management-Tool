import { db } from "./supabase";

// A missing function during a staged rollout is the only compatibility
// signal. Permissions, cancellation, transport failures and null results
// must never trigger a second read through a different authorization path.
export async function nativeRead<T>(
  route: string,
  args: Record<string, unknown>,
  signal?: AbortSignal,
  token?: string,
): Promise<T | undefined> {
  signal?.throwIfAborted();
  const request = db().rpc(route, args);
  if (token) request.setHeader("Authorization", `Bearer ${token}`);
  if (signal) request.abortSignal(signal);
  const { data, error } = await request;
  signal?.throwIfAborted();
  if (
    !import.meta.env.PORTAL_STORAGE_ONLY &&
    error?.code === "PGRST202" &&
    error.message.includes(route)
  )
    return undefined;
  if (error) throw error;
  return data as T;
}
