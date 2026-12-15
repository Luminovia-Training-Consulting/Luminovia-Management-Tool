import { GoTrueClient } from "npm:@supabase/auth-js@2.119.0";
import { gateway, gatewayHeaders } from "./gateway.ts";

// A single stateless verifier can serve concurrent requests. Always provide
// the caller's explicit JWT and never persist, refresh or infer a session.
export function userVerifier(url: string, key: string) {
  const target = gateway(url, "auth");
  const auth = new GoTrueClient({
    url: target.url,
    headers: gatewayHeaders(key),
    fetch: target.fetch,
    persistSession: false,
    autoRefreshToken: false,
    detectSessionInUrl: false,
    skipAutoInitialize: true,
  });
  return (token: string) => {
    if (
      !token || /\s/.test(token) || token === key ||
      token === Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")
    ) {
      throw new Error("invalid user credential");
    }
    return auth.getUser(token);
  };
}
