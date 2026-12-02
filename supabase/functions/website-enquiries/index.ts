/** Deploy the reviewed integration-only handler using private worker environment configuration. */
import {withRequestLogging} from "../_shared/request-logging.ts";
import {websiteEnquiryRuntime} from "./runtime.ts";

Deno.serve(withRequestLogging("website-enquiries", websiteEnquiryRuntime((name) => Deno.env.get(name))));
