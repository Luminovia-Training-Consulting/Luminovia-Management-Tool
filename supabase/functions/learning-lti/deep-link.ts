/** Signed Deep Linking tool responses stage course content for authenticated review. */
import { storageOnly } from "../_shared/native.ts";
import { boundedBytes, RequestBodyTooLarge } from "../_shared/bounded-body.ts";
import {
  bounded,
  ltiClaim,
  toolJwt,
  type ToolRegistration,
  uuid,
} from "./tool-jwt.ts";
import {
  nativeProtocol,
  projectProtocol,
  ProtocolUnavailable,
} from "./protocol.ts";

const legacySettings = storageOnly
  ? undefined
  : (await import("./deep-link-legacy.ts")).selectionSettings;
const decoder = new TextDecoder("utf-8", { fatal: true });
const dataClaim = "https://purl.imsglobal.org/spec/lti-dl/claim/";
export type LineItem = {
  label?: string;
  scoreMaximum: number;
  resourceId?: string;
  tag?: string;
  gradesReleased?: boolean;
};
export type Item = {
  title: string;
  url: string;
  custom: Record<string, string>;
  lineItem?: LineItem;
};

type Backend = {
  registration: (
    client: string,
    deployment: string | null,
  ) => Promise<ToolRegistration | null>;
  receive: (
    registration: ToolRegistration,
    data: string,
    item: Item | null,
  ) => Promise<{ id: string; origin: string } | null>;
};

export function createLtiDeepLink(
  base: string,
  issuer: string,
  origins: string[],
  backend: Backend,
) {
  const headers = {
    "Cache-Control": "no-store",
    "Referrer-Policy": "no-referrer",
    "X-Content-Type-Options": "nosniff",
  };
  return {
    settings(
      data: string,
      gradeServiceEnabled: boolean,
      projection?: Record<string, unknown>,
    ) {
      const policy = projection ?? legacySettings?.(gradeServiceEnabled);
      if (
        !policy || policy.accept_lineitem !== gradeServiceEnabled ||
        policy.auto_create !== false || policy.accept_multiple !== false ||
        !Array.isArray(policy.accept_types) || policy.accept_types.length !== 1 ||
        policy.accept_types[0] !== "ltiResourceLink" ||
        !Array.isArray(policy.accept_presentation_document_targets) ||
        policy.accept_presentation_document_targets.length !== 1 ||
        policy.accept_presentation_document_targets[0] !== "window"
      ) throw new ProtocolUnavailable();
      return {
        [dataClaim + "deep_linking_settings"]: {
          deep_link_return_url: base + "/deep-link-return",
          accept_types: policy.accept_types,
          accept_presentation_document_targets: policy.accept_presentation_document_targets,
          accept_multiple: policy.accept_multiple,
          accept_lineitem: policy.accept_lineitem,
          auto_create: policy.auto_create,
          data,
        },
      };
    },
    async receive(request: Request) {
      const invalid = (status: number) =>
        Response.json({ error: "lti_deep_link" }, { status, headers });
      if (
        request.headers.get("content-type")?.split(";", 1)[0].trim()
          .toLowerCase() !== "application/x-www-form-urlencoded"
      ) {
        return invalid(400);
      }
      try {
        const form = new URLSearchParams(
          decoder.decode(await boundedBytes(request, 16_384)),
        );
        const credential = form.get("JWT");
        if (form.getAll("JWT").length !== 1 || !bounded(credential, 12_288)) {
          return invalid(400);
        }
        const verified = await toolJwt(
          credential,
          issuer,
          backend.registration,
        );
        if (!verified) return invalid(403);
        const { claims, registration } = verified;
        const fields = {
          registration: registration.id,
          deployment: claims[ltiClaim + "deployment_id"],
          message: claims[ltiClaim + "message_type"],
          version: claims[ltiClaim + "version"],
          data: claims[dataClaim + "data"],
          items: claims[dataClaim + "content_items"],
        };
        const selection = nativeProtocol
          ? await projectProtocol<
            { authorized: false } | { authorized: true; data: string; item: Item | null }
          >("deep_link_response", fields)
          : (await import("./deep-link-legacy.ts")).responseSelection(fields);
        if (selection.authorized !== true) return invalid(403);
        const received = await backend.receive(registration, selection.data, selection.item);
        if (
          !received || !uuid.test(received.id) ||
          !origins.includes(received.origin)
        ) {
          return invalid(403);
        }
        const origin = new URL(received.origin);
        if (origin.protocol !== "https:" || origin.origin !== received.origin) {
          return invalid(403);
        }
        const location = new URL("/lti/selection", origin);
        location.hash = received.id;
        return new Response(null, {
          status: 303,
          headers: { ...headers, Location: location.href },
        });
      } catch (error) {
        if (error instanceof ProtocolUnavailable) return invalid(503);
        return invalid(error instanceof RequestBodyTooLarge ? 413 : 400);
      }
    },
  };
}
