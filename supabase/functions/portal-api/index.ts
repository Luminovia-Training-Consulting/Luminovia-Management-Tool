import {
  cmsRequest,
  nativeEnabled,
  storageOnly,
  workerRequest,
} from "../_shared/native.ts";
import { withRequestLogging } from "../_shared/request-logging.ts";
import { createPortalHttpHandler } from "./handler.ts";

const nativeAccount = nativeEnabled("PORTAL_RUST_PLATFORM_WORKER");

const routing = storageOnly
  ? { resolveRoute: (await import("./native-route.ts")).nativeRoute }
  : await import("../_shared/portal-http-methods.ts").then((registry) => ({
    operations: registry.portalHttpMethods,
    putTargets: registry.portalHttpPutTargets,
    putVersions: registry.portalHttpPutVersions,
  }));

Deno.serve(withRequestLogging(
  "portal-api",
  createPortalHttpHandler({
    backend: Deno.env.get("SUPABASE_URL") ?? "",
    publicKey: Deno.env.get("SUPABASE_ANON_KEY") ?? "",
    serviceKey: nativeAccount
      ? ""
      : Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") ?? "",
    origins: (Deno.env.get("PORTAL_ALLOWED_ORIGINS") ?? "")
      .split(",").map((origin) => origin.trim()).filter(Boolean),
    nativeCaller: nativeEnabled("PORTAL_RUST_EDGE_USERS")
      ? cmsRequest
      : undefined,
    nativeAccount: nativeAccount
      ? async (body) => {
        const result = await workerRequest(
          "platform",
          "use_account_api_token",
          body,
        );
        if (result.error) return Response.json(result.error, { status: 503 });
        return Response.json(result.data);
      }
      : undefined,
    ...routing,
  }),
));
