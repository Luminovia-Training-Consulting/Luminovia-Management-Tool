import {
  CourseJsonArchiveError,
  getCourseJsonNormalizedHash,
  readCourseJsonBatch,
  readCourseJsonFromRawEntries,
  setCourseJsonNormalizedHash,
  type CourseJsonBatchEntry,
  type RawCourseJsonEntry,
} from '../../shared/courses/course-json-batch'
import {
  cacheVerifiedCourseJsonBytes,
  getVerifiedCourseJsonBytes,
  isCourseJsonPdfMaterial,
} from '../../shared/courses/course-json-package'
import { exchangeError, type ExchangeDiagnostic } from './exchange-errors'
export type ReviewEntry =
  | Exclude<CourseJsonBatchEntry, { status: 'invalid' }>
  | {
      key: string
      name: string
      status: 'invalid'
      diagnostic: ExchangeDiagnostic
    }
export type ReadResult = { entries: ReviewEntry[] } | { failure: ExchangeDiagnostic }
export type WorkerReadCache = {
  normalizedHashes: Record<string, string>
  verifiedMaterials: Record<string, Record<number, Uint8Array<ArrayBuffer>>>
}
export type WorkerReadPayload = { result: ReadResult; cache?: WorkerReadCache }
export type RawArchiveWorkerMessage =
  | { kind: 'raw'; entries: RawCourseJsonEntry[]; hasArchive: boolean }
  | { kind: 'error'; code: string; filename?: string | null }

function mapBatchEntries(entries: CourseJsonBatchEntry[]): ReadResult {
  return {
    entries: entries.map((row) =>
      row.status === 'invalid'
        ? {
            key: row.key,
            name: row.name,
            status: 'invalid',
            diagnostic: exchangeError(row.error, 'read'),
          }
        : row,
    ),
  }
}

/** Validate raw buffers extracted by the ZIP worker on the main thread. */
export async function inspectRawArchiveMessage(
  message: RawArchiveWorkerMessage,
  signal?: AbortSignal,
): Promise<ReadResult> {
  try {
    if (message.kind === 'error') {
      if (message.code === 'course_json_archive_invalid') {
        throw new CourseJsonArchiveError(message.filename ?? null)
      }
      throw new Error(message.code)
    }
    const entries = await readCourseJsonFromRawEntries(message.entries, message.hasArchive, signal)
    return mapBatchEntries(entries)
  } catch (e) {
    signal?.throwIfAborted()
    return { failure: exchangeError(e, 'read') }
  }
}

/** Snapshot WeakMap digests and verified material bytes into transferable buffers before postMessage. */
export function packWorkerReadPayload(result: ReadResult): {
  payload: WorkerReadPayload
  transfer: ArrayBuffer[]
} {
  if ('failure' in result) return { payload: { result }, transfer: [] }
  const normalizedHashes: Record<string, string> = {}
  const verifiedMaterials: Record<string, Record<number, Uint8Array<ArrayBuffer>>> = {}
  const buffers = new Set<ArrayBuffer>()
  for (const entry of result.entries) {
    if (entry.status === 'invalid') continue
    const hash = getCourseJsonNormalizedHash(entry.packageData)
    if (hash) normalizedHashes[entry.key] = hash
    const entryBytes: Record<number, Uint8Array<ArrayBuffer>> = {}
    let hasBytes = false
    for (const [index, material] of (entry.packageData.materials ?? []).entries()) {
      if (isCourseJsonPdfMaterial(material)) continue
      const bytes = getVerifiedCourseJsonBytes(material)
      if (!bytes) continue
      entryBytes[index] = bytes
      buffers.add(bytes.buffer)
      hasBytes = true
    }
    if (hasBytes) verifiedMaterials[entry.key] = entryBytes
  }
  return {
    payload: { result, cache: { normalizedHashes, verifiedMaterials } },
    transfer: [...buffers],
  }
}

/** Rehydrate main-thread WeakMap caches from a worker message to skip duplicate decode and SHA-256 work. */
export function hydrateWorkerReadPayload(payload: WorkerReadPayload): ReadResult {
  const { result, cache } = payload
  if ('failure' in result || !cache) return result
  for (const entry of result.entries) {
    if (entry.status === 'invalid') continue
    const hash = cache.normalizedHashes[entry.key]
    if (hash) setCourseJsonNormalizedHash(entry.packageData, hash)
    const entryBytes = cache.verifiedMaterials[entry.key]
    if (!entryBytes || !entry.packageData.materials) continue
    for (const [rawIndex, bytes] of Object.entries(entryBytes)) {
      const material = entry.packageData.materials[Number(rawIndex)]
      if (material && !isCourseJsonPdfMaterial(material)) cacheVerifiedCourseJsonBytes(material, bytes)
    }
  }
  return result
}

export async function inspectPackages(files: File[], signal?: AbortSignal): Promise<ReadResult> {
  try {
    return mapBatchEntries(await readCourseJsonBatch(files, signal))
  } catch (e) {
    signal?.throwIfAborted()
    return { failure: exchangeError(e, 'read') }
  }
}
