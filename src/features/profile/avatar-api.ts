/**
 * Version-bound avatar selection, authenticated byte reads and bounded image preparation. Check
 * encoded dimensions before browser decode; rerasterized PNG uploads still require server
 * structural validation. The file gateway does not scan images for malware.
 */
import { queryOptions } from "@tanstack/react-query";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";

/** Reference the explicitly selected clean avatar version without general document sharing. */
interface AvatarSelection {
  version_id: string;
  updated_at: string;
}

// A directory can mount dozens of avatars in one frame. Reserve server capacity
// for the page itself and discard queued work on navigation or session changes.
let activeSelections = 0;
const waitingSelections = new Set<() => void>();
async function selectionSlot(signal: AbortSignal) {
  signal.throwIfAborted();
  if (activeSelections < 2) {
    activeSelections++;
    return;
  }
  await new Promise<void>((resolve, reject) => {
    const cancel = () => {
      waitingSelections.delete(start);
      reject(signal.reason);
    };
    const start = () => {
      waitingSelections.delete(start);
      signal.removeEventListener("abort", cancel);
      resolve();
    };
    waitingSelections.add(start);
    signal.addEventListener("abort", cancel, { once: true });
  });
}

/** Read the profile_avatar server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const avatarQuery = (actor: string, target: string) =>
  queryOptions({
    queryKey: ["avatar", actor, target],
    queryFn: async ({ signal }) => {
      await selectionSlot(signal);
      try {
        signal.throwIfAborted();
        const result = await db()
          .rpc("profile_avatar", { p_user_id: target })
          .abortSignal(signal);
        if (result.error) throw result.error;
        return result.data as AvatarSelection | null;
      } finally {
        const next = waitingSelections.values().next();
        if (next.done) activeSelections--;
        else next.value();
      }
    },
    retry: false,
    staleTime: 30000,
    refetchInterval: 30000,
    gcTime: 0,
  });

/** Select an already clean own document version as avatar, or clear selection with null. */
export async function selectAvatar(versionId: string | null) {
  requireOnline();
  const result = await db().rpc("set_profile_avatar", {
    p_version_id: versionId,
  });
  if (result.error) throw result.error;
}

/** Read permitted PNG bytes through the authenticated gateway with AbortSignal and no HTTP cache. */
export async function readAvatar(
  target: string,
  versionId: string,
  signal: AbortSignal,
): Promise<Blob> {
  if (signal.aborted)
    throw new DOMException("The operation was aborted", "AbortError");
  requireOnline();
  const auth = await db().auth.getSession();
  if (signal.aborted)
    throw new DOMException("The operation was aborted", "AbortError");
  if (auth.error || !auth.data.session)
    throw new Error("authentication_required");
  const response = await fetch(
    `${import.meta.env.VITE_SUPABASE_URL}/functions/v1/files`,
    {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${auth.data.session.access_token}`,
        apikey: import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
      },
      body: JSON.stringify({
        action: "avatar",
        user_id: target,
        version_id: versionId,
      }),
      signal,
      cache: "no-store",
    },
  );
  if (signal.aborted)
    throw new DOMException("The operation was aborted", "AbortError");
  if (!response.ok || response.headers.get("Content-Type") !== "image/png")
    throw new Error("avatar_unavailable");
  if (response.headers.get("X-Avatar-Version") !== versionId)
    throw new Error("avatar_unavailable");
  const blob = await response.blob();
  if (signal.aborted)
    throw new DOMException("The operation was aborted", "AbortError");
  return blob;
}

/**
 * Read bounded encoded PNG/JPEG/WebP dimensions before browser decode. The later prepareAvatar
 * stage rasterizes new PNG bytes without copying source filenames or metadata.
 */
export function sourceImageSize(
  bytes: Uint8Array,
  mime: string,
): [number, number] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let width = 0,
    height = 0;
  if (
    mime === "image/png" &&
    bytes.length >= 24 &&
    [137, 80, 78, 71, 13, 10, 26, 10].every((v, i) => bytes[i] === v)
  ) {
    width = view.getUint32(16);
    height = view.getUint32(20);
  } else if (mime === "image/jpeg" && bytes[0] === 255 && bytes[1] === 216) {
    let at = 2;
    while (at + 4 <= bytes.length) {
      if (bytes[at] !== 255) break;
      while (bytes[at] === 255) at++;
      const marker = bytes[at++];
      if (marker === 217 || marker === 218) break;
      if (marker === 1 || (marker >= 208 && marker <= 215)) continue;
      if (at + 2 > bytes.length) break;
      const length = view.getUint16(at);
      if (length < 2 || at + length > bytes.length) break;
      if (
        [
          192, 193, 194, 195, 197, 198, 199, 201, 202, 203, 205, 206, 207,
        ].includes(marker) &&
        length >= 8
      ) {
        height = view.getUint16(at + 3);
        width = view.getUint16(at + 5);
        break;
      }
      at += length;
    }
  } else if (
    mime === "image/webp" &&
    bytes.length >= 25 &&
    new TextDecoder().decode(bytes.subarray(0, 4)) === "RIFF" &&
    new TextDecoder().decode(bytes.subarray(8, 12)) === "WEBP"
  ) {
    const type = new TextDecoder().decode(bytes.subarray(12, 16));
    if (type === "VP8X" && bytes.length >= 30 && !(bytes[20] & 2)) {
      width = 1 + bytes[24] + (bytes[25] << 8) + (bytes[26] << 16);
      height = 1 + bytes[27] + (bytes[28] << 8) + (bytes[29] << 16);
    } else if (
      type === "VP8 " &&
      bytes.length >= 30 &&
      bytes[23] === 157 &&
      bytes[24] === 1 &&
      bytes[25] === 42
    ) {
      width = view.getUint16(26, true) & 16383;
      height = view.getUint16(28, true) & 16383;
    } else if (type === "VP8L" && bytes[20] === 47) {
      const bits = view.getUint32(21, true);
      width = (bits & 16383) + 1;
      height = ((bits >>> 14) & 16383) + 1;
    }
  }
  if (
    !width ||
    !height ||
    width > 8192 ||
    height > 8192 ||
    width * height > 16000000
  )
    throw new Error("avatar_image_invalid");
  return [width, height];
}

/** Rasterize the checked image into a centred PNG of at most 480 pixels and close the ImageBitmap even on failure. */
export async function prepareAvatar(file: File): Promise<File> {
  if (file.size >= 1_000_000) throw new Error("avatar_file_too_large");
  if (
    file.size < 1 ||
    !["image/png", "image/jpeg", "image/webp"].includes(file.type)
  )
    throw new Error("avatar_image_invalid");
  sourceImageSize(new Uint8Array(await file.arrayBuffer()), file.type);
  // Check encoding/pixel budgets before allowing browser decode.
  // Independently recheck the decoded dimensions afterwards.
  const image = await createImageBitmap(file);
  try {
    if (
      image.width * image.height > 16000000 ||
      image.width > 8192 ||
      image.height > 8192
    )
      throw new Error("avatar_image_invalid");
    const side = Math.min(480, image.width, image.height);
    const sourceSide = Math.min(image.width, image.height);
    const canvas = document.createElement("canvas");
    canvas.width = side;
    canvas.height = side;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("avatar_image_invalid");
    context.drawImage(
      image,
      (image.width - sourceSide) / 2,
      (image.height - sourceSide) / 2,
      sourceSide,
      sourceSide,
      0,
      0,
      side,
      side,
    );
    const blob = await new Promise<Blob>((resolve, reject) =>
      canvas.toBlob(
        (result) =>
          result ? resolve(result) : reject(new Error("avatar_image_invalid")),
        "image/png",
      ),
    );
    if (blob.size >= 1_000_000) throw new Error("avatar_file_too_large");
    // New PNG bytes copy neither the original filename nor EXIF metadata.
    // The result remains a local draft until server-side PNG structure and integrity validation succeeds.
    return new File([blob], "avatar.png", { type: "image/png" });
  } finally {
    image.close();
  }
}
