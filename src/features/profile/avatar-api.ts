/**
 * Version-bound avatar selection, authenticated byte reads and bounded image preparation. Check
 * encoded dimensions before browser decode; rerasterized PNG uploads still require server
 * structural validation. The file gateway does not scan images for malware.
 */
import { queryOptions } from "@tanstack/react-query";
import { profileRead, profileReadPolicy } from "./profile-read";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";

/** Reference the explicitly selected clean avatar version without general document sharing. */
interface AvatarSelection {
  version_id: string;
  updated_at: string;
}

/** Read the profile_avatar server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const avatarQuery = (actor: string, target: string) =>
  queryOptions({
    queryKey: ["avatar", actor, target],
    queryFn: ({ signal }) =>
      profileRead<AvatarSelection | null>("profile_avatar", target, signal),
    ...profileReadPolicy,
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

export {
  sourceImageSize,
  prepareAvatar,
} from "../../../frontend/shared/branding/avatar-image.ts";
