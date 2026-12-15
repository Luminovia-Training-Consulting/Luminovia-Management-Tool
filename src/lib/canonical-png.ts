/**
 * Structural validation for canonical small PNG avatars. Check headers, CRCs, allowed chunks and bounded decompressed scanlines.
 */
export const MAX_AVATAR_SIZE = 1_000_000;
// Images accepted before the smaller upload limit remain readable.
export const LEGACY_MAX_AVATAR_SIZE = 2 * 1024 * 1024;
const MAX_AVATAR_EDGE = 512;
const signature = [137, 80, 78, 71, 13, 10, 26, 10];
const table = Uint32Array.from({ length: 256 }, (_, value) => {
  let crc = value;
  for (let bit = 0; bit < 8; bit++) {
    crc = crc & 1 ? 0xedb88320 ^ (crc >>> 1) : crc >>> 1;
  }
  return crc >>> 0;
});

// Compute the PNG chunk CRC over type and payload bytes to detect altered chunks.
export function crc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (const byte of bytes) crc = table[(crc ^ byte) & 255] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}

// Return a stable structural error without including bytes or private file contents.
function invalid(): never {
  throw new Error("avatar_image_invalid");
}

/** Canonical browser output only: small RGB/RGBA PNG, no textual/EXIF/profile
 * chunks, correct CRCs and bounded decoded scanlines. */
// Validate the bounded canonical PNG and decompressed row length; reject foreign metadata chunks.
export async function validateAvatar(
  bytes: Uint8Array,
  maxExclusive = MAX_AVATAR_SIZE,
): Promise<{ width: number; height: number }> {
  if (
    !Number.isSafeInteger(maxExclusive) ||
    maxExclusive > LEGACY_MAX_AVATAR_SIZE + 1 ||
    bytes.length >= maxExclusive ||
    bytes.length < 57
  ) invalid();
  if (!signature.every((value, i) => bytes[i] === value)) invalid();
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 8,
    width = 0,
    height = 0,
    channels = 0,
    ended = false;
  let seenData = false,
    dataEnded = false;
  // A PNG may contain many small IDAT chunks. Bound allocation by the
  // input size instead of creating a separate Blob part for each chunk.
  const compressed = new Uint8Array(bytes.length);
  let compressedSize = 0;
  while (at < bytes.length) {
    if (at + 12 > bytes.length) invalid();
    const size = view.getUint32(at),
      end = at + 12 + size;
    if (end > bytes.length) invalid();
    const type = view.getUint32(at + 4);
    const chunk = bytes.subarray(at + 8, at + 8 + size);
    if (
      crc32(bytes.subarray(at + 4, at + 8 + size)) !==
        view.getUint32(at + 8 + size)
    ) {
      invalid();
    }
    if (type === 0x49484452 /* IHDR */) {
      if (at !== 8 || size !== 13 || width) invalid();
      width = view.getUint32(at + 8);
      height = view.getUint32(at + 12);
      channels = chunk[9] === 6 ? 4 : chunk[9] === 2 ? 3 : 0;
      if (
        width < 1 ||
        height < 1 ||
        width > MAX_AVATAR_EDGE ||
        height > MAX_AVATAR_EDGE ||
        chunk[8] !== 8 ||
        !channels ||
        chunk[10] ||
        chunk[11] ||
        chunk[12]
      ) {
        invalid();
      }
    } else if (!width) invalid();
    else if (type === 0x49444154 /* IDAT */) {
      if (dataEnded) invalid();
      seenData = true;
      compressed.set(chunk, compressedSize);
      compressedSize += chunk.length;
    } else if (type === 0x49454e44 /* IEND */) {
      if (!seenData || size || end !== bytes.length) invalid();
      ended = true;
    } else {
      if (seenData) dataEnded = true;
      // Canvas encoders may include colour intent or pixel density. Neither
      // can carry an EXIF location, a textual comment or a compressed ICC blob.
      if (
        !(
          (type === 0x73524742 /* sRGB */ && size === 1 && chunk[0] <= 3) ||
          (type === 0x70485973 /* pHYs */ && size === 9 && chunk[8] <= 1)
        )
      ) {
        invalid();
      }
    }
    at = end;
  }
  if (!ended) invalid();
  const expected = (1 + width * channels) * height;
  const reader = new Blob([compressed.subarray(0, compressedSize)])
    .stream()
    .pipeThrough(new DecompressionStream("deflate"))
    .getReader();
  const stride = 1 + width * channels;
  let length = 0;
  try {
    while (true) {
      const next = await reader.read();
      if (next.done) break;
      if (length + next.value.length > expected) {
        invalid();
      }
      const firstFilter = (stride - (length % stride)) % stride;
      for (let i = firstFilter; i < next.value.length; i += stride) {
        if (next.value[i] > 4) invalid();
      }
      length += next.value.length;
    }
  } catch {
    await reader.cancel().catch(() => undefined);
    invalid();
  } finally {
    reader.releaseLock();
  }
  if (length !== expected) invalid();
  return { width, height };
}
