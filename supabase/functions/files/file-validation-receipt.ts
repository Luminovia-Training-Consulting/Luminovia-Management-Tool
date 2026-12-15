import { storageOnly, workerRequest } from "../_shared/native.ts";
/** Select the upload verification policy from server-owned settings only. */
import { scanWithClamAv } from "./clamav.ts";

export const fileValidationReceipt = "Luminovia file format validation v1";

/** The format-only default is allowed only without a configured scanner. */
export function fileVerification(
  { mode, hostname, port }: {
    mode?: string;
    hostname?: string;
    port?: string;
  } = {},
  scan = scanWithClamAv,
) {
  return async (bytes: Uint8Array) => {
    if (!storageOnly) {
      const { legacyVerification } = await import("./scanner-legacy.ts");
      return await legacyVerification(
        { mode, hostname, port },
        scan,
        fileValidationReceipt,
      )(bytes);
    }
    const result = await workerRequest<{ format?: string; port?: number }>(
      "files",
      "scanner_policy",
      JSON.stringify({ mode, hostname, port }),
    );
    if (result.error || !result.data) throw new Error("scanner_configuration");
    // Never use a host supplied by a response or treat a configured scanner
    // as optional when the worker is unavailable.
    if (
      result.data.format === fileValidationReceipt && hostname === undefined &&
      port === undefined && (mode === undefined || mode === "off")
    ) {
      return { clean: true, version: fileValidationReceipt };
    }
    const target = result.data.port;
    if (
      mode !== "required" || !hostname || !target ||
      !Number.isInteger(target) ||
      target !== Number(port ?? 3310)
    ) throw new Error("scanner_configuration");
    return await scan(bytes, hostname, target);
  };
}
