import { createClient } from "npm:@supabase/supabase-js@2.119.0";
import { nativeWorkerEnabled, nativeService } from "./native.ts";

// Pin each worker at boot. Native workers never read a service key and
// cannot fall back to a privileged database call after a socket failure.
export function serviceRpc(
  family: "entry" | "integration" | "launch",
  env: (name: string) => string | undefined = (name) => Deno.env.get(name),
) {
  const native = nativeWorkerEnabled(family);
  const url = native ? undefined : env("SUPABASE_URL");
  const key = native ? undefined : env("SUPABASE_SERVICE_ROLE_KEY");
  const client = url && key ? createClient(url, key, {
    auth: { persistSession: false, autoRefreshToken: false },
  }) : null;
  if (!native && !client) return null;
  return (name: string, args: Record<string, unknown>) =>
    nativeService(family, name, args, () => {
      if (!client) throw new Error("service unavailable");
      return client.rpc(name, args);
    });
}
