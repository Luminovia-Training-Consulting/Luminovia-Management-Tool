import { nativeService } from "../_shared/native.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";
import { createClient } from "npm:@supabase/supabase-js@2.119.0";
import { createCompanyIntegrationHandler } from "./handler.ts";

const service = createClient(
  Deno.env.get("SUPABASE_URL") ?? "",
  Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") ?? "",
  { auth: { persistSession: false, autoRefreshToken: false } },
);

const workerRpc = (name:string, args:Record<string,unknown>)=>
  nativeService("integration",name,args,()=>service.rpc(name,args));
Deno.serve(withRequestLogging("company-integration",
  createCompanyIntegrationHandler(
    async (input) => {
      const { data, error } = await workerRpc(
        "integration_course_index",
        input,
      );
      if (error) throw new Error("integration_unavailable");
      return data;
    },
    async (input) => {
      const { data, error } = await workerRpc(
        "integration_course_operation",
        input,
      );
      if (error) throw new Error("integration_unavailable");
      return data;
    },
  ),
));
