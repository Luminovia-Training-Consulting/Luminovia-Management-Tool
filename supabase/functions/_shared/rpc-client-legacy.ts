/** Mixed installations only. Native releases omit this module and never
 * construct a privileged PostgREST client for the service workers. */
import { createClient } from "npm:@supabase/supabase-js@2.119.0";

const auth = { persistSession: false, autoRefreshToken: false };

export function serviceClient(env: (name: string) => string | undefined) {
  const url = env("SUPABASE_URL");
  const key = env("SUPABASE_SERVICE_ROLE_KEY");
  return url && key ? createClient(url, key, { auth }) : null;
}

export async function authenticatedClient(authorization: string) {
  const client = createClient(
    Deno.env.get("SUPABASE_URL") ?? "",
    Deno.env.get("SUPABASE_ANON_KEY") ?? "",
    { auth, global: { headers: { Authorization: authorization } } },
  );
  return (await client.auth.getUser(authorization.slice(7))).error ? null : client;
}
