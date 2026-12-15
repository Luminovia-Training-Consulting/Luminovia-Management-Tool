/**
 * Narrow avatar-read path through the currently visible selection. Return one exact clean version without granting broad access to personal documents or Storage URLs.
 */
import {LEGACY_MAX_AVATAR_SIZE, validateAvatar} from "./avatar-validation.ts";

// Exact server-read version; recheck status and document binding before returning bytes.
interface AvatarVersion {
    id: string;
    document_id: string;
    object_path: string;
    status: string;
    mime_type: string;
    size_bytes: number;
}

// Minimal owner/kind contract for the special avatar path.
interface AvatarDocument {
    owner_id: string;
    scope: string;
    kind: string;
    deleted_at: string | null;
}

// Injected boundary between current user visibility and server-side reads of selected object bytes.
interface AvatarDependencies {
    selection: (target: string) => Promise<{ version_id: string } | null>;
    version: (id: string) => Promise<AvatarVersion | null>;
    document: (id: string) => Promise<AvatarDocument | null>;
    download: (path: string) => Promise<Uint8Array | null>;
}

interface SelectedAvatar {
    bytes: Uint8Array;
    versionId: string;
}

/** No Storage URL or general personal-document grant is returned. The caller
 * adapter uses the user's SQL projection for selection/visibility, and a
 * server-only client solely for reading the selected exact clean object. */
// Validate the visible selection and exact clean PNG version, read bytes, then recheck the same selection immediately before returning them.
export async function selectedAvatarBytes(
    target: string,
    dependencies: AvatarDependencies,
    expectedVersion?: string,
): Promise<SelectedAvatar> {
    const selected = await dependencies.selection(target);
    if (!selected) throw new Error("avatar_unavailable");
    if (expectedVersion && selected.version_id !== expectedVersion) throw new Error("avatar_changed");
    const version = await dependencies.version(selected.version_id);
    if (
        !version ||
        version.id !== selected.version_id ||
        version.status !== "clean" ||
        version.mime_type !== "image/png" ||
        version.size_bytes > LEGACY_MAX_AVATAR_SIZE
    )
        throw new Error("avatar_unavailable");
    const document = await dependencies.document(version.document_id);
    if (
        !document ||
        document.owner_id !== target ||
        document.scope !== "personal" ||
        document.kind !== "avatar" ||
        document.deleted_at
    )
        throw new Error("access_denied");
    const beforeDownload = await dependencies.selection(target);
    if (beforeDownload?.version_id !== version.id) throw new Error("avatar_changed");
    const bytes = await dependencies.download(version.object_path);
    if (!bytes) throw new Error("avatar_unavailable");
    await validateAvatar(bytes, LEGACY_MAX_AVATAR_SIZE + 1);
    // Membership, suspension and selection may change during the Storage read.
    // The same target must still expose this exact version before any byte leaves.
    const current = await dependencies.selection(target);
    if (current?.version_id !== version.id) throw new Error("access_denied");
    return {bytes, versionId: version.id};
}