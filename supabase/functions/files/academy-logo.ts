import { validateAvatar } from "./avatar.ts";
import { fileValidationReceipt } from "./file-validation-receipt.ts";

export const logoMaxBytes = 256 * 1024;

export async function verifyAcademyLogo(
  bytes: Uint8Array,
) {
  try {
    await validateAvatar(bytes, logoMaxBytes + 1);
  } catch {
    return 415;
  }
  return { version: fileValidationReceipt };
}
