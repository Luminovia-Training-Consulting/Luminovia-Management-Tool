import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { z } from 'zod'
import { documentEndpoint } from './document-download'
import { assertCurrent } from './portal-setup'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'
export const expenseReceiptFiles = '.pdf,.png,.jpeg,.jpg,.webp'
export const learningSubmissionMaxBytes = 10 * 1024 * 1024
export type UploadTarget = (
  | { scope: 'expense-receipt'; kind: 'expense_receipt' }
  | { scope: 'personal'; kind: 'cv' | 'certificate' | 'contract'; ownerId?: string }
  | { scope: 'personal'; kind: 'material' | 'invoice' | 'avatar' }
  | {
      scope: 'academy-material' | 'academy-attendance' | 'academy-student-exam' | 'academy-answer-key'
      kind: 'material'
      targetId: string
    }
  | { scope: 'organisation'; kind: 'organisation_contract'; organisationId: string }
  | { scope: 'room'; roomId: string; kind: 'chat' }
  | { scope: 'job_before' | 'job_after'; kind: 'material'; jobId: string }
  | {
      scope: 'assignment-submission'
      kind: 'participant_submission'
      runId: string
      assignmentId: string
    }
  | { scope: 'course-submission' | 'exam-submission'; kind: 'participant_submission'; runId: string }
  | { scope: 'scorm-package'; kind: 'scorm_package'; runId: string }
  | { scope: 'h5p-package'; kind: 'h5p_package'; runId: string }
) & { replaceId?: string }

export const acceptedFiles = '.pdf,.png,.jpg,.jpeg,.webp,.txt,.docx,.xlsx,.pptx'
export const acceptedFilesWithZip = `${acceptedFiles},.zip`

const MATERIAL_MIME_BY_EXT: Record<string, string> = {
  pdf: 'application/pdf',
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  webp: 'image/webp',
  txt: 'text/plain',
  docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
  xlsx: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
  pptx: 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
}
const MAX_ZIP_ARCHIVE_BYTES = 50 * 1024 * 1024
const MAX_ZIP_EXTRACTED_BYTES = 100 * 1024 * 1024
const MAX_ZIP_EXTRACTED_FILES = 50

async function readFileAsUint8Array(file: File): Promise<Uint8Array> {
  if (typeof file.arrayBuffer === 'function') {
    const buf = await file.arrayBuffer()
    if (buf.byteLength === file.size) return new Uint8Array(buf)
  }
  return await new Promise<Uint8Array>((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = () => reject(reader.error ?? new Error('file_read'))
    reader.onload = () => {
      if (reader.result instanceof ArrayBuffer) resolve(new Uint8Array(reader.result))
      else reject(new Error('file_read'))
    }
    reader.readAsArrayBuffer(file)
  })
}

export async function expandMaterialZipFiles(
  files: File[],
  signal?: AbortSignal,
): Promise<{ files: File[]; skipped: string[] }> {
  const expanded: File[] = []
  const skipped: string[] = []
  let hasZip = false
  for (const file of files) {
    if (file.name.toLowerCase().endsWith('.zip')) {
      hasZip = true
      break
    }
  }
  if (!hasZip) return { files: [...files], skipped }

  const { Uint8ArrayReader, Uint8ArrayWriter, ZipReader } = await import('@zip.js/zip.js')
  let totalExtractedBytes = 0

  for (const file of files) {
    signal?.throwIfAborted()
    if (!file.name.toLowerCase().endsWith('.zip')) {
      expanded.push(file)
      continue
    }
    if (file.size < 4 || file.size > MAX_ZIP_ARCHIVE_BYTES) {
      skipped.push(file.name)
      continue
    }
    const bytes = await readFileAsUint8Array(file)
    const reader = new ZipReader(new Uint8ArrayReader(bytes), { useWebWorkers: false })
    try {
      const entries = await reader.getEntries()
      for (const entry of entries) {
        signal?.throwIfAborted()
        if (entry.directory) continue
        const normalized = entry.filename.replace(/\\/g, '/')
        const segments = normalized.split('/').filter(Boolean)
        const base = segments.at(-1) ?? ''
        if (
          !base ||
          segments.some((seg) => seg === '..' || seg === '.' || seg === '__MACOSX') ||
          base.startsWith('.')
        ) {
          skipped.push(entry.filename)
          continue
        }
        const ext = base.split('.').pop()?.toLowerCase() ?? ''
        const mime = MATERIAL_MIME_BY_EXT[ext]
        if (!mime) {
          skipped.push(base)
          continue
        }
        if (expanded.length >= MAX_ZIP_EXTRACTED_FILES) {
          skipped.push(base)
          continue
        }
        const declared = entry.uncompressedSize ?? 0
        if (declared > MAX_ZIP_EXTRACTED_BYTES || totalExtractedBytes + declared > MAX_ZIP_EXTRACTED_BYTES) {
          skipped.push(base)
          continue
        }
        if (!entry.getData) {
          skipped.push(base)
          continue
        }
        const data = await entry.getData(new Uint8ArrayWriter(), { signal })
        if (data.byteLength < 1 || totalExtractedBytes + data.byteLength > MAX_ZIP_EXTRACTED_BYTES) {
          skipped.push(base)
          continue
        }
        totalExtractedBytes += data.byteLength
        expanded.push(
          new File([data as BlobPart], base.slice(0, 160), {
            type: mime,
            lastModified: file.lastModified,
          }),
        )
      }
    } catch {
      skipped.push(file.name)
    } finally {
      await reader.close().catch(() => {})
    }
  }
  return { files: expanded, skipped }
}

export async function collectQueuedMaterialFiles(
  files: File[],
  existing: File[],
  expandZip: boolean,
  signal?: AbortSignal,
): Promise<{ additions: File[]; skippedNotice: string }> {
  const { files: expanded, skipped } = expandZip
    ? await expandMaterialZipFiles(files, signal)
    : { files, skipped: [] as string[] }
  const seen = new Set(existing.map((file) => `${file.name}:${file.size}:${file.lastModified}`))
  const additions: File[] = []
  for (const file of expanded) {
    const signature = `${file.name}:${file.size}:${file.lastModified}`
    if (seen.has(signature)) continue
    seen.add(signature)
    additions.push(file)
  }
  const skippedNotice = skipped.length
    ? `Übersprungene ZIP-Einträge: ${skipped.slice(0, 5).join(', ')}${skipped.length > 5 ? ' …' : ''}`
    : ''
  return { additions, skippedNotice }
}

export async function uploadDocument(
  client: SupabaseClient,
  session: Session,
  config: { supabaseUrl: string; supabasePublishableKey: string },
  target: UploadTarget,
  file: File,
  request: string,
  caller: AbortSignal,
) {
  const archive = target.scope === 'scorm-package' || target.scope === 'h5p-package'
  if (file.size < 1 || file.size > 100 * 1024 * 1024) throw new Error('file_size')
  if (
    target.kind === 'avatar' &&
    (target.replaceId !== undefined ||
      file.type !== 'image/png' ||
      file.size >= 1_000_000 ||
      file.name !== 'avatar.png')
  )
    throw new Error('upload_scope')
  if (archive) {
    if (target.replaceId !== undefined) throw new Error('upload_scope')
    if (file.size < 4 || file.size > learningSubmissionMaxBytes) throw new Error('file_size')
    const ext = target.scope === 'h5p-package' ? '.h5p' : '.zip'
    if (!file.name.toLowerCase().endsWith(ext)) throw new Error('file_type')
  } else if (!acceptedFiles.split(',').some((ext) => file.name.toLowerCase().endsWith(ext)))
    throw new Error('file_type')
  const signal = abortSignalAny([caller, abortSignalTimeout(400_000)])
  const form = new FormData()
  form.set('file', file)
  const endpoint = documentEndpoint(config.supabaseUrl)
  const academy = 'targetId' in target
  const academyExamPdf = target.scope === 'academy-student-exam' || target.scope === 'academy-answer-key'
  const academyPdf = target.scope === 'academy-attendance' || academyExamPdf
  const receipt = target.scope === 'expense-receipt'
  const submission =
    target.scope === 'assignment-submission' ||
    target.scope === 'course-submission' ||
    target.scope === 'exam-submission'
  if (archive) {
    endpoint.searchParams.set('mode', target.scope)
    form.set(
      target.scope === 'h5p-package' ? 'h5p_course_id' : 'scorm_course_id',
      z.uuid().parse(target.runId),
    )
  } else if (receipt) {
    if (target.replaceId !== undefined) throw new Error('upload_scope')
    if (file.size > learningSubmissionMaxBytes) throw new Error('file_size')
    if (!expenseReceiptFiles.split(',').some((ext) => file.name.toLowerCase().endsWith(ext)))
      throw new Error('file_type')
    endpoint.searchParams.set('mode', target.scope)
  } else if (submission) {
    if (target.replaceId !== undefined) throw new Error('upload_scope')
    if (file.size > learningSubmissionMaxBytes) throw new Error('file_size')
    endpoint.searchParams.set('mode', target.scope)
    form.set('course_run_id', z.uuid().parse(target.runId))
    if (target.scope === 'assignment-submission')
      form.set('assignment_id', z.uuid().parse(target.assignmentId))
  } else if (academy) {
    if (target.replaceId !== undefined) throw new Error('upload_scope')
    if (academyPdf && !file.name.toLowerCase().endsWith('.pdf')) throw new Error('file_type')
    if (academyExamPdf && file.size > learningSubmissionMaxBytes) throw new Error('file_size')
    endpoint.searchParams.set('mode', target.scope)
    form.set(
      target.scope === 'academy-attendance' ? 'academy_session_id' : 'academy_course_id',
      z.uuid().parse(target.targetId),
    )
  } else form.set('kind', target.kind)
  if (
    (target.kind === 'invoice' || target.kind === 'contract' || target.kind === 'organisation_contract') &&
    !file.name.toLowerCase().endsWith('.pdf')
  )
    throw new Error('file_type')
  if (target.scope === 'organisation')
    form.set('contract_organisation_id', z.uuid().parse(target.organisationId))
  else if (!academy && !receipt && !submission && !archive) form.set('scope', target.scope)
  const owner =
    target.scope === 'personal' &&
    target.kind !== 'invoice' &&
    'ownerId' in target &&
    target.ownerId !== undefined
      ? z.uuid().parse(target.ownerId)
      : session.user.id
  if (owner !== session.user.id) form.set('owner_id', owner)
  if (target.replaceId !== undefined) {
    if (owner !== session.user.id || target.scope === 'organisation' || target.scope === 'room')
      throw new Error('upload_scope')
    form.set('replace_id', z.uuid().parse(target.replaceId))
  }
  if ('jobId' in target) form.set('job_id', z.uuid().parse(target.jobId))
  if (target.scope === 'room') {
    form.set('room_id', z.uuid().parse(target.roomId))
    form.set('message_only', 'true')
  }
  form.set('client_id', z.uuid().parse(request))
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const response = await fetch(endpoint, {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal,
    headers: { Authorization: 'Bearer ' + session.access_token, apikey: config.supabasePublishableKey },
    body: form,
  })
  if (!response.ok) {
    if ((submission || archive || academyExamPdf) && (response.status === 422 || response.status === 503)) {
      try {
        const body = (await response.json()) as { error?: unknown }
        if (body.error === 'scan_rejected' || body.error === 'scanner_unavailable')
          throw new Error(body.error)
      } catch (err) {
        if (
          err instanceof Error &&
          (err.message === 'scan_rejected' || err.message === 'scanner_unavailable')
        )
          throw err
      }
    }
    throw new Error('HTTP ' + response.status)
  }
  const { document } = z
    .object({
      document: z.object({
        id: target.replaceId ? z.literal(target.replaceId) : z.uuid(),
        current_version_id: z.uuid(),
        status: z.literal('clean'),
        owner_id: z.literal(owner),
        scope: z.literal(
          target.scope === 'organisation' || academy || receipt || submission || archive
            ? 'personal'
            : target.scope,
        ),
        ...(academy || submission || archive ? { uploaded_by: z.literal(session.user.id) } : {}),
        kind: z.literal(target.kind),
        ...(target.scope === 'room' ? { room_id: z.literal(target.roomId) } : {}),
        ...('jobId' in target ? { job_id: z.literal(target.jobId) } : {}),
      }),
    })
    .parse(await response.json())
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return document
}

export function uploadFailure(error: unknown, maxMiB = 100) {
  const code = error instanceof Error ? error.message : ''
  if (code === 'file_size' || code === 'HTTP 413') return `Wähle eine nicht leere Datei bis ${maxMiB} MiB.`
  if (code === 'file_type' || code === 'HTTP 415') return 'Dieses Dateiformat wird nicht unterstützt.'
  if (code === 'scan_rejected' || code === 'HTTP 422')
    return 'Die Datei wurde von der Sicherheitsprüfung abgelehnt.'
  if (code === 'scanner_unavailable')
    return 'Die Sicherheitsprüfung ist derzeit nicht verfügbar. Bitte versuche es später erneut.'
  if (code === 'HTTP 403') return 'Du hast keine Berechtigung für diesen Upload.'
  if (code === 'HTTP 408' || (error instanceof Error && error.name === 'TimeoutError'))
    return 'Zeitüberschreitung beim Upload. Bitte prüfe die Dateiliste und versuche es erneut.'
  return (
    'Upload nicht bestätigt. Bitte prüfe die Dateiliste und versuche es erneut.' +
    (/^HTTP \d{3}$/.test(code) ? ' (' + code + ')' : '')
  )
}
