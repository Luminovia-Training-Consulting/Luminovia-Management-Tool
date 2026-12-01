import { validateAvatar } from "./avatar.ts";
import { fileValidationReceipt } from "./file-validation-receipt.ts";

export const logoMaxBytes = 256 * 1024;

export function academyLogoVersion(params: URLSearchParams) {
  return academyAssetVersion(params, "academy-logo");
}

export function academyAssetVersion(
  params: URLSearchParams,
  mode: "academy-logo" | "academy-pwa-icon",
) {
  const version = params.get("expected_version");
  if (
    params.size !== 2 || params.get("mode") !== mode ||
    version === null || !/^(0|[1-9]\d{0,9})$/.test(version)
  ) {
    return null;
  }
  const parsed = Number(version);
  return parsed <= 2_147_483_647 ? parsed : null;
}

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
