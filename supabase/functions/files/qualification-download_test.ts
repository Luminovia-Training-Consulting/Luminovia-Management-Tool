import {type QualificationDownloadDependencies, qualificationEvidenceBytes} from './qualification-download.ts';

function assert(value: unknown, message = 'assertion failed'): asserts value {
    if (!value) throw new Error(message);
}

async function rejects(run: Promise<unknown>) {
    try {
        await run;
    } catch (error) {
        assert(error instanceof Error && error.message === 'access_denied');
        return;
    }
    throw new Error('Expected access denial');
}

async function fixture() {
    const bytes = new TextEncoder().encode('Fictional certificate V1 only.');
    const sha256 = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))).map(n => n.toString(16).padStart(2, '0')).join('');
    const selected = {id: 'grant', user_id: 'teacher', document_id: 'doc', version_id: 'v1', sha256, name: 'Original.txt'};
    const version = {id: 'v1', document_id: 'doc', object_path: 'owned/doc/v1', status: 'clean', mime_type: 'text/plain', original_name: 'Original.txt', size_bytes: bytes.length, sha256};
    const document = {owner_id: 'teacher', scope: 'personal', kind: 'certificate', deleted_at: null as string | null};
    let downloads = 0;
    const deps: QualificationDownloadDependencies = {
        selection: () => Promise.resolve({...selected}), version: () => Promise.resolve({...version}), document: () => Promise.resolve({...document}), recordDownload: () => Promise.resolve(true), download: () => {
            downloads++;
            return Promise.resolve(new Blob([bytes]).stream());
        }
    };
    return {deps, selected, version, document, bytes, downloads: () => downloads};
}

Deno.test('qualification grant downloads exact immutable V1 bytes, independent of document replacement', async () => {
    const f = await fixture();
    const result = await qualificationEvidenceBytes('grant', f.deps);
    assert(result.original_name === 'Original.txt');
    assert(new TextDecoder().decode(result.bytes) === new TextDecoder().decode(f.bytes));
    assert(f.downloads() === 1);
});
Deno.test('qualification metadata is checked in parallel before the private object is fetched', async () => {
    const f = await fixture();
    let releaseVersion!: (value: typeof f.version) => void;
    let releaseDocument!: (value: typeof f.document) => void;
    let versionStarted!: () => void;
    const started = new Promise<void>(resolve => versionStarted = resolve);
    let documentStarted = false;
    f.deps.version = () => {
        versionStarted();
        return new Promise(resolve => releaseVersion = resolve);
    };
    f.deps.document = () => {
        documentStarted = true;
        return new Promise(resolve => releaseDocument = resolve);
    };

    const pending = qualificationEvidenceBytes('grant', f.deps);
    await started;
    assert(documentStarted, 'document metadata was not requested alongside version metadata');
    assert(f.downloads() === 0, 'private bytes were fetched before metadata checks finished');
    releaseVersion({...f.version});
    await Promise.resolve();
    assert(f.downloads() === 0, 'private bytes were fetched before document metadata finished');
    releaseDocument({...f.document});
    const result = await pending;
    assert(new TextDecoder().decode(result.bytes) === new TextDecoder().decode(f.bytes));
    assert(f.downloads() === 1);
});
Deno.test('ungranted, forged or another owner/version never fetches storage', async () => {
    for (const change of ['missing', 'id', 'owner', 'version', 'document', 'kind', 'scope', 'archive', 'rejected', 'hash', 'size']) {
        const f = await fixture();
        switch (change) {
            case 'missing':
                f.deps.selection = () => Promise.resolve(null);
                break;
            case 'id':
                f.selected.id = 'other';
                break;
            case 'owner':
                f.document.owner_id = 'peer';
                break;
            case 'version':
                f.version.id = 'v2';
                break;
            case 'document':
                f.version.document_id = 'other';
                break;
            case 'kind':
                f.document.kind = 'cv';
                break;
            case 'scope':
                f.document.scope = 'room';
                break;
            case 'archive':
                f.document.deleted_at = new Date().toISOString();
                break;
            case 'rejected':
                f.version.status = 'rejected';
                break;
            case 'hash':
                f.version.sha256 = 'wrong';
                break;
            case 'size':
                f.version.size_bytes = 104857601;
                break;
        }
        await rejects(qualificationEvidenceBytes('grant', f.deps));
        assert(f.downloads() === 0, change + ' fetched private bytes');
    }
});
Deno.test('storage content mismatch and missing bytes fail closed', async () => {
    for (const failure of ['missing', 'short', 'wrong-digest'] as const) {
        const f = await fixture();
        const bytes = new Uint8Array(failure === 'short' ? 3 : f.bytes.length);
        f.deps.download = () => Promise.resolve(failure === 'missing' ? null : new Blob([bytes]).stream());
        await rejects(qualificationEvidenceBytes('grant', f.deps));
    }
});
Deno.test('qualification read cancels Storage immediately above the selected certificate size', async () => {
    const f = await fixture();
    let cancelled = false;
    const stream = new ReadableStream<Uint8Array>({
        start(controller) {
            controller.enqueue(f.bytes);
            controller.enqueue(new Uint8Array([0]));
        },
        cancel() {
            cancelled = true;
        },
    });
    f.deps.download = () => Promise.resolve(stream);
    await rejects(qualificationEvidenceBytes('grant', f.deps));
    assert(cancelled && !stream.locked, 'overlong certificate did not release its Storage stream');
});
Deno.test('withdrawal, suspension, roles and replacement during object fetch are rechecked before release', async () => {
    for (const action of ['withdraw', 'version', 'owner', 'hash']) {
        const f = await fixture();
        f.deps.download = () => {
            if (action === 'withdraw') f.deps.selection = () => Promise.resolve(null);
            if (action === 'version') f.selected.version_id = 'v2';
            if (action === 'owner') f.selected.user_id = 'peer';
            if (action === 'hash') f.selected.sha256 = 'c'.repeat(64);
            return Promise.resolve(new Blob([f.bytes]).stream());
        };
        await rejects(qualificationEvidenceBytes('grant', f.deps));
    }
});

Deno.test('qualification evidence is withheld if its current binding changes during the audit receipt', async () => {
    for (const change of ['withdraw', 'name'] as const) {
        const f = await fixture();
        let receipts = 0;
        f.deps.recordDownload = () => {
            receipts++;
            if (change === 'withdraw') f.deps.selection = () => Promise.resolve(null);
            else f.selected.name = 'Changed.txt';
            return Promise.resolve(true);
        };
        await rejects(qualificationEvidenceBytes('grant', f.deps));
        assert(receipts === 1 && f.downloads() === 1);
    }
});
