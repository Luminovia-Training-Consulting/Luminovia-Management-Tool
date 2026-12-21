import { z } from 'zod'
import type { CompanyContext } from './company-directory'
import { companyLimit } from './company-directory'
import { membershipCompanies } from './company-contracts'
import { planCompanies } from './course-planning'
import { assertCurrent } from './portal-setup'
import { uploadDocument } from './document-upload'
import { prepareCourseJsonImport } from '../../shared/courses/prepare'
import { courseJsonFailure } from '../../shared/courses/course-json-context'
import {
  courseJsonMatchResults,
  type CourseJsonExistingCandidate,
} from '../../shared/courses/course-json-batch-existing'
import type { CourseJsonBatchAttempt } from '../../shared/courses/course-json-batch'
import type { CourseJsonImportResult } from '../../shared/courses/course-json-import-review'
import {
  companyCourseJsonRejection,
  companyCourseJsonImportReceiptSchema,
  courseJsonImportPayloadSchema,
  courseJsonImportReceiptSchema,
  courseJsonPublicationIssue,
  decodeCourseJsonBytes,
  isCourseJsonJobFile,
  type CourseJsonMaterial,
} from '../../shared/courses/course-json-package'

export type ExchangeScope = 'staff' | 'company'
export type ExchangeContext = CompanyContext & {
  config: { supabaseUrl: string; supabasePublishableKey: string }
}
type Endpoint =
  | 'session_directory'
  | 'document_index'
  | 'course_json_batch_existing'
  | 'course_json_export'
  | 'import_course_json_batch_item'
  | 'company_import_course_json_batch_item'
  | 'course_library'
export async function exchangeRpc(
  ctx: ExchangeContext,
  name: Endpoint,
  args: Record<string, unknown>,
  internal = false,
) {
  const { client, session, signal } = ctx
  signal.throwIfAborted()
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const request = client.rpc(name, args).setHeader('Authorization', 'Bearer ' + session.access_token)
  if (internal) request.setHeader('X-Luminovia-Exchange', 'internal-eur-v1')
  const { data, error, status } = await request.abortSignal(signal)
  signal.throwIfAborted()
  if (error) courseJsonFailure(error, { status })
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data as unknown
}

export async function exchangeAccess(ctx: ExchangeContext) {
  const roles = z.array(z.string()).parse(
    await exchangeRpc(ctx, 'session_directory', {
      p_lookup: 'roles',
      user: ctx.session.user.id,
    }),
  )
  const staff =
    roles.some((r) => r === 'management' || r === 'admin') && ctx.permissions.includes('courses.manage')
  if (staff) {
    const companies: { id: string; name: string }[] = []
    let after: string | undefined
    for (;;) {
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
export async function reviewDestination(ctx: ExchangeContext, items: CourseJsonExistingCandidate[]) {
  if (!items.length) return {}
  const expected = new Set(items.map((item) => item.key))
  if (expected.size !== items.length) throw new Error('duplicate_candidate')
  const records = courseJsonMatchResults.parse(
    await exchangeRpc(ctx, 'course_json_batch_existing', { p_items: items }),
  )
  if (Object.keys(records).some((key) => !expected.has(key))) throw new Error('unknown_candidate')
  return records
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
  const file = new File([decodeCourseJsonBytes(item)], item.name.normalize('NFC').trim(), {
    type: item.mime_type,
  })
  const doc = await uploadDocument(
    client,
    session,
    config,
    { scope: 'personal', kind: 'material' },
    file,
    clientId,
    signal,
  ).catch((error) => {
    const status =
      error instanceof Error && /^HTTP [1-5]\d\d$/.test(error.message)
        ? Number(error.message.slice(-3))
        : undefined
    return courseJsonFailure(error, { step: 'upload', status })
  })
  return doc.current_version_id
}
export async function importReviewed(
  ctx: ExchangeContext,
  scope: ExchangeScope,
  attempt: CourseJsonBatchAttempt,
): Promise<CourseJsonImportResult> {
  const { packageData, organisationId, requestId, createCopy, publish, assign } = attempt
  if (scope === 'company') {
    if (publish || assign || attempt.existingJobId || companyCourseJsonRejection(packageData))
      throw new Error('company_course_json_package')
    const result = await exchangeRpc(ctx, 'company_import_course_json_batch_item', {
      p_request_id: z.uuid().parse(requestId),
      p_organisation_id: z.uuid().parse(organisationId),
      p_payload: courseJsonImportPayloadSchema.parse({
        ...packageData,
        materials: [],
      }),
      p_create_copy: !!createCopy,
    })
    return companyCourseJsonImportReceiptSchema.parse(result)
  }
  if (
    !ctx.permissions.includes('courses.manage') ||
    (packageData.offer && !ctx.permissions.includes('jobs.manage'))
  )
    throw Object.assign(new Error('denied'), { code: '42501' })
  if (publish && courseJsonPublicationIssue(packageData))
    throw new Error('course_json_publication_incomplete')
  const args = await prepareCourseJsonImport({ ...attempt, signal: ctx.signal }, (file, key) =>
    stageMaterial(ctx, file, key),
  )
  const internal = !!(
    args.p_publish &&
    args.p_payload.offer?.internal_customer_price &&
    args.p_payload.offer.assignee
  )
  const result = await exchangeRpc(
    ctx,
    'import_course_json_batch_item',
    { ...args, p_create_copy: !!createCopy },
    internal,
  )
  const receipt = courseJsonImportReceiptSchema.parse(result)
  if (receipt.published !== publish || (!receipt.template_id && !receipt.job_id))
    throw new Error('course_json_receipt_mismatch')
  return receipt
}
