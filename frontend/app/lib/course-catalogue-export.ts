/** Role-isolated filtering and fresh-authorized multi-course JSON catalogue export. */
import { z } from 'zod'
import { classifyCourseOffer, type CourseOfferGroup } from '../../shared/courses/course-offer-status'
import {
  courseJsonExportResponseSchema,
  courseJsonLocationSchema,
  courseJsonPackageSchema,
  maximumTotalMaterialBytes,
  type CourseJsonPackage,
} from '../../shared/courses/course-json-package'
import { exportMaterials } from '../../shared/courses/export-materials'
import { getCourseJsonRejection } from '../../shared/courses/course-json-import-review'
import { membershipCompanies } from './company-contracts'
import { planCompanies } from './course-planning'
import { companyLimit } from './company-directory'
import { coursePageSize, courseTitle, type CourseSummary } from './course-library'
import { templateLimit, templateName, type CourseTemplate } from './template-library'
import { readCourseResource, readDocument } from './document-download'
import { saveJson } from './exchange-export'
import { assertCurrent } from './portal-setup'
import type { CourseJsonExportInput } from '../../shared/generated/rust'
import type { ExchangeContext } from './course-exchange'
import type { NativeRpcArgs, NativeRpcName } from './scoped-rpc'

export type { CourseJsonExportInput }

const id = z.uuid()
const instant = z.iso.datetime({ offset: true })

export type CourseCatalogueExportRole = 'management' | 'company' | 'lecturer' | 'mixed'

export type CourseCatalogueStatusFilter =
  'all' | 'allWithArchived' | 'draft' | 'published' | 'openOffer' | 'filledOffer' | 'archived'

export type CourseCatalogueExportFilters = {
  selectionMode: 'filtered' | 'manual'
  status: CourseCatalogueStatusFilter
  companyId: string
  search: string
  includeCourses: boolean
  includeTemplates: boolean
  includeOffers: boolean
  includeAssignee: boolean
  includeBudget: boolean
  includeMaterials: boolean
  selectedRunIds: string[]
  selectedTemplateIds: string[]
}

export type CatalogueCourseJob = CourseSummary['jobs'][number] & {
  own_claim?: { lecturer_id: string }[]
}

export type CatalogueCourseRow = Omit<CourseSummary, 'jobs'> & {
  jobs: CatalogueCourseJob[]
}

export type CatalogueScope = {
  role: CourseCatalogueExportRole
  actor: string
  canPrepareOffers: boolean
  allowedCompanies: { id: string; name: string }[]
  runs: CatalogueCourseRow[]
  templates: CourseTemplate[]
}

export type CourseCatalogueExportResult = {
  courseCount: number
  templateCount: number
  skippedCount: number
  filename: string
}

const catalogueRunSchema = z.object({
  id,
  template_id: id.nullish(),
  organisation_id: id.nullish(),
  created_at: instant,
  archived_at: instant.nullable(),
  published: z.boolean(),
  time_zone: z.string().nullable(),
  venue: z.string().nullable(),
  delivery_type: z.enum(['online', 'onsite']).nullable(),
  teaching_language: z.string().nullable(),
  creation_origin: z.string().nullish(),
  own_lecturers_only: z.boolean().optional(),
  organisations: z.object({ name: z.string() }).nullable(),
  course_sessions: z.array(z.object({ id, starts_at: instant, ends_at: instant })),
  jobs: z.array(
    z.object({
      id,
      title: z.string(),
      status: z.string(),
      company_internal: z.boolean(),
      capacity: z.number().int().positive().optional(),
      claim_deadline: instant.nullish(),
      first_session: z.array(z.object({ starts_at: instant })).optional(),
      own_claim: z.array(z.object({ lecturer_id: id })).optional(),
      job_claims: z
        .array(
          z.object({
            status: z.literal('confirmed'),
            lecturer_id: id.optional(),
            profiles: z.object({ display_name: z.string() }).nullable(),
          }),
        )
        .optional(),
    }),
  ),
  course_template_summary: z
    .object({
      title: z.string().nullable(),
      description: z.string().nullable(),
      syllabus: z.string().nullable().optional(),
      prerequisites: z.string().nullable().optional(),
      exam_required: z.boolean(),
    })
    .nullable(),
})

const catalogueTemplateSchema = z.object({
  id,
  title: z.string().nullable(),
  description: z.string().nullable(),
  syllabus: z.string().nullable(),
  prerequisites: z.string().nullable(),
  exam_required: z.boolean(),
  archived_at: instant.nullable(),
  owner_organisation_id: id.nullable(),
  building_block_id: id.nullable(),
  building_block_source_id: id.nullable(),
  course_template_topics: z.array(z.object({ topic_id: id })),
})

const lecturerCheckSchema = z.array(
  z.object({
    id,
    archived_at: instant.nullable(),
    jobs: z.array(
      z.object({
        id,
        own_claim: z.array(z.object({ lecturer_id: id })).default([]),
      }),
    ),
  }),
)

const lecturerWorkspaceInputSchema = z.object({
  id,
  title: z.string(),
  description: z.string().nullable().default(''),
  syllabus: z.string().nullable().default(''),
  time_zone: z.string(),
  delivery_type: z.enum(['online', 'onsite']),
  venue: z.string().nullable().optional(),
  ended: z.boolean(),
  sessions: z.array(z.object({ starts_at: z.string(), ends_at: z.string() })),
})

const lecturerCourseViewSchema = z.strictObject({
  id,
  title: z.string(),
  description: z.string(),
  syllabus: z.string(),
  time_zone: z.string(),
  delivery_type: z.enum(['online', 'onsite']),
  venue: z.string().optional(),
  ended: z.boolean(),
  sessions: z.array(z.strictObject({ starts_at: z.string(), ends_at: z.string() })),
})

const exportedOfferSchema = z.strictObject({
  job_id: id,
  title: z.string(),
  status: z.string(),
  company_internal: z.boolean().optional(),
  export_note: z.enum(['splitScheduleExport', 'companyPricingExport']).optional(),
  package: courseJsonPackageSchema.optional(),
})

const exportedDraftRunSchema = z.strictObject({
  course: courseJsonPackageSchema.shape.course,
  run: z.strictObject({
    time_zone: z.string(),
    delivery_type: z.enum(['online', 'onsite']),
    venue: courseJsonLocationSchema.optional(),
    teaching_language: z.enum(['de', 'en']).nullable().optional(),
    exam_required: z.boolean().optional(),
    sessions: z.array(z.never()).max(0),
  }),
  linked_jobs: z
    .array(
      z.strictObject({
        id,
        title: z.string(),
        status: z.string(),
        company_internal: z.boolean().optional(),
      }),
    )
    .optional(),
})

const exportedManagementCourseSchema = z.strictObject({
  kind: z.literal('course_run'),
  id,
  template_id: id.nullable(),
  organisation_id: id.nullable(),
  organisation_name: z.string().nullable(),
  status: z.enum(['draft', 'published', 'archived']),
  offer_status: z.enum(['noOffer', 'draftOffer', 'openOffer', 'filledOffer', 'closedOffer', 'archivedRun']),
  scheduled: z.boolean(),
  package: courseJsonPackageSchema.optional(),
  draft: exportedDraftRunSchema.optional(),
  offers: z.array(exportedOfferSchema).optional(),
})

const exportedCompanyCourseSchema = z.strictObject({
  kind: z.literal('course_run'),
  id,
  organisation_name: z.string(),
  scheduled: z.boolean(),
  package: courseJsonPackageSchema.optional(),
  draft: exportedDraftRunSchema.omit({ linked_jobs: true }).optional(),
})

const exportedLecturerCourseSchema = z.strictObject({
  kind: z.literal('course_view'),
  id,
  view: lecturerCourseViewSchema,
})

const exportedTemplateSchema = z.strictObject({
  kind: z.literal('course_template'),
  id,
  archived: z.boolean().optional(),
  package: courseJsonPackageSchema,
})

export const courseCatalogueExportDocumentSchema = z.strictObject({
  format: z.literal('luminovia.course.export'),
  version: z.literal(1),
  exported_at: instant,
  scope: z.enum(['management', 'company', 'lecturer', 'mixed']),
  filters: z.strictObject({
    selection_mode: z.enum(['filtered', 'manual']),
    status: z.enum(['all', 'allWithArchived', 'draft', 'published', 'openOffer', 'filledOffer', 'archived']),
    company_id: z.string().nullable(),
    search: z.string().nullable(),
  }),
  options: z.strictObject({
    include_courses: z.boolean(),
    include_templates: z.boolean(),
    include_offers: z.boolean(),
    include_assignee: z.boolean(),
    include_budget: z.boolean(),
    include_materials: z.boolean(),
  }),
  summary: z.strictObject({
    course_count: z.number().int().nonnegative(),
    template_count: z.number().int().nonnegative(),
    skipped_count: z.number().int().nonnegative(),
  }),
  courses: z.array(
    z.union([exportedManagementCourseSchema, exportedCompanyCourseSchema, exportedLecturerCourseSchema]),
  ),
  templates: z.array(exportedTemplateSchema),
})

export type CourseCatalogueExportDocument = z.infer<typeof courseCatalogueExportDocumentSchema>

const MAX_CATALOGUE_PAGES = 10

function deniedError() {
  return Object.assign(new Error('denied'), { code: '42501' })
}

function fold(value: string) {
  return value.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replaceAll('ß', 'ss')
}

function safeVenue(value: string | null | undefined, delivery: 'online' | 'onsite') {
  if (delivery !== 'onsite' || !value?.trim()) return undefined
  const parsed = courseJsonLocationSchema.safeParse(value.trim())
  return parsed.success ? parsed.data : undefined
}

function sanitizeFilename(value: string) {
  return value
    .replace(/[\\/:*?"<>|\p{Cc}\u202a-\u202e\u2066-\u2069]/gu, '-')
    .trim()
    .slice(0, 80)
}

function runState(row: CatalogueCourseRow): 'draft' | 'published' | 'archived' {
  if (row.archived_at) return 'archived'
  return row.published ? 'published' : 'draft'
}

export function hasOwnConfirmedClaim(run: CatalogueCourseRow, actor: string) {
  return run.jobs.some(
    (job) =>
      job.own_claim?.some((claim) => claim.lecturer_id === actor) ||
      job.job_claims?.some((claim) => claim.status === 'confirmed' && claim.lecturer_id === actor),
  )
}

export function assertCleanCompanyPackage(pkg: CourseJsonPackage): CourseJsonPackage {
  if (pkg.offer || pkg.course.planning_budget || pkg.materials?.length) {
    throw new Error('company_export_leak')
  }
  return pkg
}

const RPC_TIMEOUT_MS = 30_000

function rpcCall<K extends NativeRpcName>(
  ctx: ExchangeContext,
  name: K,
  args: NativeRpcArgs<K>,
): Promise<unknown>
async function rpcCall(ctx: ExchangeContext, name: string, args: Record<string, unknown>): Promise<unknown> {
  const { client, session, signal } = ctx
  signal.throwIfAborted()
  const requestSignal = AbortSignal.any([signal, AbortSignal.timeout(RPC_TIMEOUT_MS)])
  await assertCurrent(client, session)
  requestSignal.throwIfAborted()
  const { data, error } = await client
    .rpc(name, args)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(requestSignal)
  requestSignal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
  requestSignal.throwIfAborted()
  return data
}

export function defaultCatalogueExportFilters(): CourseCatalogueExportFilters {
  return {
    selectionMode: 'filtered',
    status: 'all',
    companyId: '',
    search: '',
    includeCourses: true,
    includeTemplates: false,
    includeOffers: false,
    includeAssignee: false,
    includeBudget: false,
    includeMaterials: false,
    selectedRunIds: [],
    selectedTemplateIds: [],
  }
}

export function normalizeExportOptions(
  role: CourseCatalogueExportRole,
  canPrepareOffers: boolean,
  filters: CourseCatalogueExportFilters,
) {
  const management = role === 'management'
  return {
    includeCourses: filters.includeCourses,
    includeTemplates: role === 'lecturer' ? false : filters.includeTemplates,
    includeOffers: management && canPrepareOffers ? filters.includeOffers : false,
    includeAssignee:
      management && canPrepareOffers && filters.includeOffers ? filters.includeAssignee : false,
    includeBudget: management ? filters.includeBudget : false,
    includeMaterials: management ? filters.includeMaterials : false,
    companyId: role === 'lecturer' ? '' : filters.companyId,
    status: management
      ? filters.status
      : filters.status === 'allWithArchived' || filters.status === 'archived'
        ? ('all' as const)
        : filters.status,
  }
}

export async function resolveCatalogueExportRole(ctx: ExchangeContext) {
  const roles = z.array(z.string()).parse(
    await rpcCall(ctx, 'session_directory', {
      p_lookup: 'roles',
      user: ctx.session.user.id,
    }),
  )
  const isManagement =
    roles.some((r) => r === 'admin' || r === 'owner' || r === 'management') &&
    ctx.permissions.includes('courses.manage')
  if (isManagement) {
    const companies: { id: string; name: string }[] = []
    let after: string | undefined
    for (let page = 0; page < MAX_CATALOGUE_PAGES; page++) {
      const rows = await planCompanies(ctx, after)
      companies.push(
        ...rows.filter((row) => !row.archived_at).map(({ id: orgId, name }) => ({ id: orgId, name })),
      )
      if (rows.length < companyLimit) break
      after = rows.at(-1)?.id
    }
    return {
      role: 'management' as const,
      allowedCompanies: companies,
      canPrepareOffers: ctx.permissions.includes('jobs.manage'),
    }
  }
  const hasLecturer = roles.some((r) => r === 'lecturer' || r === 'senior_lecturer')
  const allowedCompanies = roles.includes('client') ? await membershipCompanies(ctx) : []
  const hasCompany = allowedCompanies.length > 0
  if (hasCompany && hasLecturer) return { role: 'mixed' as const, allowedCompanies, canPrepareOffers: false }
  if (hasCompany) return { role: 'company' as const, allowedCompanies, canPrepareOffers: false }
  if (hasLecturer) return { role: 'lecturer' as const, allowedCompanies: [], canPrepareOffers: false }
  throw deniedError()
}

async function loadRunsSlice(
  ctx: ExchangeContext,
  options: { company?: string; assignments: boolean; own: boolean },
) {
  const rows: CatalogueCourseRow[] = []
  let before: { at: string; id: string } | undefined
  for (let page = 0; page < MAX_CATALOGUE_PAGES; page++) {
    const raw = await rpcCall(ctx, 'course_library', {
      p_lookup: 'runs',
      actor: ctx.session.user.id,
      company: options.company ?? null,
      run: null,
      before_at: before?.at ?? null,
      before_id: before?.id ?? null,
      assignments: options.assignments,
      metadata: true,
      own: options.own,
      internal: false,
    })
    const parsed = z.array(catalogueRunSchema).max(coursePageSize).parse(raw)
    rows.push(...parsed)
    if (parsed.length < coursePageSize) break
    const last = parsed.at(-1)
    if (!last) break
    before = { at: last.created_at, id: last.id }
  }
  return rows
}

async function loadTemplatesSlice(ctx: ExchangeContext, company?: string) {
  const rows: CourseTemplate[] = []
  let after: string | undefined
  for (let page = 0; page < MAX_CATALOGUE_PAGES; page++) {
    const raw = await rpcCall(ctx, 'course_library', {
      p_lookup: 'templates',
      company: company ?? null,
      after: after ?? null,
    })
    const parsed = z.array(catalogueTemplateSchema).max(templateLimit).parse(raw)
    rows.push(...parsed)
    if (parsed.length < templateLimit) break
    after = parsed.at(-1)?.id
  }
  return rows
}

export async function loadCatalogueExportScope(ctx: ExchangeContext): Promise<CatalogueScope> {
  const { role, allowedCompanies, canPrepareOffers } = await resolveCatalogueExportRole(ctx)
  const runMap = new Map<string, CatalogueCourseRow>()
  const templateMap = new Map<string, CourseTemplate>()
  if (role === 'management') {
    const [runsList, templatesList] = await Promise.all([
      loadRunsSlice(ctx, { assignments: true, own: false }),
      loadTemplatesSlice(ctx),
    ])
    for (const row of runsList) runMap.set(row.id, row)
    for (const tpl of templatesList) templateMap.set(tpl.id, tpl)
  } else {
    const companyTasks =
      role === 'company' || role === 'mixed'
        ? allowedCompanies.map(async (org) => {
            const [orgRuns, orgTemplates] = await Promise.all([
              loadRunsSlice(ctx, { company: org.id, assignments: false, own: false }),
              loadTemplatesSlice(ctx, org.id),
            ])
            return { org, orgRuns, orgTemplates }
          })
        : []
    const lecturerTask =
      role === 'lecturer' || role === 'mixed'
        ? loadRunsSlice(ctx, { assignments: false, own: true })
        : Promise.resolve([])
    const [companyResults, lecturerRuns] = await Promise.all([Promise.all(companyTasks), lecturerTask])
    for (const { org, orgRuns, orgTemplates } of companyResults) {
      for (const row of orgRuns)
        if (!row.archived_at && row.organisation_id === org.id) runMap.set(row.id, row)
      for (const tpl of orgTemplates)
        if (!tpl.archived_at && tpl.owner_organisation_id === org.id) templateMap.set(tpl.id, tpl)
    }
    for (const row of lecturerRuns)
      if (!row.archived_at && hasOwnConfirmedClaim(row, ctx.session.user.id) && !runMap.has(row.id))
        runMap.set(row.id, row)
  }
  return {
    role,
    actor: ctx.session.user.id,
    canPrepareOffers,
    allowedCompanies,
    runs: [...runMap.values()],
    templates: [...templateMap.values()],
  }
}

export function filterCatalogueExportCandidates(
  scope: CatalogueScope,
  filters: CourseCatalogueExportFilters,
  now = Date.now(),
) {
  const effective = normalizeExportOptions(scope.role, scope.canPrepareOffers, filters)
  const allowedCompanySet = new Set(scope.allowedCompanies.map((org) => org.id))
  const effectiveCompany =
    effective.companyId && (scope.role === 'management' || allowedCompanySet.has(effective.companyId))
      ? effective.companyId
      : ''
  const selectedRuns = new Set(filters.selectedRunIds)
  const selectedTemplates = new Set(filters.selectedTemplateIds)
  const words = filters.search.trim() ? fold(filters.search.trim()).split(/\s+/) : []

  const runs = !effective.includeCourses
    ? []
    : scope.runs.filter((run) => {
        if (scope.role === 'company') {
          if (run.archived_at || !run.organisation_id || !allowedCompanySet.has(run.organisation_id))
            return false
        } else if (scope.role === 'lecturer') {
          if (run.archived_at || !hasOwnConfirmedClaim(run, scope.actor)) return false
        } else if (scope.role === 'mixed') {
          const ownCompany = !!run.organisation_id && allowedCompanySet.has(run.organisation_id)
          const ownClaim = hasOwnConfirmedClaim(run, scope.actor)
          if (run.archived_at || (!ownCompany && !ownClaim)) return false
        }
        if (filters.selectionMode === 'manual') return selectedRuns.has(run.id)
        if (effectiveCompany && run.organisation_id !== effectiveCompany) return false
        const state = runState(run)
        const group: CourseOfferGroup = classifyCourseOffer(run, now)
        const matchesStatus =
          effective.status === 'allWithArchived'
            ? true
            : effective.status === 'all'
              ? state !== 'archived'
              : effective.status === 'archived'
                ? state === 'archived'
                : effective.status === 'draft'
                  ? state === 'draft'
                  : effective.status === 'published'
                    ? state === 'published'
                    : effective.status === 'openOffer'
                      ? group === 'openOffer'
                      : group === 'filledOffer'
        if (!matchesStatus) return false
        if (!words.length) return true
        const hay = fold([courseTitle(run as CourseSummary), run.organisations?.name, run.venue].join(' '))
        return words.every((word) => hay.includes(word))
      })

  const templates =
    !effective.includeTemplates || scope.role === 'lecturer'
      ? []
      : scope.templates.filter((tpl) => {
          if (scope.role !== 'management') {
            if (
              tpl.archived_at ||
              !tpl.owner_organisation_id ||
              !allowedCompanySet.has(tpl.owner_organisation_id)
            )
              return false
          }
          if (filters.selectionMode === 'manual') return selectedTemplates.has(tpl.id)
          if (effectiveCompany && tpl.owner_organisation_id !== effectiveCompany) return false
          if (effective.status === 'archived') return !!tpl.archived_at
          if (effective.status !== 'allWithArchived' && tpl.archived_at) return false
          if (!words.length) return true
          const hay = fold([templateName(tpl), tpl.description].join(' '))
          return words.every((word) => hay.includes(word))
        })

  return { runs, templates, effective, effectiveCompany }
}

function teachingLanguage(value: string | null): 'de' | 'en' | null {
  return value === 'de' || value === 'en' ? value : null
}

function companyCourseFromSummary(run: CatalogueCourseRow, orgName: string) {
  const delivery = run.delivery_type ?? 'online'
  const venue = safeVenue(run.venue, delivery)
  return {
    course: {
      title: courseTitle(run as CourseSummary),
      ...(run.course_template_summary?.description
        ? { description: run.course_template_summary.description }
        : {}),
      ...(run.course_template_summary?.exam_required !== undefined
        ? { exam_required: run.course_template_summary.exam_required }
        : {}),
    },
    run: {
      time_zone: run.time_zone || 'UTC',
      delivery_type: delivery,
      ...(venue ? { venue } : {}),
      teaching_language: teachingLanguage(run.teaching_language),
      sessions: [] as never[],
    },
    organisation_name: orgName,
  }
}

export async function executeCourseCatalogueExport(
  ctx: ExchangeContext,
  scope: CatalogueScope,
  filters: CourseCatalogueExportFilters,
  options?: { now?: number; onProgress?: (progress: { current: number; total: number }) => void },
): Promise<CourseCatalogueExportResult> {
  const now = options?.now ?? Date.now()
  const { runs, templates, effective, effectiveCompany } = filterCatalogueExportCandidates(
    scope,
    filters,
    now,
  )
  if (!runs.length && !templates.length) throw new Error('course_json_export_empty')

  const freshCompanies = new Map<string, { id: string; name: string }>()
  if (scope.role === 'company' || scope.role === 'mixed') {
    const allowedSet = new Set(scope.allowedCompanies.map((org) => org.id))
    for (const org of await membershipCompanies(ctx)) {
      if (allowedSet.has(org.id)) freshCompanies.set(org.id, { id: org.id, name: org.name })
    }
  } else if (scope.role === 'management') {
    for (const org of scope.allowedCompanies) freshCompanies.set(org.id, org)
  }

  let skippedCount = 0
  let remainingBytes = maximumTotalMaterialBytes
  let current = 0
  const total = runs.length + templates.length
  const courses: CourseCatalogueExportDocument['courses'] = []
  const exportedTemplates: CourseCatalogueExportDocument['templates'] = []

  const tick = () => {
    current++
    options?.onProgress?.({ current, total })
  }

  async function fetchManagementPkg(args: {
    templateId?: string | null
    runId?: string | null
    jobId?: string | null
    includeMaterials: boolean
    includeAssignee: boolean
  }) {
    const raw = await rpcCall(ctx, 'course_json_export', {
      p_template_id: args.templateId ?? null,
      p_run_id: args.runId ?? null,
      p_job_id: args.jobId ?? null,
      p_include_budget: effective.includeBudget,
      p_include_materials: args.includeMaterials,
      p_include_assignee: args.includeAssignee,
    })
    const { materials: manifest = [], ...rest } = courseJsonExportResponseSchema.parse(raw)
    const { materials, size } = await exportMaterials(
      manifest,
      args.includeMaterials,
      (source) =>
        source.kind === 'document'
          ? readDocument({ ...ctx, documentId: source.id, expectedVersionId: source.versionId })
          : readCourseResource({ ...ctx, resourceId: source.id, name: source.name, sha256: source.sha256 }),
      ctx.signal,
      remainingBytes,
    )
    remainingBytes -= size
    return courseJsonPackageSchema.parse({ ...rest, materials })
  }

  async function fetchCompanyRun(run: CatalogueCourseRow, org: { id: string; name: string }) {
    if (run.archived_at || run.course_sessions.length > 60) return null
    if (!run.course_sessions.length) {
      let baseCourse = companyCourseFromSummary(run, org.name)
      if (run.template_id) {
        try {
          const tplRaw = await rpcCall(ctx, 'course_library', {
            p_lookup: 'export',
            company: org.id,
            run: null,
            template: run.template_id,
          })
          const tplPkg = assertCleanCompanyPackage(courseJsonPackageSchema.parse(tplRaw))
          baseCourse = { ...baseCourse, course: tplPkg.course }
        } catch {
          // Keep safe summary fields when template is shared/unavailable for direct export.
        }
      }
      return {
        kind: 'course_run' as const,
        id: run.id,
        organisation_name: org.name,
        scheduled: false,
        draft: { course: baseCourse.course, run: baseCourse.run },
      }
    }
    try {
      const raw = await rpcCall(ctx, 'course_library', {
        p_lookup: 'export',
        company: org.id,
        run: run.id,
        template: null,
      })
      const pkg = assertCleanCompanyPackage(courseJsonPackageSchema.parse(raw))
      if (!pkg.run) return null
      return {
        kind: 'course_run' as const,
        id: run.id,
        organisation_name: org.name,
        scheduled: true,
        package: pkg,
      }
    } catch (error) {
      const code = (error as { code?: string })?.code
      if (code === '42501' || code === 'PGRST116') return null
      throw error
    }
  }

  async function fetchLecturerRun(runId: string) {
    const checkRaw = await rpcCall(ctx, 'course_library', {
      p_lookup: 'runs',
      actor: scope.actor,
      company: null,
      run: runId,
      before_at: null,
      before_id: null,
      assignments: false,
      metadata: false,
      own: true,
      internal: false,
    })
    const verified = lecturerCheckSchema.safeParse(checkRaw)
    const confirmed =
      verified.success &&
      verified.data.some(
        (row) =>
          row.id === runId &&
          !row.archived_at &&
          row.jobs.some((job) => job.own_claim.some((claim) => claim.lecturer_id === scope.actor)),
      )
    if (!confirmed) return null
    try {
      const raw = await rpcCall(ctx, 'course_workspace', {
        p_run_id: runId,
        p_projection: 'browser_compact',
      })
      const parsed = lecturerWorkspaceInputSchema.parse(raw)
      if (parsed.id !== runId) return null
      const venue = safeVenue(parsed.venue, parsed.delivery_type)
      return {
        kind: 'course_view' as const,
        id: parsed.id,
        view: lecturerCourseViewSchema.parse({
          id: parsed.id,
          title: parsed.title,
          description: parsed.description ?? '',
          syllabus: parsed.syllabus ?? '',
          time_zone: parsed.time_zone,
          delivery_type: parsed.delivery_type,
          ...(venue ? { venue } : {}),
          ended: parsed.ended,
          sessions: parsed.sessions.map((slot) => ({ starts_at: slot.starts_at, ends_at: slot.ends_at })),
        }),
      }
    } catch (error) {
      if ((error as { code?: string })?.code === '42501') return null
      throw error
    }
  }

  for (const run of runs) {
    ctx.signal.throwIfAborted()
    if (scope.role === 'management') {
      const activeJobs = run.jobs.filter((job) => job.status !== 'archived')
      const status = runState(run)
      const offerGroup = classifyCourseOffer(run, now)
      if (!run.course_sessions.length) {
        const delivery = run.delivery_type ?? 'online'
        const venue = safeVenue(run.venue, delivery)
        const courseData = run.template_id
          ? (
              await fetchManagementPkg({
                templateId: run.template_id,
                includeMaterials: false,
                includeAssignee: false,
              })
            ).course
          : companyCourseFromSummary(run, '').course
        courses.push({
          kind: 'course_run',
          id: run.id,
          template_id: run.template_id ?? null,
          organisation_id: run.organisation_id ?? null,
          organisation_name:
            (run.organisation_id ? freshCompanies.get(run.organisation_id)?.name : undefined) ??
            run.organisations?.name ??
            null,
          status,
          offer_status: offerGroup,
          scheduled: false,
          draft: {
            course: courseData,
            run: {
              time_zone: run.time_zone || 'UTC',
              delivery_type: delivery,
              ...(venue ? { venue } : {}),
              teaching_language: teachingLanguage(run.teaching_language),
              sessions: [],
            },
            linked_jobs: activeJobs.map((job) => ({
              id: job.id,
              title: job.title,
              status: job.status,
              company_internal: job.company_internal,
            })),
          },
        })
      } else {
        let offers: z.infer<typeof exportedOfferSchema>[] = []
        let runPkg: CourseJsonPackage
        if (effective.includeMaterials) {
          let embeddedMaterials = false
          if (effective.includeOffers) {
            for (const job of activeJobs) {
              try {
                const offerPkg = await fetchManagementPkg({
                  jobId: job.id,
                  includeMaterials: !embeddedMaterials,
                  includeAssignee: effective.includeAssignee,
                })
                embeddedMaterials = true
                offers.push({
                  job_id: job.id,
                  title: job.title,
                  status: job.status,
                  company_internal: job.company_internal,
                  package: offerPkg,
                })
              } catch (error) {
                const rejection = getCourseJsonRejection(error)
                if (rejection === 'splitScheduleExport' || rejection === 'companyPricingExport') {
                  offers.push({
                    job_id: job.id,
                    title: job.title,
                    status: job.status,
                    company_internal: job.company_internal,
                    export_note: rejection,
                  })
                } else throw error
              }
            }
          }
          runPkg = await fetchManagementPkg({
            runId: run.id,
            includeMaterials: !embeddedMaterials,
            includeAssignee: false,
          })
        } else {
          const offerTasks = effective.includeOffers
            ? activeJobs.map(async (job): Promise<z.infer<typeof exportedOfferSchema>> => {
                try {
                  const offerPkg = await fetchManagementPkg({
                    jobId: job.id,
                    includeMaterials: false,
                    includeAssignee: effective.includeAssignee,
                  })
                  return {
                    job_id: job.id,
                    title: job.title,
                    status: job.status,
                    company_internal: job.company_internal,
                    package: offerPkg,
                  }
                } catch (error) {
                  const rejection = getCourseJsonRejection(error)
                  if (rejection === 'splitScheduleExport' || rejection === 'companyPricingExport') {
                    return {
                      job_id: job.id,
                      title: job.title,
                      status: job.status,
                      company_internal: job.company_internal,
                      export_note: rejection,
                    }
                  }
                  throw error
                }
              })
            : []
          const [resolvedOffers, resolvedRunPkg] = await Promise.all([
            Promise.all(offerTasks),
            fetchManagementPkg({
              runId: run.id,
              includeMaterials: false,
              includeAssignee: false,
            }),
          ])
          offers = resolvedOffers
          runPkg = resolvedRunPkg
        }
        courses.push({
          kind: 'course_run',
          id: run.id,
          template_id: run.template_id ?? null,
          organisation_id: run.organisation_id ?? null,
          organisation_name:
            (run.organisation_id ? freshCompanies.get(run.organisation_id)?.name : undefined) ??
            run.organisations?.name ??
            runPkg.organisation_name ??
            null,
          status,
          offer_status: offerGroup,
          scheduled: true,
          package: runPkg,
          ...(offers.length ? { offers } : {}),
        })
      }
    } else if (scope.role === 'company') {
      const org = run.organisation_id ? freshCompanies.get(run.organisation_id) : undefined
      const entry = org ? await fetchCompanyRun(run, org) : null
      if (entry) courses.push(entry)
      else skippedCount++
    } else if (scope.role === 'lecturer') {
      const entry = await fetchLecturerRun(run.id)
      if (entry) courses.push(entry)
      else skippedCount++
    } else {
      const org = run.organisation_id ? freshCompanies.get(run.organisation_id) : undefined
      const entry = org
        ? await fetchCompanyRun(run, org)
        : hasOwnConfirmedClaim(run, scope.actor)
          ? await fetchLecturerRun(run.id)
          : null
      if (entry) courses.push(entry)
      else skippedCount++
    }
    tick()
  }

  for (let offset = 0; offset < templates.length; offset += 4) {
    ctx.signal.throwIfAborted()
    const chunk = templates.slice(offset, offset + 4)
    const results = await Promise.all(
      chunk.map(async (tpl) => {
        if (scope.role === 'management') {
          const pkg = await fetchManagementPkg({
            templateId: tpl.id,
            includeMaterials: false,
            includeAssignee: false,
          })
          return {
            kind: 'course_template' as const,
            id: tpl.id,
            archived: !!tpl.archived_at,
            package: pkg,
          }
        }
        if (scope.role === 'company' || scope.role === 'mixed') {
          const org = tpl.owner_organisation_id ? freshCompanies.get(tpl.owner_organisation_id) : undefined
          if (!org || tpl.archived_at) return null
          try {
            const raw = await rpcCall(ctx, 'course_library', {
              p_lookup: 'export',
              company: org.id,
              run: null,
              template: tpl.id,
            })
            const pkg = assertCleanCompanyPackage(courseJsonPackageSchema.parse(raw))
            if (pkg.run) return null
            return { kind: 'course_template' as const, id: tpl.id, package: pkg }
          } catch (error) {
            const code = (error as { code?: string })?.code
            if (code === '42501' || code === 'PGRST116') return null
            throw error
          }
        }
        return undefined
      }),
    )
    for (const item of results) {
      if (item === null) skippedCount++
      else if (item !== undefined) exportedTemplates.push(item)
      tick()
    }
  }

  if (!courses.length && !exportedTemplates.length) throw new Error('course_json_export_empty')
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()

  const singleTitle =
    courses.length === 1 && !exportedTemplates.length
      ? courses[0]!.kind === 'course_view'
        ? courses[0]!.view.title
        : (courses[0]!.package?.offer?.title ??
          courses[0]!.package?.course.title ??
          courses[0]!.draft?.course.title ??
          'luminovia-kurs')
      : !courses.length && exportedTemplates.length === 1
        ? exportedTemplates[0]!.package.course.title
        : ''
  const dateStamp = new Date(now).toISOString().slice(0, 10)
  const filename = singleTitle
    ? `${sanitizeFilename(singleTitle) || 'luminovia-kurs'}-export.json`
    : `luminovia-kurse-export-${dateStamp}.json`

  const document = courseCatalogueExportDocumentSchema.parse({
    format: 'luminovia.course.export',
    version: 1,
    exported_at: new Date(now).toISOString(),
    scope: scope.role,
    filters: {
      selection_mode: filters.selectionMode,
      status: effective.status,
      company_id: effectiveCompany || null,
      search: filters.search.trim() || null,
    },
    options: {
      include_courses: effective.includeCourses,
      include_templates: effective.includeTemplates,
      include_offers: effective.includeOffers,
      include_assignee: effective.includeAssignee,
      include_budget: effective.includeBudget,
      include_materials: effective.includeMaterials,
    },
    summary: {
      course_count: courses.length,
      template_count: exportedTemplates.length,
      skipped_count: skippedCount,
    },
    courses,
    templates: exportedTemplates,
  })
  saveJson(document, filename)
  return {
    courseCount: courses.length,
    templateCount: exportedTemplates.length,
    skippedCount,
    filename,
  }
}
