const maxSignatureAgeMs = 14 * 24 * 60 * 60 * 1000;
const signatureDate =
  /^[A-Z][a-z]{2} [A-Z][a-z]{2} [ 0-9][0-9] [0-9]{2}:[0-9]{2}:[0-9]{2} [0-9]{4}$/;

/** Validate a ClamAV version receipt in mixed Edge mode. */
export function verifiedVersion(value: string): string {
  const [engine, revision, date, extra] = value.split("/");
  if (
    !/^ClamAV [0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9.-]+)?$/.test(engine) ||
    !/^[1-9][0-9]*$/.test(revision ?? "") || !signatureDate.test(date ?? "") ||
    extra !== undefined
  ) throw new Error("scanner_version");
  const age = Date.now() - Date.parse(date + " UTC");
  if (!Number.isFinite(age) || age > maxSignatureAgeMs || age < -86400000) {
    throw new Error("scanner_definitions_stale");
  }
  return value;
}

/** The format-only default is allowed only without a configured scanner. */
export function legacyVerification(
  { mode, hostname, port }: {
    mode?: string;
    hostname?: string;
    port?: string;
  },
  scan: typeof import("./clamav.ts").scanWithClamAv,
  fileValidationReceipt: string,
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
