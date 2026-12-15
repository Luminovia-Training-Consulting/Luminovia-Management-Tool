import { nativeWorkerEnabled, workerRequest } from "../_shared/native.ts";

export const nativeProtocol = nativeWorkerEnabled("launch");

export class ProtocolUnavailable extends Error {}

export async function projectProtocol<T>(
  kind: "service_grant" | "deep_link_response" | "selection" | "registration" | "discovery" | "authorization" | "grant",
  input: unknown,
): Promise<T> {
  const result = await workerRequest<{ value: T }>(
    "launch",
    "project_lti_protocol",
    JSON.stringify({ kind, input }),
  );
  if (result.error) throw new ProtocolUnavailable();
  if (result.data === null) throw new Error("invalid_lti_projection");
  if (
    !Object.hasOwn(result.data, "value") ||
    (kind !== "selection" && result.data.value == null)
  ) throw new ProtocolUnavailable();
  return result.data.value;
}
