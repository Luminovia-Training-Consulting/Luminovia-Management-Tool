import { serviceRpc } from "../_shared/service-rpc.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";
import { createCompanyIntegrationHandler } from "./handler.ts";

const workerRpc = serviceRpc("integration");
if (!workerRpc) throw new Error("service unavailable");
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
