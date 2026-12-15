/** Mixed installations only. Native releases omit this module and never
 * construct a privileged PostgREST client for the service workers. */
import { createClient } from "npm:@supabase/supabase-js@2.119.0";

import { gateway } from "./gateway.ts";

const auth = { persistSession: false, autoRefreshToken: false };

export function serviceClient(env: (name: string) => string | undefined) {
  const url = env("SUPABASE_URL");
  const key = env("SUPABASE_SERVICE_ROLE_KEY");
  return url && key
    ? createClient(url, key, { auth, global: { fetch: gateway(url).fetch } })
    : null;
}

export async function authenticatedClient(authorization: string) {
  const client = callerClient(
    Deno.env.get("SUPABASE_URL") ?? "",
    Deno.env.get("SUPABASE_ANON_KEY") ?? "",
    authorization.slice(7),
  );
  return (await client.auth.getUser(authorization.slice(7))).error
    ? null
    : client;
}

export function callerClient(url: string, key: string, token: string) {
  return createClient(url, key, {
    auth,
    global: {
      headers: { Authorization: `Bearer ${token}` },
      fetch: gateway(url).fetch,
    },
  });
}
