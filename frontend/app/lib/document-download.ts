import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'

const documentMetadata = z.object({
  id: z.uuid(),
  owner_id: z.uuid(),
  current_version_id: z.uuid(),
  original_name: z.string(),
  status: z.literal('clean'),
  deleted_at: z.null(),
  room_id: z.uuid().nullable(),
  size_bytes: z
    .number()
    .int()
    .positive()
    .max(100 * 1024 * 1024),
})

export function cleanDocument(
  data: unknown,
  documentId: string,
  roomId?: string,
  expectedVersionId?: string,
  ownerId?: string,
) {
  const [file] = z.array(documentMetadata).length(1).parse(data)
  if (
    !file ||
    file.id !== documentId ||
    (roomId !== undefined && roomId !== file.room_id) ||
    (expectedVersionId !== undefined && expectedVersionId !== file.current_version_id) ||
    (ownerId !== undefined && ownerId !== file.owner_id)
  )
    throw new Error('DOCUMENT_MISMATCH')
  return file
}

export function downloadName(original: string) {
  const name = original
    .split(/[\\/]/)
    .at(-1)
    ?.replace(/[\p{Cc}\u202a-\u202e\u2066-\u2069<>:"|?*]/gu, '')
    .trim()
  if (!name || name.length > 160 || !/\.(pdf|png|jpe?g|webp|txt|docx|xlsx|pptx)$/i.test(name))
    return 'Dokument.bin'
  return name
}

type Options = {
  client: SupabaseClient
  session: Session
  config: { supabaseUrl: string; supabasePublishableKey: string }
  documentId: string
  roomId?: string
  ownerId?: string
  expectedVersionId?: string
  signal: AbortSignal
}

// Download bytes via the authenticated gateway, never a URL from a message.
export async function downloadDocument({
  client,
  session,
  config,
  documentId,
  roomId,
  expectedVersionId,
  ownerId,
  signal: caller,
}: Options) {
  const signal = AbortSignal.any([caller, AbortSignal.timeout(120_000)])
  const checkSession = async () => {
    signal.throwIfAborted()
    const { data, error } = await client.auth.getSession()
    signal.throwIfAborted()
    if (
      error ||
      data.session?.user.id !== session.user.id ||
      data.session?.access_token !== session.access_token
    )
      throw new Error('DOCUMENT_SESSION_CHANGED')
  }
  await checkSession()
  const { data, error } = await client
    .rpc('document_index', { p_lookup: 'documents', ids: [z.uuid().parse(documentId)] })
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  const file = cleanDocument(data, documentId, roomId, expectedVersionId, ownerId)
  const endpoint = new URL(config.supabaseUrl)
  if (
    endpoint.username ||
    endpoint.password ||
    endpoint.search ||
    endpoint.hash ||
    (endpoint.protocol !== 'https:' &&
      !(endpoint.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(endpoint.hostname)))
  )
    throw new Error('DOCUMENT_ENDPOINT')
  endpoint.pathname = endpoint.pathname.replace(/\/$/, '') + '/functions/v1/files'
  const response = await fetch(endpoint, {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal,
    headers: {
      Authorization: 'Bearer ' + session.access_token,
      apikey: config.supabasePublishableKey,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({ action: 'download', id: file.id, version_id: file.current_version_id }),
  })
  if (!response.ok || response.status !== 200 || !response.body) throw new Error('DOCUMENT_UNAVAILABLE')
  const reader = response.body.getReader()
  const parts: BlobPart[] = []
  let size = 0
  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    size += value.byteLength
    if (size > file.size_bytes) {
      await reader.cancel()
      throw new Error('DOCUMENT_SIZE')
    }
    parts.push(value)
  }
  if (size !== file.size_bytes) throw new Error('DOCUMENT_SIZE')
  await checkSession()
  const link = document.createElement('a')
  link.download = downloadName(file.original_name)
  link.href = URL.createObjectURL(new Blob(parts, { type: 'application/octet-stream' }))
  try {
    link.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000)
  }
}
