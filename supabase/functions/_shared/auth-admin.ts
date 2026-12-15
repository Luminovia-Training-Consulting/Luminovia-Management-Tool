import { GoTrueAdminApi } from "npm:@supabase/auth-js@2.119.0";
import { gateway, gatewayHeaders } from "./gateway.ts";

export function authAdmin(url: string, key: string) {
  const target = gateway(url, "auth");
  return new GoTrueAdminApi({
    url: target.url,
    headers: gatewayHeaders(key),
    fetch: target.fetch,
  });
}
