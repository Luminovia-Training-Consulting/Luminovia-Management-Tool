import type { RequestContext } from './scoped-rpc'
import { downloadName, readDocument } from './document-download'
import { assertCurrent } from './portal-setup'
import type { LibraryFile } from './files'
export async function fileArchive(
  ctx: RequestContext,
  config: { supabaseUrl: string; supabasePublishableKey: string },
  rows: LibraryFile[],
  progress: (n: number) => void,
) {
  if (!rows.length || rows.some((item) => item.status !== 'clean' || !item.current_version_id))
    throw new Error('unavailable')
  const { signal } = ctx
  signal.throwIfAborted()
  const { BlobReader, BlobWriter, ZipWriter } = await import('@zip.js/zip.js/lib/zip-core-custom.js')
  const writer = new ZipWriter(new BlobWriter('application/zip'), { useWebWorkers: false, level: 0 })
  for (const [index, item] of rows.entries()) {
    signal.throwIfAborted()
    const data = await readDocument({
      ...ctx,
      config,
      documentId: item.id,
      ownerId: item.owner_id,
      roomId: item.room_id ?? undefined,
      expectedVersionId: item.current_version_id!,
    })
    signal.throwIfAborted()
    // A numeric prefix keeps names flat, unique and safe on Windows, even for reserved device names.
    await writer.add(
      String(index + 1).padStart(4, '0') + '-' + downloadName(item.original_name),
      new BlobReader(data),
      { signal },
    )
    progress(index + 1)
  }
  const archive = await writer.close()
  await assertCurrent(ctx.client, ctx.session)
  signal.throwIfAborted()
  return archive
}
