/** A prepared private download needs the same live grant after its receipt. */
export async function finishAuditedDownload(
  stillAuthorized: () => Promise<boolean>,
  recordDownload: () => Promise<boolean>,
) {
  if (!await stillAuthorized()) throw new Error("access_denied");
  if (!await recordDownload()) throw new Error("download_unavailable");
  if (!await stillAuthorized()) throw new Error("access_denied");
}
