import { z } from 'zod'
import type { CompanyContext } from './company-directory'
import { companyLimit } from './company-directory'
import { membershipCompanies } from './company-contracts'
import { planCompanies } from './course-planning'
import { uploadDocument } from './document-upload'
import { prepareCourseJsonImport } from '../../shared/courses/prepare'
import {
  courseJsonFailure,
  courseJsonUploadFailure,
  temporaryRpcFailure,
} from '../../shared/courses/course-json-context'
import {
  courseJsonMatchResults,
  type CourseJsonExistingCandidate,
  type CourseJsonExistingMatch,
} from '../../shared/courses/course-json-batch-existing'
import type { CourseJsonBatchAttempt } from '../../shared/courses/course-json-batch'
import type { CourseJsonImportResult } from '../../shared/courses/course-json-import-review'
import { withReadRetry } from './read-retry'
import { isAuthTokenError, resolveCurrentSession, type NativeRpcArgs, type NativeRpcName } from './scoped-rpc'
import {
  companyCourseJsonRejection,
  companyCourseJsonImportReceiptSchema,
  courseJsonImportPayloadSchema,
  courseJsonImportReceiptSchema,
  courseJsonNeedsMeeting,
  courseJsonPublicationIssue,
  courseJsonSha256,
  decodeCourseJsonBytes,
  isCourseJsonJobFile,
  type CourseJsonMaterial,
} from '../../shared/courses/course-json-package'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'

const MATCH_CHUNK_SIZE = 25
const MATCH_RETRY_DELAYS_MS = [400, 1200, 2500] as const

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

export type ExchangeScope = 'staff' | 'company'
export type ExchangeContext = CompanyContext & {
  config: { supabaseUrl: string; supabasePublishableKey: string }
}
type Endpoint = Extract<
  NativeRpcName,
  | 'session_directory'
  | 'document_index'
  | 'course_json_batch_existing'
  | 'course_json_lecturer_candidates'
  | 'course_json_marketplace_lecturer_candidates'
  | 'course_json_export'
  | 'import_course_json_batch_item'
  | 'company_import_course_json_batch_item'
  | 'course_library'
  | 'set_course_meeting_link'
  | 'set_course_company_platform'
  | 'job_lifecycle'
  | 'manage_job_offer'
  | 'manual_assignment_candidates'
  | 'manual_assign_job'
>
const MAX_COMPANY_PAGES = 10
const RPC_TIMEOUT_MS = 30_000

const stepLifecycleSchema = z.object({ version: z.number().int().positive() })
const stepCandidateSchema = z.array(
  z.object({
    id: z.uuid(),
    name: z.string(),
    eligibility: z.string(),
    terms_version: z.number().int().positive(),
  }),
)

async function deriveExchangeStepId(requestId: string, purpose: string): Promise<string> {
  const bytes = new TextEncoder().encode(`luminovia-course-exchange-step-v1:${requestId}:${purpose}`)
  const digest = await courseJsonSha256(bytes)
  const variant = ((parseInt(digest.charAt(16), 16) & 3) | 8).toString(16)
  return `${digest.slice(0, 8)}-${digest.slice(8, 12)}-8${digest.slice(13, 16)}-${variant}${digest.slice(17, 20)}-${digest.slice(20, 32)}`
}

export const exchangeLecturerCandidateSchema = z.strictObject({
  id: z.uuid(),
  display_name: z.string().trim().min(1).max(200),
})
export type ExchangeLecturerCandidate = z.infer<typeof exchangeLecturerCandidateSchema>
const lecturerCandidatesSchema = z.array(exchangeLecturerCandidateSchema)

export async function exchangeRpc<K extends Endpoint>(
  ctx: ExchangeContext,
  name: K,
  args: NativeRpcArgs<K>,
  internal = false,
): Promise<unknown> {
  const { client, session, signal } = ctx
  signal.throwIfAborted()
  const requestSignal = abortSignalAny([signal, abortSignalTimeout(RPC_TIMEOUT_MS)])
  let activeSession = (await resolveCurrentSession(client, session)).session
  requestSignal.throwIfAborted()
  let tokenRetried = false
  for (;;) {
    const request = client.rpc(name, args).setHeader('Authorization', 'Bearer ' + activeSession.access_token)
    if (internal) request.setHeader('X-Luminovia-Exchange', 'internal-eur-v1')
    const { data, error, status } = await request.abortSignal(requestSignal)
    requestSignal.throwIfAborted()
    if (error) {
      if (!tokenRetried && isAuthTokenError(error, status)) {
        const resolved = await resolveCurrentSession(client, activeSession)
        requestSignal.throwIfAborted()
        if (resolved.rotated) {
          activeSession = resolved.session
          tokenRetried = true
          continue
        }
      }
      courseJsonFailure(error, { status })
    }
    await resolveCurrentSession(client, activeSession)
    requestSignal.throwIfAborted()
    return data as unknown
  }
}

export async function exchangeAccess(ctx: ExchangeContext) {
  const roles = z.array(z.string()).parse(
    await exchangeRpc(ctx, 'session_directory', {
      p_lookup: 'roles',
      user: ctx.session.user.id,
    }),
  )
  const staff =
    roles.some((r) => r === 'management' || r === 'admin' || r === 'owner') &&
    ctx.permissions.includes('courses.manage')
  if (staff) {
    const companies: { id: string; name: string }[] = []
    let after: string | undefined
    for (let page = 0; page < MAX_COMPANY_PAGES; page++) {
      const rows = await planCompanies(ctx, after)
      companies.push(...rows.filter((r) => !r.archived_at).map(({ id, name }) => ({ id, name })))
      if (rows.length < companyLimit) break
      after = rows.at(-1)?.id
    }
    return {
      scope: 'staff' as const,
      companies,
      offers: ctx.permissions.includes('jobs.manage'),
    }
  }
  if (roles.includes('client')) {
    const companies = await membershipCompanies(ctx)
    if (companies.length) return { scope: 'company' as const, companies, offers: false }
  }
  throw Object.assign(new Error('denied'), { code: '42501' })
}

// Only public scheduling fields and a title go into the read-only match check.
export async function reviewDestination(
  ctx: ExchangeContext,
  items: CourseJsonExistingCandidate[],
  retryDelaysMs: readonly number[] = MATCH_RETRY_DELAYS_MS,
) {
  if (!items.length) return {}
  const expected = new Set(items.map((item) => item.key))
  if (expected.size !== items.length) throw new Error('duplicate_candidate')
  const merged: Record<string, CourseJsonExistingMatch[]> = {}
  for (let offset = 0; offset < items.length; offset += MATCH_CHUNK_SIZE) {
    const chunk = items.slice(offset, offset + MATCH_CHUNK_SIZE)
    const chunkExpected = new Set(chunk.map((item) => item.key))
    let records: Record<string, CourseJsonExistingMatch[]>
    for (let attempt = 0; ; attempt++) {
      try {
        records = courseJsonMatchResults.parse(
          await exchangeRpc(ctx, 'course_json_batch_existing', { p_items: chunk }),
        )
        break
      } catch (error) {
        ctx.signal.throwIfAborted()
        const delay = retryDelaysMs[attempt]
        if (delay === undefined || !temporaryRpcFailure(error)) throw error
        await sleepWithSignal(delay, ctx.signal)
      }
    }
    for (const [key, value] of Object.entries(records)) {
      if (!expected.has(key) || !chunkExpected.has(key)) throw new Error('unknown_candidate')
      if (Object.hasOwn(merged, key)) throw new Error('duplicate_candidate')
      merged[key] = value
    }
  }
  return merged
}

export async function listLecturerCandidates(
  ctx: ExchangeContext,
  input: {
    rosterOrganisationIds: string[]
    marketplaceOrganisationIds: string[]
    search?: string
    limit?: number
  },
): Promise<ExchangeLecturerCandidate[]> {
  const args: NativeRpcArgs<'course_json_lecturer_candidates'> = {
    p_roster_organisation_ids: [...new Set(input.rosterOrganisationIds)],
    p_marketplace_organisation_ids: [...new Set(input.marketplaceOrganisationIds)],
    ...(input.search !== undefined ? { p_search: input.search.trim().slice(0, 120) } : {}),
    ...(input.limit !== undefined ? { p_limit: Math.min(50, Math.max(1, Math.trunc(input.limit))) } : {}),
  }
  return lecturerCandidatesSchema.parse(
    await withReadRetry(() => exchangeRpc(ctx, 'course_json_lecturer_candidates', args), {
      signal: ctx.signal,
    }),
  )
}

export async function listMarketplaceLecturerCandidates(
  ctx: ExchangeContext,
  input: {
    organisationIds?: string[]
    search?: string
    limit?: number
  } = {},
): Promise<ExchangeLecturerCandidate[]> {
  const args: NativeRpcArgs<'course_json_marketplace_lecturer_candidates'> = {
    ...(input.organisationIds ? { p_organisation_ids: [...new Set(input.organisationIds)] } : {}),
    ...(input.search !== undefined ? { p_search: input.search.trim().slice(0, 120) } : {}),
    ...(input.limit !== undefined ? { p_limit: Math.min(50, Math.max(1, Math.trunc(input.limit))) } : {}),
  }
  return lecturerCandidatesSchema.parse(
    await withReadRetry(() => exchangeRpc(ctx, 'course_json_marketplace_lecturer_candidates', args), {
      signal: ctx.signal,
    }),
  )
}
async function stageMaterial(ctx: ExchangeContext, item: CourseJsonMaterial, clientId: string) {
  const { session, client, config, signal } = ctx
  if (isCourseJsonJobFile(item.audience)) {
    const existing = await exchangeRpc(ctx, 'document_index', {
      p_lookup: 'retry',
      owner: session.user.id,
      client: clientId,
      scope: item.audience,
    }).catch((error) => courseJsonFailure(error, { step: 'lookup' }))
    const version = z.uuid().nullable().parse(existing)
    if (version) return version
  }
  const activeSession = (await resolveCurrentSession(client, session)).session
  const file = new File([decodeCourseJsonBytes(item)], item.name.normalize('NFC').trim(), {
    type: item.mime_type,
  })
  const doc = await uploadDocument(
    client,
    activeSession,
    config,
    { scope: 'personal', kind: 'material' },
    file,
    clientId,
    signal,
  ).catch((error) => courseJsonUploadFailure(error, signal))
  return doc.current_version_id
}
export async function importReviewed(
  ctx: ExchangeContext,
  scope: ExchangeScope,
  attempt: CourseJsonBatchAttempt,
): Promise<CourseJsonImportResult> {
  const {
    packageData,
    organisationId,
    requestId,
    createCopy,
    publish,
    assign,
    templateOnly,
    meetingLink,
    assigneeId,
  } = attempt
  if (scope === 'company') {
    if (publish || assign || attempt.existingJobId || companyCourseJsonRejection(packageData))
      throw new Error('company_course_json_package')
    const result = await exchangeRpc(ctx, 'company_import_course_json_batch_item', {
      p_request_id: z.uuid().parse(requestId),
      p_organisation_id: z.uuid().parse(organisationId),
      // Generated CourseJsonPackage marks optional draft fields required for the internal-eur-v1 variant;
      // keep the exact Zod-validated payload on the wire without fabricating omitted fields.
      p_payload: courseJsonImportPayloadSchema.parse({
        ...packageData,
        materials: [],
      }) as unknown as NativeRpcArgs<'company_import_course_json_batch_item'>['p_payload'],
      p_create_copy: !!createCopy,
    })
    return companyCourseJsonImportReceiptSchema.parse(result)
  }
  if (
    !ctx.permissions.includes('courses.manage') ||
    (packageData.offer && !ctx.permissions.includes('jobs.manage'))
  )
    throw Object.assign(new Error('denied'), { code: '42501' })
  const twoStepMeeting = Boolean(
    !templateOnly && publish && meetingLink && packageData.run && courseJsonNeedsMeeting(packageData.run),
  )
  const pubIssue = courseJsonPublicationIssue(packageData)
  if (publish && pubIssue && !(twoStepMeeting && pubIssue === 'publishNeedsMeeting'))
    throw new Error('course_json_publication_incomplete')
  const step1Package =
    twoStepMeeting && packageData.offer
      ? { ...packageData, offer: { ...packageData.offer, publication: 'draft' as const } }
      : packageData
  const args = await prepareCourseJsonImport(
    {
      ...attempt,
      packageData: step1Package,
      publish: twoStepMeeting ? false : publish,
      assign: twoStepMeeting ? false : assign,
      synthesizeOffer: twoStepMeeting ? false : attempt.synthesizeOffer,
      signal: ctx.signal,
    },
    (file, key) => stageMaterial(ctx, file, key),
  )
  const internal = !!(
    !twoStepMeeting &&
    args.p_publish &&
    args.p_payload.offer?.internal_customer_price &&
    args.p_payload.offer.assignee
  )
  const result = await exchangeRpc(
    ctx,
    'import_course_json_batch_item',
    {
      ...args,
      p_payload: args.p_payload as unknown as NativeRpcArgs<'import_course_json_batch_item'>['p_payload'],
      p_create_copy: !!createCopy,
    },
    internal,
  )
  const receipt = courseJsonImportReceiptSchema.parse(result)
  if (!twoStepMeeting) {
    if (receipt.published !== publish || (!receipt.template_id && !receipt.job_id))
      throw new Error('course_json_receipt_mismatch')
    return receipt
  }
  if (!receipt.course_run_id || !receipt.job_id) throw new Error('course_json_receipt_mismatch')
  if (meetingLink?.companyPlatform) {
    await exchangeRpc(ctx, 'set_course_company_platform', {
      p_run_id: receipt.course_run_id,
      p_expected_version: 0,
    }).catch((error) => {
      if ((error as { status?: number } | null)?.status !== 409) throw error
    })
  } else if (meetingLink?.url) {
    await exchangeRpc(ctx, 'set_course_meeting_link', {
      p_run_id: receipt.course_run_id,
      p_url: meetingLink.url,
      p_expected_version: 0,
    }).catch((error) => {
      if ((error as { status?: number } | null)?.status !== 409) throw error
    })
  }
  const lifecycle = stepLifecycleSchema.parse(
    await exchangeRpc(ctx, 'job_lifecycle', { p_job_id: receipt.job_id }),
  )
  await exchangeRpc(ctx, 'manage_job_offer', {
    p_job_id: receipt.job_id,
    p_action: 'published',
    p_expected_version: lifecycle.version,
    p_request_id: await deriveExchangeStepId(requestId, 'publish'),
    p_payload: {},
  })
  if (assign) {
    const targetName = packageData.offer?.assignee?.display_name ?? ''
    const nextLifecycle = stepLifecycleSchema.parse(
      await exchangeRpc(ctx, 'job_lifecycle', { p_job_id: receipt.job_id }),
    )
    const candidates = stepCandidateSchema.parse(
      await exchangeRpc(ctx, 'manual_assignment_candidates', {
        p_job_id: receipt.job_id,
        p_search: targetName,
      }),
    )
    const chosen = assigneeId
      ? candidates.find((item) => item.id === assigneeId)
      : candidates.find((item) => item.name.trim() === targetName.trim())
    if (!chosen || chosen.eligibility !== 'eligible') {
      throw new Error('course_json_assignment_failed')
    }
    await exchangeRpc(ctx, 'manual_assign_job', {
      p_job_id: receipt.job_id,
      p_lecturer_id: chosen.id,
      p_terms_version: chosen.terms_version,
      p_expected_job_version: nextLifecycle.version,
      p_request_id: await deriveExchangeStepId(requestId, 'assign'),
    })
  }
  return { ...receipt, published: true }
}
