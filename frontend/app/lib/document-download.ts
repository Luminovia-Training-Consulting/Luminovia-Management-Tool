import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { isTransientReadError, withReadRetry } from './read-retry'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'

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

export function documentEndpoint(url: string) {
  const endpoint = new URL(url)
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
  return endpoint
}

type Transfer = {
  client: SupabaseClient
  session: Session
  config: { supabaseUrl: string; supabasePublishableKey: string }
  signal: AbortSignal
}
type Options = Transfer & {
  documentId: string
  roomId?: string
  ownerId?: string
  expectedVersionId?: string
}
type EvidenceOptions = Transfer & { evidenceId: string; sha256: string; name: string }
type ResourceOptions = Transfer & { resourceId: string; sha256: string; name: string }
type ContractOptions = Transfer & { name: string } & (
    | { organisationId: string; documentId: string }
    | { userId: string; versionId: string; sha256: string }
    | { contractId: string; versionId: string; sha256: string }
  )
export async function downloadCourseResource(options: ResourceOptions) {
  return receive(options)
}
export async function readCourseResource(options: ResourceOptions): Promise<Blob> {
  return (await verifiedDocument(options)).blob
}
export async function downloadContract(options: ContractOptions) {
  return receive(options)
}
type ReceiptOptions = Transfer & { expenseId: string; versionId: string; name: string }
export async function downloadExpenseReceipt(options: ReceiptOptions) {
  return receive(options)
}
type IntakeOptions = Transfer & { documentId: string; versionId: string; name: string }
type VersionOptions = IntakeOptions & { sha256: string }
// Intake rows carry a pinned document and version but no digest. The files
// gateway validates access to the exact pair, without a general index lookup.
export async function downloadIntakePdf(options: IntakeOptions) {
  if (!options.name.toLowerCase().endsWith('.pdf')) throw new Error('DOCUMENT_MISMATCH')
  return receive(options)
}
// Ticket access authorizes only the linked pair, not the general file index.
export async function downloadTicketAttachment(options: IntakeOptions) {
  return receive(options)
}
export async function downloadVersion(options: VersionOptions) {
  return receive(options)
}

// Download bytes via the authenticated gateway, never a URL from a message.
export async function downloadDocument(options: Options) {
  return receive(options)
}
export async function readDocument(options: Options): Promise<Blob> {
  return (await verifiedDocument(options)).blob
}
// A qualification grants only its bound version, even if a newer document exists.
export async function downloadQualification(options: EvidenceOptions) {
  return receive(options)
}
const courseDocument = z.union([
  z.strictObject({
    kind: z.enum(['exam', 'completion', 'attendance_evidence', 'wiki_resource']),
    id: z.uuid(),
  }),
  z.strictObject({
    kind: z.enum(['attendance', 'attendance_session']),
    id: z.uuid(),
    format: z.enum(['csv', 'pdf']),
  }),
  z.strictObject({ kind: z.literal('teaching_outline'), id: z.uuid(), version_id: z.uuid() }),
  z.strictObject({ kind: z.literal('participant_submission'), id: z.uuid(), version_id: z.uuid() }),
  z.strictObject({
    kind: z.literal('assignment_confirmation'),
    id: z.uuid(),
    locale: z.enum(['de', 'en']).optional(),
  }),
])
type CourseDocumentOptions = Transfer & { name: string; courseDocument: z.infer<typeof courseDocument> }
export async function downloadCourseDocument(options: CourseDocumentOptions) {
  return receive(options)
}
type CourseArchiveOptions = Transfer & {
  archiveFormat: 'scorm' | 'h5p'
  runId: string
  versionId: string
  name: string
  sha256?: string
}
export async function readCourseArchive(options: CourseArchiveOptions): Promise<Blob> {
  return (await verifiedDocument(options)).blob
}
export async function downloadCourseArchive(options: CourseArchiveOptions) {
  return receive(options)
}
type DownloadOptions =
  | Options
  | EvidenceOptions
  | ResourceOptions
  | ContractOptions
  | VersionOptions
  | ReceiptOptions
  | IntakeOptions
  | CourseDocumentOptions
  | CourseArchiveOptions
async function verifiedDocument(options: DownloadOptions) {
  const { client, session, config, signal: caller } = options
  const signal = abortSignalAny([caller, abortSignalTimeout(120_000)])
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
  let name: string
  let expectedSize: number | undefined
  let body: Record<string, string | undefined>
  if ('sha256' in options && options.sha256 !== undefined)
    z.string()
      .regex(/^[0-9a-f]{64}$/)
      .parse(options.sha256)
  if ('archiveFormat' in options) {
    name = options.name
    body = {
      action: options.archiveFormat === 'h5p' ? 'course_h5p_download' : 'course_scorm_download',
      run_id: z.uuid().parse(options.runId),
      version_id: z.uuid().parse(options.versionId),
    }
  } else if ('courseDocument' in options) {
    name = options.name
    body = courseDocument.parse(options.courseDocument)
  } else if ('resourceId' in options) {
    name = options.name
    body = { kind: 'resource', id: z.uuid().parse(options.resourceId) }
  } else if ('organisationId' in options) {
    name = options.name
    body = {
      action: 'organisation_contract_download',
      organisation_id: z.uuid().parse(options.organisationId),
      id: z.uuid().parse(options.documentId),
    }
  } else if ('userId' in options) {
    name = options.name
    body = {
      action: 'contract_review_download',
      user_id: z.uuid().parse(options.userId),
      version_id: z.uuid().parse(options.versionId),
    }
  } else if ('expenseId' in options) {
    name = options.name
    body = {
      action: 'expense_receipt_download',
      expense_id: z.uuid().parse(options.expenseId),
      version_id: z.uuid().parse(options.versionId),
    }
  } else if ('versionId' in options) {
    name = options.name
    body = {
      action: 'download',
      id: z.uuid().parse('contractId' in options ? options.contractId : options.documentId),
      version_id: z.uuid().parse(options.versionId),
    }
  } else if ('evidenceId' in options) {
    name = options.name
    body = { action: 'qualification_evidence_download', evidence_id: z.uuid().parse(options.evidenceId) }
  } else {
    const { documentId, roomId, expectedVersionId, ownerId } = options
    const data = await withReadRetry(
      async () => {
        const { data, error, status } = await client
          .rpc('document_index', { p_lookup: 'documents', ids: [z.uuid().parse(documentId)] })
          .setHeader('Authorization', 'Bearer ' + session.access_token)
          .abortSignal(signal)
        signal.throwIfAborted()
        if (error) {
          throw typeof error === 'object' && error !== null && status !== undefined
            ? Object.assign(error, { status })
            : error
        }
        return data
      },
      { signal },
    )
    const file = cleanDocument(data, documentId, roomId, expectedVersionId, ownerId)
    name = file.original_name
    expectedSize = file.size_bytes
    body = { action: 'download', id: file.id, version_id: file.current_version_id }
  }
  const endpoint = documentEndpoint(config.supabaseUrl)
  if ('archiveFormat' in options) {
    endpoint.searchParams.set('mode', `${options.archiveFormat}-download`)
  } else if ('resourceId' in options || 'courseDocument' in options)
    endpoint.pathname = endpoint.pathname.replace(/\/files$/, '/course-documents')
  const response = await withReadRetry(
    async () => {
      const res = await fetch(endpoint, {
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
        body: JSON.stringify(body),
      })
      if (!res.ok && isTransientReadError({ status: res.status }, res.status)) {
        throw Object.assign(new Error('DOCUMENT_UNAVAILABLE'), { status: res.status })
      }
      return res
    },
    { signal },
  )
  if (!response.ok || response.status !== 200 || !response.body) throw new Error('DOCUMENT_UNAVAILABLE')
  const reader = response.body.getReader()
  const parts: BlobPart[] = []
  let size = 0
  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    size += value.byteLength
    if (size > (expectedSize ?? 100 * 1024 * 1024)) {
      await reader.cancel()
      throw new Error('DOCUMENT_SIZE')
    }
    parts.push(value)
  }
  if (!size || (expectedSize !== undefined && size !== expectedSize)) throw new Error('DOCUMENT_SIZE')
  const blob = new Blob(parts, { type: 'application/octet-stream' })
  if ('sha256' in options && options.sha256 !== undefined) {
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', await blob.arrayBuffer()))
    if (Array.from(digest, (byte) => byte.toString(16).padStart(2, '0')).join('') !== options.sha256)
      throw new Error('DOCUMENT_MISMATCH')
  }
  await checkSession()
  return { blob, name }
}
async function receive(options: DownloadOptions) {
  const { blob, name } = await verifiedDocument(options)
  options.signal.throwIfAborted()
  saveBlob(blob, downloadName(name))
}
export function saveBlob(blob: Blob, filename: string) {
  const link = document.createElement('a')
  link.download = filename
  link.rel = 'noopener'
  link.href = URL.createObjectURL(blob)
  try {
    document.body.append(link)
    link.click()
  } finally {
    link.remove()
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000)
  }
}
