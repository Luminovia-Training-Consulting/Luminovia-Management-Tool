import { ImageValidationUnavailable, validateAvatar } from "./avatar-validation.ts";
import { fileValidationReceipt } from "./file-validation-receipt.ts";

export const logoMaxBytes = 256 * 1024;

export async function verifyAcademyLogo(
  bytes: Uint8Array,
) {
  try {
    await validateAvatar(bytes, logoMaxBytes + 1);
  } catch (error) {
    if (error instanceof ImageValidationUnavailable) throw error;
    return 415;
  }
  return { version: fileValidationReceipt };
}
