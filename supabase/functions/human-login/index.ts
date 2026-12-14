import { serviceRpc } from "../_shared/service-rpc.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";
import { createClient } from "npm:@supabase/supabase-js@2.119.0";
import { createHumanLoginHandler } from "./handler.ts";
import { nativeWorkerEnabled, workerRequest } from "../_shared/native.ts";

const url = Deno.env.get("SUPABASE_URL") ?? "";
const anon = Deno.env.get("SUPABASE_ANON_KEY") ?? "";
const workerRpc = serviceRpc("entry");
if (!workerRpc) throw new Error("service unavailable");
const nativeEntry = nativeWorkerEnabled("entry");
const allowedOrigins = (Deno.env.get("PORTAL_ALLOWED_ORIGINS") ?? "")
  .split(",").map((item) => item.trim()).filter(Boolean);

Deno.serve(withRequestLogging("human-login", createHumanLoginHandler({
  ...(nativeEntry ? {
    reserveHuman: async (identifier: string, passwordLength: number) => {
      const result = await workerRequest<{ status: "ok"; identifier: string } | { status: "rate_limited" } | { status: "invalid_credentials" }>(
        "entry", "reserve_human_login", JSON.stringify({ identifier, password_length: passwordLength }),
      );
      if (result.error || !result.data) throw new Error("rate_unavailable");
      return result.data;
    },
  } : {}),
  reserve: async (hash) => {
    const result = await workerRpc("reserve_login_attempt", { p_identifier_hash: hash });
    if (result.error) throw new Error("rate_unavailable");
    return result.data === true;
  },
  signIn: async (email, password) => {
    const client = createClient(url, anon, {
      auth: { persistSession: false, autoRefreshToken: false },
    });
    const result = await client.auth.signInWithPassword({ email, password });
    if (result.error?.status === 429) return "rate_limited";
    if (result.error && (!result.error.status || result.error.status >= 500))
      throw new Error("auth_unavailable");
    const session = result.data.session;
    return result.error || !session ? null : {
      access_token: session.access_token,
      refresh_token: session.refresh_token,
      expires_in: session.expires_in,
      user_id: session.user.id,
    };
  },
  active: async (userId) => {
    const result = await workerRpc("human_login_profile_active", { p_user_id: userId });
    if (result.error) throw new Error("profile_check_unavailable");
    return result.data === true;
  },
}, allowedOrigins)));
