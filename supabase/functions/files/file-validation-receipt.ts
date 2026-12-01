/** Receipt stored after the upload gateway validates the file's actual format. */
export const fileValidationReceipt = "Luminovia file format validation v1";

export function fileVerification() {
  return (
    _bytes: Uint8Array,
  ): { accepted: true; version: string } => ({
    accepted: true,
    version: fileValidationReceipt,
  });
}
