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
    if (
      (mode === undefined || mode === "off") && hostname === undefined &&
      port === undefined
    ) {
      return { clean: true, version: fileValidationReceipt };
    }
    // Restrict the address to a private DNS service alias configured on the
    // scanner network. URLs, paths and upload-supplied hosts are not supported.
    const scannerPort = port === undefined ? 3310 : Number(port);
    if (
      mode !== "required" ||
      !hostname || !/^[A-Za-z0-9][A-Za-z0-9-]{0,62}$/.test(hostname) ||
      (port !== undefined && !/^[1-9][0-9]{0,4}$/.test(port)) ||
      scannerPort > 65535
    ) throw new Error("scanner_configuration");
    return await scan(bytes, hostname, scannerPort);
  };
}
