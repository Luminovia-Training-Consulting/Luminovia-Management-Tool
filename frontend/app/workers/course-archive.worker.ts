import { consumePackageEntry } from '../../shared/courses/course-package-archive'

const MAX_PACKAGE_BYTES = 34 * 1024 * 1024
const MAX_BATCH_BYTES = 128 * 1024 * 1024
const MAX_ARCHIVE_ENTRIES = 600
const MAX_INLINE_TEXT_BYTES = 2 * 1024 * 1024

type RawEntry = {
  name: string
  source: 'zip' | 'file'
  bytes?: ArrayBuffer
  text?: string
  sha256?: string
  oversized?: boolean
  readFailed?: boolean
}

type RawArchiveWorkerMessage =
  | { kind: 'raw'; entries: RawEntry[]; hasArchive: boolean }
  | { kind: 'error'; code: string; filename?: string | null }

const workerScope = self as unknown as {
  onmessage: ((event: MessageEvent<File[]>) => Promise<void>) | null
  postMessage: (message: RawArchiveWorkerMessage, transfer?: Transferable[]) => void
}

async function sha256Hex(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))
  return Array.from(hash, (byte) => byte.toString(16).padStart(2, '0')).join('')
}

function decodeUtf8IfSmall(bytes: Uint8Array<ArrayBuffer>, decoder: TextDecoder): string | undefined {
  if (bytes.byteLength > MAX_INLINE_TEXT_BYTES) return undefined
  return decoder.decode(bytes)
}

async function extractRawFiles(files: readonly File[]): Promise<{
  entries: RawEntry[]
  hasArchive: boolean
  transfer: ArrayBuffer[]
}> {
  if (files.length > MAX_ARCHIVE_ENTRIES) {
    throw new Error('course_json_batch_file_count')
  }
  if (files.reduce((sum, file) => sum + file.size, 0) > MAX_BATCH_BYTES) {
    throw new Error('course_json_batch_bytes')
  }

  const entries: RawEntry[] = []
  const transfer: ArrayBuffer[] = []
  const decoder = new TextDecoder()
  let hasArchive = false
  let totalBytes = 0

  const reserve = (bytes: number) => {
    totalBytes += bytes
    if (totalBytes > MAX_BATCH_BYTES) {
      throw new Error('course_json_batch_bytes')
    }
  }

  for (const file of files) {
    if (/\.zip$/i.test(file.name)) {
      hasArchive = true
      const { BlobReader, ZipReader } = await import('@zip.js/zip.js/lib/zip-core-custom.js')
      const zip = new ZipReader(new BlobReader(file), { useWebWorkers: false })
      const paths = new Set<string>()
      let count = 0
      try {
        for await (const entry of zip.getEntriesGenerator()) {
          if (++count > MAX_ARCHIVE_ENTRIES) {
            throw Object.assign(new Error('course_json_archive_invalid'), { filename: file.name })
          }
          if (entry.directory || !/\.json$/i.test(entry.filename)) continue
          const path = entry.filename.normalize('NFC')
          const segments = path.split('/')
          if (segments.includes('__MACOSX')) continue
          if (
            path.includes('\\') ||
            /^[a-z]:/i.test(path) ||
            segments.some((segment) => !segment || segment === '.' || segment === '..') ||
            paths.has(path.toLowerCase()) ||
            entry.encrypted ||
            ![0, 8].includes(entry.compressionMethod) ||
            !Number.isSafeInteger(entry.uncompressedSize) ||
            entry.uncompressedSize < 0 ||
            entry.uncompressedSize > MAX_PACKAGE_BYTES
          ) {
            throw Object.assign(new Error('course_json_archive_invalid'), { filename: file.name })
          }
          paths.add(path.toLowerCase())
          reserve(entry.uncompressedSize)
          const bytes = new Uint8Array(new ArrayBuffer(entry.uncompressedSize))
          await consumePackageEntry(entry, bytes)
          const sha256 = await sha256Hex(bytes)
          const text = decodeUtf8IfSmall(bytes, decoder)
          entries.push({
            name: `${file.name} / ${path}`,
            source: 'zip',
            bytes: bytes.buffer,
            ...(text !== undefined ? { text } : {}),
            sha256,
          })
          transfer.push(bytes.buffer)
        }
      } catch (error) {
        if (
          error instanceof Error &&
          (error.message === 'course_json_batch_bytes' ||
            error.message === 'course_json_batch_file_count' ||
            error.message === 'course_json_archive_invalid')
        ) {
          throw error
        }
        throw Object.assign(new Error('course_json_archive_invalid'), { filename: file.name })
      } finally {
        await zip.close()
      }
      continue
    }

    reserve(file.size)
    if (file.size > MAX_PACKAGE_BYTES) {
      entries.push({ name: file.name, source: 'file', oversized: true })
      continue
    }
    try {
      const buffer = await file.arrayBuffer()
      const bytes = new Uint8Array(buffer)
      const sha256 = await sha256Hex(bytes)
      const text = decodeUtf8IfSmall(bytes, decoder)
      entries.push({
        name: file.name,
        source: 'file',
        bytes: buffer,
        ...(text !== undefined ? { text } : {}),
        sha256,
      })
      transfer.push(buffer)
    } catch {
      entries.push({ name: file.name, source: 'file', readFailed: true })
    }
  }

  return { entries, hasArchive, transfer }
}

workerScope.onmessage = async ({ data }: MessageEvent<File[]>) => {
  try {
    const { entries, hasArchive, transfer } = await extractRawFiles(data)
    workerScope.postMessage({ kind: 'raw', entries, hasArchive }, transfer)
  } catch (error) {
    const code = error instanceof Error ? error.message : 'course_json_archive_invalid'
    const filename =
      error && typeof error === 'object' && 'filename' in error && typeof error.filename === 'string'
        ? error.filename
        : null
    workerScope.postMessage({ kind: 'error', code, filename })
  }
}
