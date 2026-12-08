/** Bind qualification evidence to the caller's exact current review grant. */
import {finishAuditedDownload} from './download-release.ts';
import {verifiedDownloadBytes} from './organisation-contract-download.ts';
import {MAX_FILE_SIZE} from './validation.ts';

interface Selection {
    id: string;
    user_id: string;
    document_id: string;
    version_id: string;
    sha256: string;
    name: string;
}

interface Version {
    id: string;
    document_id: string;
    object_path: string;
    status: string;
    mime_type: string;
    original_name: string;
    size_bytes: number;
    sha256: string | null
}

interface Document {
    owner_id: string;
    scope: string;
    kind: string;
    deleted_at: string | null
}

export interface QualificationDownloadDependencies {
    selection: (id: string) => Promise<Selection | null>;
    version: (id: string) => Promise<Version | null>;
    document: (id: string) => Promise<Document | null>;
    download: (path: string) => Promise<ReadableStream<Uint8Array> | null>;
    recordDownload: () => Promise<boolean>;
}

/** A revocable topic grant releases one immutable version, never a document's
 * later replacements or general personal-file access. The caller's exact
 * grant is checked after the bounded object fetch and after the audit receipt. */
export async function qualificationEvidenceBytes(id: string, deps: QualificationDownloadDependencies) {
    const selected = await deps.selection(id);
    if (!selected || selected.id !== id) throw new Error('access_denied');
    const [version, document] = await Promise.all([
        deps.version(selected.version_id),
        deps.document(selected.document_id),
    ]);
    if (!version || version.id !== selected.version_id || version.document_id !== selected.document_id || version.status !== 'clean' || version.sha256 !== selected.sha256 || version.original_name !== selected.name || !/^[a-f0-9]{64}$/.test(selected.sha256) || !Number.isSafeInteger(version.size_bytes) || version.size_bytes < 1 || version.size_bytes > MAX_FILE_SIZE) throw new Error('access_denied');
    if (!document || document.owner_id !== selected.user_id || document.scope !== 'personal' || document.kind !== 'certificate' || document.deleted_at) throw new Error('access_denied');
    const bytes = await verifiedDownloadBytes(await deps.download(version.object_path), version.size_bytes, selected.sha256);
    await finishAuditedDownload(async () => {
        const current = await deps.selection(id);
        return current !== null && current.id === id && current.user_id === selected.user_id &&
            current.version_id === version.id && current.document_id === version.document_id &&
            current.sha256 === selected.sha256 && current.name === selected.name;
    }, deps.recordDownload);
    return {bytes, mime_type: version.mime_type, original_name: version.original_name};
}
