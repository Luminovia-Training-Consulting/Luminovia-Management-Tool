/**
 * Allow supported files by actual bytes, extension and declared MIME. Normalize display names and encode download headers.
 */
import { fileTypeFromBuffer } from "npm:file-type@22.3.0";

export const MAX_FILE_SIZE = 100 * 1024 * 1024;
const macroProjectName = new TextEncoder().encode("vbaproject.bin");

/** Preserve the case-insensitive VBA marker deny rule without turning an entire
 * allowed 100 MiB ZIP into two large Unicode strings. ASCII filenames can be
 * compared directly in the existing byte buffer with constant extra memory. */
// Search the byte buffer directly for the VBA project marker instead of decoding the entire allowed Office ZIP into large Unicode copies.
function containsMacroProject(bytes: Uint8Array): boolean {
  for (let at = 0; at <= bytes.length - macroProjectName.length; at++) {
    if (bytes[at] !== 0x76 && bytes[at] !== 0x56) continue;
    let matched = true;
    for (let part = 1; part < macroProjectName.length; part++) {
      const actual = bytes[at + part];
      const folded = actual >= 0x41 && actual <= 0x5a ? actual + 0x20 : actual;
      if (folded !== macroProjectName[part]) {
        matched = false;
        break;
      }
    }
    if (matched) return true;
  }
  return false;
}

// Strip path components/control characters and bound the normalized display name.
export function safeName(name: string) {
  const limit = 200;
  const base = name.normalize("NFC").split(/[\\/]/).pop()!.replace(
    /[\u0000-\u001f\u007f]/g,
    "",
  ).trim().toWellFormed();
  if (base.length <= limit) return base;
  const suffix = /\.[A-Za-z0-9]{1,8}$/.exec(base)?.[0] ?? "";
  return base.slice(0, limit - suffix.length).toWellFormed() + suffix;
}

// Compare magic bytes, extension and declared MIME; reject known VBA project markers.
export async function validateFile(
  bytes: Uint8Array,
  name: string,
  declared: string,
  archiveFormat: "scorm" | "h5p" | null = null,
): Promise<string> {
  if (bytes.length < 1 || bytes.length > MAX_FILE_SIZE) {
    throw new Error("file_size");
  }
  const { expectedMime } = await import("./format-legacy.ts");
  return verifyUploadBytes(bytes, expectedMime(name, declared, archiveFormat));
}

export async function verifyUploadBytes(
  bytes: Uint8Array,
  expected: string | null,
): Promise<string> {
  if (bytes.length < 1 || bytes.length > MAX_FILE_SIZE) {
    throw new Error("file_size");
  }
  if (!expected) throw new Error("unsupported_type");
  if (expected === "application/zip") {
    if (
      bytes.length < 4 ||
      new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(
          0,
          true,
        ) !== 0x04034b50
    ) {
      throw new Error("unsupported_type");
    }
    return expected;
  }
  let actual: string | undefined;
  try {
    actual = (await fileTypeFromBuffer(bytes))?.mime;
  } catch {
    /* Very short text buffers have no binary signature. */
  }
  if (!actual && expected === "text/plain") {
    // Bound temporary strings while preserving strict UTF-8 across chunks.
    const decoder = new TextDecoder("utf-8", { fatal: true });
    const chunkSize = 64 * 1024;
    for (let offset = 0; offset < bytes.length; offset += chunkSize) {
      const end = offset + chunkSize;
      const text = decoder.decode(bytes.subarray(offset, end), {
        stream: end < bytes.length,
      });
      if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/.test(text)) {
        throw new Error("unsupported_type");
      }
    }
    actual = "text/plain";
  }
  if (
    actual !== expected ||
    (expected.startsWith("application/vnd.openxmlformats-") &&
      containsMacroProject(bytes))
  ) throw new Error("unsupported_type");
  return actual;
}

// Encode the sanitized name as an RFC 5987 download parameter without raw unquoted header values.
export function downloadDisposition(name: string) {
  return `attachment; filename*=UTF-8''${
    encodeURIComponent(safeName(name)).replace(/['()*]/g, (char) =>
      `%${char.charCodeAt(0).toString(16).toUpperCase()}`)
  }`;
}
