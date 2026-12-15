import { storageOnly, workerRequest } from "../_shared/native.ts";

export class ImageValidationUnavailable extends Error {
  constructor() {
    super("image_validation_unavailable");
  }
}

export const MAX_AVATAR_SIZE = 1_000_000;
export const LEGACY_MAX_AVATAR_SIZE = 2 * 1024 * 1024;

function base64(bytes: Uint8Array): string {
  let binary = "";
  const stride = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += stride) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + stride));
  }
  return btoa(binary);
}

/** Use the native bounded PNG validator in storage-only mode. */
async function validatePng(
  bytes: Uint8Array,
  maxExclusive = MAX_AVATAR_SIZE,
): Promise<{ width: number; height: number; encoded?: string }> {
  if (!storageOnly) {
    const legacy = await import("./avatar.ts");
    return legacy.validateAvatar(bytes, maxExclusive);
  }
  if (
    !Number.isSafeInteger(maxExclusive) ||
    maxExclusive > LEGACY_MAX_AVATAR_SIZE + 1 ||
    bytes.length < 57 || bytes.length >= maxExclusive
  ) throw new Error("avatar_image_invalid");
  const encoded = base64(bytes);
  const result = await workerRequest<{ width: number; height: number }>(
    "files",
    "validate_avatar",
    JSON.stringify({ base64: encoded, max_exclusive: maxExclusive }),
  );
  if (result.error) throw new ImageValidationUnavailable();
  const dimensions = result.data;
  if (
    !dimensions ||
    !Number.isInteger(dimensions.width) || dimensions.width < 1 ||
    dimensions.width > 512 ||
    !Number.isInteger(dimensions.height) || dimensions.height < 1 ||
    dimensions.height > 512
  ) throw new Error("avatar_image_invalid");
  return { ...dimensions, encoded };
}

export async function validateAvatar(
  bytes: Uint8Array,
  maxExclusive = MAX_AVATAR_SIZE,
) {
  const { width, height } = await validatePng(bytes, maxExclusive);
  return { width, height };
}

/** Publish the same encoded bytes that were sent to the validator. */
export async function validatedIcon(
  bytes: Uint8Array,
  limit: number,
  edge: number,
) {
  const { width, height, encoded } = await validatePng(bytes, limit + 1);
  if (width !== edge || height !== edge) throw new Error("invalid_icon");
  return encoded ?? base64(bytes);
}
