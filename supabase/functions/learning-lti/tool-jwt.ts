import { nativeWorkerEnabled, workerRequest } from "../_shared/native.ts";

export type ToolRegistration = {
  id: string;
  version: number;
  key: JsonWebKey & { kid: string };
};
export const ltiClaim = "https://purl.imsglobal.org/spec/lti/claim/";
export const uuidPattern = "[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}";
export const uuid = new RegExp(`^${uuidPattern}$`, "i");
export const bounded = (value: unknown, limit: number): value is string =>
  typeof value === "string" && value.length >= 1 && value.length <= limit &&
  !/[\u0000-\u001f\u007f]/.test(value);

type Verified = {
  registration: ToolRegistration;
  claims: Record<string, unknown>;
  expiresAt: string;
};

const nativeVerification = nativeWorkerEnabled("launch");

export async function toolJwt(
  credential: string,
  audience: string,
  registrationFor: (
    client: string,
    deployment: string | null,
  ) => Promise<ToolRegistration | null>,
) {
  if (!nativeVerification) {
    const legacy = await import("./tool-jwt-legacy.ts");
    return legacy.toolJwt(credential, audience, registrationFor);
  }

  // The authenticated local worker verifies the exact signed bytes against
  // the current deployment key in the same round trip as registration lookup.
  const result = await workerRequest<Verified>("launch", "lti_service_registration",
    JSON.stringify({ p_assertion: credential, p_audience: audience }));
  const verified = result.data;
  if (result.error || !verified || !verified.registration ||
    !uuid.test(verified.registration.id) ||
    !Number.isSafeInteger(verified.registration.version) ||
    !verified.claims || typeof verified.claims !== "object" ||
    typeof verified.expiresAt !== "string" ||
    !Number.isFinite(Date.parse(verified.expiresAt))) return null;
  return verified;
}
