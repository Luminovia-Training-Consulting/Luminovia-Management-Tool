/** Review portable course packages together while retaining one native transaction and receipt per file. */
import { z } from 'zod'
import { parseInstantPoint } from './instants'
import { isCourseJsonSessionFailure } from './course-json-session'
import { courseJsonContext, temporaryRpcFailure, temporaryUploadFailure } from './course-json-context'
import type { CourseJsonExistingCandidate } from './course-json-batch-existing'
import { consumePackageEntry } from './course-package-archive'
import {
  companyCourseJsonRejection,
  copyVerifiedCourseJsonMaterialCache,
  courseJsonNeedsMeeting,
  courseJsonSha256,
  courseJsonRequiresCompany,
  isCourseJsonPdfMaterial,
  maximumCourseJsonPackageBytes,
  readArchivedCourseJsonPackage,
  readCourseJsonPackage,
  type CourseJsonPackage,
} from './course-json-package'

export const defaultSynthesizedOfferTerms = 'Accepted lecturer assignment terms.'

export type CourseJsonLecturerSelection = {
  id: string
  display_name: string
}

/** Synthesize a linked company offer when staff publishes or directly assigns a scheduled course without an offer. */
export function buildSynthesizedCompanyOffer(
  courseTitle: string,
  assignee?: CourseJsonLecturerSelection | null,
): NonNullable<CourseJsonPackage['offer']> {
  return {
    linked_course: true,
    title: courseTitle.trim().slice(0, 200),
    audience: 'company',
    publication: 'published',
    terms: defaultSynthesizedOfferTerms,
    ...(assignee
      ? {
          assignee: {
            display_name: assignee.display_name.trim(),
            account_id: assignee.id.toLowerCase(),
          },
        }
      : {}),
  }
}

const normalizedHashCache = new WeakMap<CourseJsonPackage, string>()

export function getCourseJsonNormalizedHash(packageData: CourseJsonPackage): string | undefined {
  return normalizedHashCache.get(packageData)
}

export function setCourseJsonNormalizedHash(packageData: CourseJsonPackage, hash: string) {
  normalizedHashCache.set(packageData, hash)
}

export const maxCourseJsonBatchFiles = 120
export const maxCourseJsonBatchBytes = 128 * 1024 * 1024
const maxArchiveEntries = 600
const maxConsecutiveTransientFailures = 3
class CourseJsonBatchLimitError extends Error {}

export class CourseJsonArchiveError extends Error {
  constructor(readonly filename: string | null) {
    super(filename ? 'course_json_archive_invalid' : 'course_json_archive_empty')
  }
}

/** Read only JSON entries. Bound directory work and decompressed bytes before each allocation. */
async function* archiveJsonEntries(file: File, reserve: (bytes: number) => void, signal?: AbortSignal) {
  const { BlobReader, ZipReader } = await import('@zip.js/zip.js/lib/zip-core-custom.js')
  const zip = new ZipReader(new BlobReader(file), { useWebWorkers: false })
  const paths = new Set<string>()
  let count = 0
  try {
    for await (const entry of zip.getEntriesGenerator()) {
      signal?.throwIfAborted()
      if (++count > maxArchiveEntries) throw new CourseJsonArchiveError(file.name)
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
        entry.uncompressedSize > maximumCourseJsonPackageBytes
      )
        throw new CourseJsonArchiveError(file.name)
      paths.add(path.toLowerCase())
      reserve(entry.uncompressedSize)
      const bytes = new Uint8Array(entry.uncompressedSize)
      await consumePackageEntry(entry, bytes, signal)
      yield { name: `${file.name} / ${path}`, bytes }
    }
  } catch (error) {
    signal?.throwIfAborted()
    if (error instanceof CourseJsonArchiveError || error instanceof CourseJsonBatchLimitError) throw error
    throw new CourseJsonArchiveError(file.name)
  } finally {
    await zip.close()
  }
}

type BatchFile = { key: string; name: string }

export type CourseJsonBatchReadyEntry = BatchFile & {
  status: 'ready'
  packageData: CourseJsonPackage
}

export type CourseJsonBatchEntry =
  | CourseJsonBatchReadyEntry
  | (BatchFile & { status: 'invalid'; error: unknown })
  | (BatchFile & {
      status: 'duplicate'
      firstFilename: string
      packageData: CourseJsonPackage
    })

export type CourseJsonMeetingLink = {
  url: string | null
  companyPlatform: boolean
}

type BatchDestination = {
  organisationId: string | null
  publish: boolean
  assign: boolean
  existingJobId?: string
  assigneeId?: string
  synthesizeOffer?: boolean
  templateOnly?: boolean
  audienceOverride?: 'company' | 'marketplace'
  requiresContractOverride?: boolean
  meetingLink?: CourseJsonMeetingLink
}

type BatchScope = 'staff' | 'company'

export type CourseJsonBatchSelection = BatchDestination & {
  entry: CourseJsonBatchReadyEntry
  createCopy?: boolean
  parallelBaseKey?: string
  assignee?: CourseJsonLecturerSelection | null
}

export type CourseJsonBatchAttempt = Readonly<
  BatchFile &
    BatchDestination & {
      packageData: CourseJsonPackage
      requestId: string
      createCopy?: boolean
      parallelBaseKey?: string
      duplicateOf?: string
    }
>

export type CourseJsonBatchOutcome<T> =
  | (BatchFile & { status: 'imported'; receipt: T })
  | (BatchFile & { status: 'failed'; error: unknown })

/** Hash the validated package and normalize empty optional sections. Filenames are labels only. */
function normalizedCourseJson({
  organisation_name = null,
  run = null,
  offer = null,
  materials = [],
  ...course
}: CourseJsonPackage): CourseJsonPackage {
  return {
    ...course,
    organisation_name,
    run,
    offer,
    materials: materials.filter((material) => !isCourseJsonPdfMaterial(material)),
  }
}

/** Use the custom UUID variant for the same reviewed command across selections and devices. */
async function batchRequestId(
  actor: string,
  scope: BatchScope,
  destination: BatchDestination,
  packageHash: string,
  createCopy: boolean,
) {
  const {
    organisationId,
    publish,
    assign,
    assigneeId,
    synthesizeOffer,
    templateOnly,
    audienceOverride,
    requiresContractOverride,
    meetingLink,
  } = destination
  const encoded = new TextEncoder().encode(
    JSON.stringify([
      'luminovia-course-json-batch-v1',
      actor.toLowerCase(),
      scope,
      organisationId,
      publish,
      assign,
      packageHash,
      ...(templateOnly ? ['template-only'] : []),
      ...(audienceOverride ? ['audience', audienceOverride] : []),
      ...(requiresContractOverride !== undefined ? ['requires-contract', requiresContractOverride] : []),
      ...(meetingLink
        ? ['meeting-link', meetingLink.companyPlatform ? 'company' : (meetingLink.url ?? '')]
        : []),
      ...(assign && assigneeId ? ['assignee', assigneeId.toLowerCase()] : []),
      ...(publish && synthesizeOffer ? ['synthesized-company-offer'] : []),
      ...(destination.existingJobId ? ['target', destination.existingJobId] : []),
      ...(createCopy ? [crypto.randomUUID()] : []),
    ]),
  )
  const hash = await courseJsonSha256(encoded)
  const variant = ((parseInt(hash.charAt(16), 16) & 3) | 8).toString(16)
  return `${hash.slice(0, 8)}-${hash.slice(8, 12)}-8${hash.slice(13, 16)}-${variant}${hash.slice(17, 20)}-${hash.slice(20, 32)}`
}

const courseJsonBundleFormats = new Set([
  'luminovia-course-bundle-v1',
  'luminovia-course-runs-bundle-v1',
  'luminovia-course-templates-bundle-v1',
])

export type RawCourseJsonEntry = {
  name: string
  source: 'zip' | 'file'
  bytes?: ArrayBuffer
  text?: string
  sha256?: string
  oversized?: boolean
  readFailed?: boolean
}

function tryUnwrapCourseJsonBundle(text: string): unknown[] | null {
  let parsed: unknown
  try {
    parsed = JSON.parse(text)
  } catch {
    return null
  }
  if (
    typeof parsed !== 'object' ||
    parsed === null ||
    !('format' in parsed) ||
    typeof parsed.format !== 'string' ||
    !courseJsonBundleFormats.has(parsed.format) ||
    !('items' in parsed) ||
    !Array.isArray(parsed.items)
  ) {
    return null
  }
  return parsed.items
}

function serializeBundleItem(item: unknown, index: number): File {
  const serialized = JSON.stringify(item)
  return new File([serialized ?? ''], `bundle-item-${index + 1}.json`, { type: 'application/json' })
}

function createBatchReviewer(signal?: AbortSignal) {
  const firstFiles = new Map<string, string>()
  const entries: CourseJsonBatchEntry[] = []
  const encoder = new TextEncoder()
  let courseCount = 0
  let size = 0

  function reserveBytes(bytes: number) {
    size += bytes
    if (size > maxCourseJsonBatchBytes) throw new CourseJsonBatchLimitError('course_json_batch_bytes')
  }

  function reserveCourse() {
    if (++courseCount > maxCourseJsonBatchFiles)
      throw new CourseJsonBatchLimitError('course_json_batch_file_count')
  }

  async function review(name: string, read: () => Promise<CourseJsonPackage | null>) {
    const identity = { key: String(entries.length), name }
    try {
      const packageData = await read()
      signal?.throwIfAborted()
      if (!packageData) return
      reserveCourse()
      const hash = await courseJsonSha256(encoder.encode(JSON.stringify(normalizedCourseJson(packageData))))
      normalizedHashCache.set(packageData, hash)
      const firstFilename = firstFiles.get(hash)
      if (firstFilename !== undefined) {
        entries.push({
          ...identity,
          status: 'duplicate',
          firstFilename,
          packageData,
        })
      } else {
        firstFiles.set(hash, name)
        entries.push({ ...identity, status: 'ready', packageData })
      }
    } catch (error) {
      signal?.throwIfAborted()
      if (error instanceof CourseJsonBatchLimitError) throw error
      entries.push({ ...identity, status: 'invalid', error })
    }
  }

  async function reviewBundle(name: string, items: unknown[]) {
    if (items.length > maxCourseJsonBatchFiles || courseCount + items.length > maxCourseJsonBatchFiles) {
      throw new CourseJsonBatchLimitError('course_json_batch_file_count')
    }
    if (!items.length) {
      entries.push({
        key: String(entries.length),
        name,
        status: 'invalid',
        error: new Error('course_json_archive_empty'),
      })
      return
    }
    for (const [index, item] of items.entries()) {
      signal?.throwIfAborted()
      const itemFile = serializeBundleItem(item, index)
      await review(`${name} #${index + 1}`, () => readCourseJsonPackage(itemFile))
    }
  }

  return { entries, reserveBytes, review, reviewBundle }
}

/** Validate pre-extracted raw archive/file buffers on the main thread. */
export async function readCourseJsonFromRawEntries(
  rawEntries: readonly RawCourseJsonEntry[],
  hasArchive: boolean,
  signal?: AbortSignal,
): Promise<CourseJsonBatchEntry[]> {
  signal?.throwIfAborted()
  const { entries, review, reviewBundle } = createBatchReviewer(signal)
  const decoder = new TextDecoder()

  for (const item of rawEntries) {
    signal?.throwIfAborted()
    if (item.source === 'zip') {
      const bytes = item.bytes ? new Uint8Array(item.bytes) : new Uint8Array()
      const text = item.text ?? decoder.decode(bytes)
      const bundleItems = tryUnwrapCourseJsonBundle(text)
      if (bundleItems) {
        await reviewBundle(item.name, bundleItems)
      } else {
        await review(item.name, () => readArchivedCourseJsonPackage(bytes))
      }
      continue
    }
    if (item.oversized) {
      const sentinel = new File([], item.name, { type: 'application/json' })
      await review(item.name, () => readCourseJsonPackage(sentinel))
      continue
    }
    const bytes = item.bytes ? new Uint8Array(item.bytes) : new Uint8Array()
    const text = item.readFailed ? '' : (item.text ?? decoder.decode(bytes))
    const bundleItems =
      bytes.byteLength > 0 && bytes.byteLength <= maximumCourseJsonPackageBytes
        ? tryUnwrapCourseJsonBundle(text)
        : null
    if (bundleItems) {
      await reviewBundle(item.name, bundleItems)
    } else {
      const file = new File([item.readFailed ? '' : bytes], item.name, { type: 'application/json' })
      await review(item.name, () => readCourseJsonPackage(file))
    }
  }
  signal?.throwIfAborted()
  if (hasArchive && !entries.length) throw new CourseJsonArchiveError(null)
  return entries
}

/** Read and verify every file before exposing any selections for import. */
export async function readCourseJsonBatch(
  files: readonly File[],
  signal?: AbortSignal,
): Promise<CourseJsonBatchEntry[]> {
  signal?.throwIfAborted()
  if (files.length > maxArchiveEntries) throw new CourseJsonBatchLimitError('course_json_batch_file_count')
  if (files.reduce((bytes, file) => bytes + file.size, 0) > maxCourseJsonBatchBytes)
    throw new CourseJsonBatchLimitError('course_json_batch_bytes')

  const { entries, reserveBytes, review, reviewBundle } = createBatchReviewer(signal)
  let hasArchive = false

  for (const file of files) {
    signal?.throwIfAborted()
    if (/\.zip$/i.test(file.name)) {
      hasArchive = true
      const decoder = new TextDecoder()
      for await (const { name, bytes } of archiveJsonEntries(file, reserveBytes, signal)) {
        const bundleItems = tryUnwrapCourseJsonBundle(decoder.decode(bytes))
        if (bundleItems) {
          await reviewBundle(name, bundleItems)
        } else {
          await review(name, () => readArchivedCourseJsonPackage(bytes))
        }
      }
    } else {
      reserveBytes(file.size)
      const bundleItems =
        file.size > 0 && file.size <= maximumCourseJsonPackageBytes
          ? tryUnwrapCourseJsonBundle(await file.text().catch(() => ''))
          : null
      if (bundleItems) {
        await reviewBundle(file.name, bundleItems)
      } else {
        await review(file.name, () => readCourseJsonPackage(file))
      }
    }
  }
  signal?.throwIfAborted()
  if (hasArchive && !entries.length) throw new CourseJsonArchiveError(null)
  return entries
}

const organisation = z.uuid().nullable()
const lecturerSelection = z.strictObject({
  id: z.uuid(),
  display_name: z.string().trim().min(1).max(200),
})

function validMeetingLinkOverride(link: CourseJsonMeetingLink | undefined): boolean {
  if (!link) return false
  if (link.companyPlatform) return true
  return typeof link.url === 'string' && /^https:\/\/[^:/?#]+/.test(link.url)
}

function checkSelection(
  {
    entry,
    organisationId,
    publish,
    assign,
    synthesizeOffer,
    assignee,
    templateOnly,
    audienceOverride,
    meetingLink,
  }: CourseJsonBatchSelection,
  scope: BatchScope,
) {
  const { offer, run } = entry.packageData
  if (templateOnly) {
    if (publish || assign || synthesizeOffer || !organisation.safeParse(organisationId).success) {
      throw new Error('course_json_batch_destination')
    }
    if (scope === 'company' && !organisationId) {
      throw new Error('company_course_json_package')
    }
    return
  }
  if (
    scope === 'company' &&
    (!organisationId ||
      publish ||
      assign ||
      synthesizeOffer ||
      assignee ||
      audienceOverride ||
      meetingLink ||
      companyCourseJsonRejection(entry.packageData))
  )
    throw new Error('company_course_json_package')
  if (
    !organisation.safeParse(organisationId).success ||
    (!organisationId && courseJsonRequiresCompany(entry.packageData))
  )
    throw new Error('course_json_batch_destination')
  if (assignee && !lecturerSelection.safeParse(assignee).success)
    throw new Error('course_json_assignee_invalid')
  if (meetingLink && !validMeetingLinkOverride(meetingLink)) {
    throw new Error('course_json_delivery_meeting_required')
  }
  if (audienceOverride === 'company' && offer && !offer.linked_course) {
    throw new Error('course_json_audience_invalid')
  }
  if (audienceOverride === 'marketplace' && !offer?.pricing) {
    throw new Error('course_json_offer_required')
  }
  const effectiveNeedsMeeting = Boolean(run && courseJsonNeedsMeeting(run) && !meetingLink)
  const canSynthesize = Boolean(synthesizeOffer && publish && organisationId && run && !effectiveNeedsMeeting)
  const hasOffer = Boolean(offer) || canSynthesize
  if (publish && !hasOffer) throw new Error('course_json_offer_required')
  if (assign && (!publish || !(assignee || offer?.assignee)))
    throw new Error('course_json_assignment_requires_publication')
}

/** Connect rows that share any native matching identity, retaining preview order. */
export function courseJsonParallelGroups(
  rows: readonly {
    key: string
    candidates: readonly CourseJsonExistingCandidate[]
  }[],
): string[][] {
  const roots = new Map<string, string>()
  const identityOwners = new Map<string, string>()
  function root(key: string): string {
    const parent = roots.get(key)
    if (!parent || parent === key) return key
    const ancestor = root(parent)
    roots.set(key, ancestor)
    return ancestor
  }
  for (const { key, candidates } of rows) {
    for (const { kind, organisation_id, title, sessions } of candidates) {
      const ranges = sessions.map(({ starts_at, ends_at }) => [
        parseInstantPoint(starts_at),
        parseInstantPoint(ends_at),
      ])
      const identity = JSON.stringify([
        kind,
        organisation_id,
        title.trim().toLowerCase(),
        ranges.map((range) => JSON.stringify(range)).sort(),
      ])
      const owner = identityOwners.get(identity)
      if (owner === undefined) identityOwners.set(identity, key)
      else roots.set(root(key), root(owner))
    }
  }
  const groups = new Map<string, string[]>()
  for (const { key } of rows) {
    const group = root(key)
    const members = groups.get(group)
    if (members) members.push(key)
    else groups.set(group, [key])
  }
  return [...groups.values()].filter((members) => members.length > 1)
}

/** The native receipt binds a stable per-account request ID to the reviewed file and destination. */
export async function createCourseJsonBatchPlan(
  selections: readonly CourseJsonBatchSelection[],
  actor: string,
  scope: BatchScope = 'staff',
): Promise<CourseJsonBatchAttempt[]> {
  if (!actor) throw new Error('course_json_batch_actor')
  const selectedKeys = new Set<string>()
  const selectedRequests = new Map<string, string>()
  const attempts: CourseJsonBatchAttempt[] = []
  const encoder = new TextEncoder()
  for (const selection of selections) {
    checkSelection(selection, scope)
    const {
      entry,
      organisationId,
      publish,
      assign,
      createCopy = false,
      parallelBaseKey: baseKey,
      templateOnly,
      audienceOverride,
      requiresContractOverride,
      meetingLink,
    } = selection
    const parallelBaseKey = attempts.find(({ key }) => key === baseKey)?.duplicateOf ?? baseKey
    if (parallelBaseKey !== undefined && (!createCopy || !selectedKeys.has(parallelBaseKey)))
      throw new Error('course_json_parallel_plan_invalid')
    if (selectedKeys.has(entry.key)) throw new Error('course_json_batch_duplicate_selection')
    const basePackage = normalizedCourseJson(entry.packageData)
    const packageData = structuredClone(basePackage)
    if (templateOnly) {
      packageData.run = null
      packageData.offer = null
      packageData.materials = []
    } else {
      copyVerifiedCourseJsonMaterialCache(
        entry.packageData.materials?.filter((material) => !isCourseJsonPdfMaterial(material)),
        packageData.materials,
      )
    }
    const shouldSynthesize = Boolean(
      !templateOnly && publish && selection.synthesizeOffer && !packageData.offer && packageData.run,
    )
    const chosenAssignee = !templateOnly && assign && selection.assignee ? selection.assignee : null
    if (shouldSynthesize) {
      packageData.offer = buildSynthesizedCompanyOffer(packageData.course.title, chosenAssignee)
    } else if (!templateOnly && packageData.offer) {
      const nextOffer = { ...packageData.offer }
      if (audienceOverride === 'company') {
        delete nextOffer.pricing
        delete nextOffer.training_components
        nextOffer.audience = 'company'
        nextOffer.requires_contract = false
        nextOffer.terms = nextOffer.terms?.trim() ? nextOffer.terms : defaultSynthesizedOfferTerms
      } else if (audienceOverride === 'marketplace') {
        nextOffer.audience = 'marketplace'
        nextOffer.requires_contract = requiresContractOverride ?? nextOffer.requires_contract ?? false
        nextOffer.terms = nextOffer.terms?.trim() ? nextOffer.terms : defaultSynthesizedOfferTerms
      } else if (requiresContractOverride !== undefined && nextOffer.audience === 'marketplace') {
        nextOffer.requires_contract = requiresContractOverride
      }
      if (assign && chosenAssignee) {
        nextOffer.assignee = {
          display_name: chosenAssignee.display_name.trim(),
          account_id: chosenAssignee.id.toLowerCase(),
        }
      }
      packageData.offer = nextOffer
    }
    const hash = templateOnly
      ? await courseJsonSha256(encoder.encode(JSON.stringify(packageData)))
      : (normalizedHashCache.get(entry.packageData) ??
        (await courseJsonSha256(encoder.encode(JSON.stringify(basePackage)))))
    const target = selection.existingJobId
    if (
      target !== undefined &&
      (scope !== 'staff' ||
        !assign ||
        createCopy ||
        !packageData.offer?.internal_customer_price ||
        !z.uuid().safeParse(target).success)
    )
      throw new Error('course_json_existing_match')
    const destination: BatchDestination = {
      ...(target ? { existingJobId: target.toLowerCase() } : {}),
      organisationId: organisationId?.toLowerCase() ?? null,
      publish,
      assign,
      ...(chosenAssignee ? { assigneeId: chosenAssignee.id.toLowerCase() } : {}),
      ...(shouldSynthesize ? { synthesizeOffer: true } : {}),
      ...(templateOnly ? { templateOnly: true } : {}),
      ...(audienceOverride ? { audienceOverride } : {}),
      ...(requiresContractOverride !== undefined ? { requiresContractOverride } : {}),
      ...(meetingLink
        ? {
            meetingLink: {
              url: meetingLink.companyPlatform ? null : meetingLink.url?.trim() || null,
              companyPlatform: meetingLink.companyPlatform,
            },
          }
        : {}),
    }
    // Applying an account may make two files identical. Duplicates are requests
    // for the same destination and action. Explicit copies get their own identity.
    const requestId = await batchRequestId(actor, scope, destination, hash, createCopy)
    const duplicateOf = selectedRequests.get(requestId)
    selectedKeys.add(entry.key)
    if (duplicateOf === undefined) selectedRequests.set(requestId, entry.key)
    attempts.push(
      Object.freeze({
        key: entry.key,
        name: entry.name,
        packageData,
        ...destination,
        createCopy,
        ...(parallelBaseKey === undefined ? {} : { parallelBaseKey }),
        ...(duplicateOf === undefined ? {} : { duplicateOf }),
        requestId,
      }),
    )
  }
  return attempts
}

const defaultRetryDelaysMs = [500, 1500, 3000] as const

async function sleepWithSignal(ms: number, signal?: AbortSignal) {
  signal?.throwIfAborted()
  if (ms <= 0) return
  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => {
      signal?.removeEventListener('abort', onAbort)
      resolve()
    }, ms)
    const onAbort = () => {
      clearTimeout(timer)
      reject(signal?.reason ?? new DOMException('Aborted', 'AbortError'))
    }
    signal?.addEventListener('abort', onAbort, { once: true })
  })
}

/** Keep scans and assignment locks bounded. Possession of a plan confers no native write permission. */
export async function applyCourseJsonBatch<T>(
  attempts: readonly CourseJsonBatchAttempt[],
  importer: (attempt: CourseJsonBatchAttempt, signal?: AbortSignal) => Promise<T>,
  options?: {
    signal?: AbortSignal
    onOutcome?: (outcome: CourseJsonBatchOutcome<T>) => void
    importedKeys?: readonly string[]
    retryDelaysMs?: readonly number[]
  },
): Promise<CourseJsonBatchOutcome<T>[]> {
  const active = attempts.filter(({ duplicateOf }) => duplicateOf === undefined)
  if (new Set(active.map(({ requestId }) => requestId)).size !== active.length)
    throw new Error('course_json_batch_duplicate_attempt')
  const retryDelaysMs = options?.retryDelaysMs ?? defaultRetryDelaysMs
  const outcomes: CourseJsonBatchOutcome<T>[] = []
  const importedKeys = new Set(options?.importedKeys)
  let consecutiveTransientFailures = 0
  for (const attempt of attempts) {
    if (options?.signal?.aborted) break
    const { key, name } = attempt
    let outcome: CourseJsonBatchOutcome<T>
    try {
      if (attempt.duplicateOf !== undefined) throw new Error('course_json_duplicate_reviewed_item')
      if (attempt.parallelBaseKey !== undefined && !importedKeys.has(attempt.parallelBaseKey))
        throw new Error('course_json_parallel_base_not_imported')
      let receipt: T
      for (let retry = 0; ; retry++) {
        try {
          receipt = await importer(attempt, options?.signal)
          break
        } catch (error) {
          options?.signal?.throwIfAborted()
          const delay = retryDelaysMs[retry]
          if (delay === undefined || (!temporaryUploadFailure(error) && !temporaryRpcFailure(error))) {
            throw error
          }
          await sleepWithSignal(delay, options?.signal)
        }
      }
      importedKeys.add(key)
      consecutiveTransientFailures = 0
      outcome = { key, name, status: 'imported', receipt }
    } catch (error) {
      outcome = { key, name, status: 'failed', error }
      consecutiveTransientFailures = temporaryRpcFailure(error) ? consecutiveTransientFailures + 1 : 0
    }
    outcomes.push(outcome)
    options?.onOutcome?.(outcome)
    if (
      outcome.status === 'failed' &&
      (consecutiveTransientFailures >= maxConsecutiveTransientFailures ||
        isCourseJsonSessionFailure(outcome.error) ||
        temporaryUploadFailure(outcome.error) ||
        courseJsonContext(outcome.error).status === 429 ||
        (outcome.error instanceof Error && outcome.error.message === 'offline'))
    )
      break
  }
  return outcomes
}
