import { serviceRpc } from "../_shared/service-rpc.ts";
/** Private environment/service adapter; no server key is returned by the HTTP handler. */
import {createWebsiteEnquiryHandler} from "./handler.ts";

/** Environment adapter shared by the deployed worker and isolated HTTP tests. */
export function websiteEnquiryRuntime(
    env: (name: string) => string | undefined,
) {
    const workerRpc = serviceRpc("entry", env);
    return createWebsiteEnquiryHandler(
        {
            enabled: env("PORTAL_WEBSITE_ENQUIRIES_ENABLED") === "true",
            integrationToken: env("PORTAL_WEBSITE_INTEGRATION_TOKEN") ?? "",
            websiteOrigin: env("PORTAL_WEBSITE_ORIGIN") ?? "",
            privacyNoticeVersion: env("PORTAL_WEBSITE_PRIVACY_NOTICE_VERSION") ?? "",
        },
        {
            receive: async (sender, submission, payload) => {
                if (!workerRpc) return {data: null, error: {code: "unavailable"}};
                const args={
                    p_sender_hash: sender,
                    p_submission_id: submission,
                    p_payload: payload,
                };
                const result = await workerRpc("receive_website_enquiry", args);
                if(result.error?.code==="40001")return {data:null,error:{code:"40001",message:"Website enquiry retry conflict"}};
                return result;
            },
        },
    );
}
