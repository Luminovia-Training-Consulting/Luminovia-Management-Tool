import {withRequestLogging} from "../_shared/request-logging.ts";
/** Retired alias recovery endpoint. Continue recovery through native email Auth. */
Deno.serve(withRequestLogging("human-recovery", () => Response.json(
  { error: "email_recovery_required" },
  { status: 410, headers: { "Cache-Control": "no-store" } },
)));
