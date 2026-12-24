import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  assertCleanCompanyPackage,
  defaultCatalogueExportFilters,
  executeCourseCatalogueExport,
  filterCatalogueExportCandidates,
  resolveCatalogueExportRole,
  type CatalogueCourseRow,
  type CatalogueScope,
} from '../app/lib/course-catalogue-export'
import type { CourseTemplate } from '../app/lib/template-library'
import type { ExchangeContext } from '../app/lib/course-exchange'

const mgmtActor = '11111111-1111-4111-8111-111111111111'
const companyActor = '22222222-2222-4222-8222-222222222222'
const lecturerActor = '33333333-3333-4333-8333-333333333333'
const otherLecturer = '44444444-4444-4444-8444-444444444444'
const orgA = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const orgB = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb'
const runA = '10000000-0000-4000-8000-000000000001'
const runB = '20000000-0000-4000-8000-000000000002'
const runDraft = '30000000-0000-4000-8000-000000000003'
const runArchived = '40000000-0000-4000-8000-000000000004'
const tplA = '50000000-0000-4000-8000-000000000001'
const tplB = '60000000-0000-4000-8000-000000000002'
const tplArchived = '70000000-0000-4000-8000-000000000003'
const jobOpen = '80000000-0000-4000-8000-000000000001'
const jobFilled = '80000000-0000-4000-8000-000000000002'
const slotId = '90000000-0000-4000-8000-000000000001'

const sessionStart = '2036-06-10T09:00:00Z'
const sessionEnd = '2036-06-10T16:00:00Z'
const now = Date.parse('2036-01-01T00:00:00Z')

function makeRun(overrides: Partial<CatalogueCourseRow> & { id: string }): CatalogueCourseRow {
  return {
    template_id: tplA,
    organisation_id: orgA,
    created_at: '2036-01-01T00:00:00Z',
    archived_at: null,
    published: true,
    time_zone: 'Europe/Berlin',
    venue: null,
    delivery_type: 'online',
    teaching_language: 'de',
    organisations: { name: 'Alpha GmbH' },
    course_sessions: [{ id: slotId, starts_at: sessionStart, ends_at: sessionEnd }],
    jobs: [],
    course_template_summary: { title: 'Kurs', description: null, exam_required: false },
    ...overrides,
  }
}

function makeTemplate(overrides: Partial<CourseTemplate> & { id: string }): CourseTemplate {
  return {
    title: 'Vorlage',
    description: 'Beschreibung',
    syllabus: '',
    prerequisites: '',
    exam_required: false,
    archived_at: null,
    owner_organisation_id: orgA,
    building_block_id: null,
    building_block_source_id: null,
    course_template_topics: [],
    ...overrides,
  }
}

function mockCtx(
  userId: string,
  permissions: string[],
  handler: (name: string, args?: Record<string, unknown>) => unknown,
): { ctx: ExchangeContext; calls: { name: string; args?: Record<string, unknown> }[]; saved: () => unknown } {
  const calls: { name: string; args?: Record<string, unknown> }[] = []
  let capturedBlob: Blob | undefined
  const session = { user: { id: userId }, access_token: 'test-token' } as Session
  const rpc = vi.fn((name: string, args?: Record<string, unknown>) => {
    calls.push({ name, args })
    const builder = {
      in: () => builder,
      setHeader: () => builder,
      abortSignal: async () => ({ data: handler(name, args), error: null }),
    }
    return builder
  })
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
  } as unknown as SupabaseClient

  vi.stubGlobal('URL', {
    createObjectURL: vi.fn((blob: Blob) => {
      capturedBlob = blob
      return 'blob:test'
    }),
    revokeObjectURL: vi.fn(),
  })
  vi.stubGlobal('document', {
    body: { append: vi.fn() },
    createElement: () => ({ click: vi.fn(), remove: vi.fn(), href: '', download: '', rel: '' }),
  })

  return {
    ctx: {
      client,
      session,
      permissions,
      signal: new AbortController().signal,
      config: { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'pub' },
    },
    calls,
    saved: async () => (capturedBlob ? JSON.parse(await capturedBlob.text()) : undefined),
  }
}

function portablePkg(title: string, orgName: string, extra?: Record<string, unknown>) {
  return {
    format: 'luminovia.course',
    version: 1,
    organisation_name: orgName,
    course: { title, topics: [] },
    run: {
      time_zone: 'Europe/Berlin',
      delivery_type: 'online',
      sessions: [{ starts_at: sessionStart, ends_at: sessionEnd }],
    },
    ...extra,
  }
}

const sampleRuns: CatalogueCourseRow[] = [
  makeRun({
    id: runA,
    organisation_id: orgA,
    published: true,
    jobs: [
      {
        id: jobOpen,
        title: 'Offener Auftrag',
        status: 'published',
        company_internal: false,
        capacity: 1,
        first_session: [{ starts_at: sessionStart }],
        job_claims: [],
      },
    ],
    course_template_summary: { title: 'Alpha Offen', description: null, exam_required: false },
  }),
  makeRun({
    id: runB,
    organisation_id: orgB,
    organisations: { name: 'Beta AG' },
    published: true,
    jobs: [
      {
        id: jobFilled,
        title: 'Belegter Auftrag',
        status: 'filled',
        company_internal: false,
        capacity: 1,
        first_session: [{ starts_at: sessionStart }],
        own_claim: [{ lecturer_id: lecturerActor }],
        job_claims: [
          {
            status: 'confirmed',
            lecturer_id: lecturerActor,
            profiles: { display_name: 'Dozent A' },
          },
        ],
      },
    ],
    course_template_summary: { title: 'Beta Besetzt', description: null, exam_required: false },
  }),
  makeRun({
    id: runDraft,
    organisation_id: orgA,
    published: false,
    course_sessions: [],
    course_template_summary: { title: 'Alpha Entwurf', description: null, exam_required: false },
  }),
  makeRun({
    id: runArchived,
    organisation_id: orgA,
    published: true,
    archived_at: '2035-12-01T00:00:00Z',
    jobs: [
      {
        id: jobFilled,
        title: 'Archiv',
        status: 'filled',
        company_internal: false,
        own_claim: [{ lecturer_id: otherLecturer }],
      },
    ],
    course_template_summary: { title: 'Alpha Archiv', description: null, exam_required: false },
  }),
]

const sampleTemplates: CourseTemplate[] = [
  makeTemplate({ id: tplA, title: 'Alpha Vorlage', owner_organisation_id: orgA }),
  makeTemplate({ id: tplB, title: 'Beta Vorlage', owner_organisation_id: orgB }),
  makeTemplate({
    id: tplArchived,
    title: 'Archivierte Vorlage',
    owner_organisation_id: orgA,
    archived_at: '2035-12-01T00:00:00Z',
  }),
]

afterEach(() => vi.unstubAllGlobals())

describe('Kurskatalog JSON-Export & Rollenisolation', () => {
  it('resolves management, company, lecturer, mixed and denies participants', async () => {
    const mgmt = mockCtx(mgmtActor, ['courses.manage', 'jobs.manage'], (name) => {
      if (name === 'session_directory') return ['admin']
      if (name === 'organisation_directory') return []
      return []
    })
    expect((await resolveCatalogueExportRole(mgmt.ctx)).role).toBe('management')

    const mixed = mockCtx(companyActor, [], (name) => {
      if (name === 'session_directory') return ['client', 'lecturer']
      if (name === 'organisation_directory') return [{ organisation_id: orgA }]
      if (name === 'client_organisations') return [{ id: orgA, name: 'Alpha GmbH' }]
      return []
    })
    expect((await resolveCatalogueExportRole(mixed.ctx)).role).toBe('mixed')

    const participant = mockCtx(lecturerActor, [], (name) =>
      name === 'session_directory' ? ['participant'] : [],
    )
    await expect(resolveCatalogueExportRole(participant.ctx)).rejects.toThrow('denied')
  })

  it('gives management full filtering including drafts, offers, archived runs and templates', async () => {
    const scope: CatalogueScope = {
      role: 'management',
      actor: mgmtActor,
      canPrepareOffers: true,
      allowedCompanies: [
        { id: orgA, name: 'Alpha GmbH' },
        { id: orgB, name: 'Beta AG' },
      ],
      runs: sampleRuns,
      templates: sampleTemplates,
    }
    const base = defaultCatalogueExportFilters()
    expect(filterCatalogueExportCandidates(scope, { ...base, status: 'all' }, now).runs).toHaveLength(3)
    expect(
      filterCatalogueExportCandidates(scope, { ...base, status: 'allWithArchived' }, now).runs,
    ).toHaveLength(4)
    expect(
      filterCatalogueExportCandidates(scope, { ...base, status: 'draft' }, now).runs.map((r) => r.id),
    ).toEqual([runDraft])
    expect(
      filterCatalogueExportCandidates(scope, { ...base, status: 'openOffer' }, now).runs.map((r) => r.id),
    ).toEqual([runA])
    expect(
      filterCatalogueExportCandidates(scope, { ...base, status: 'filledOffer' }, now).runs.map((r) => r.id),
    ).toEqual([runB])
    expect(
      filterCatalogueExportCandidates(scope, { ...base, status: 'archived' }, now).runs.map((r) => r.id),
    ).toEqual([runArchived])
    expect(
      filterCatalogueExportCandidates(
        scope,
        {
          ...base,
          selectionMode: 'manual',
          selectedRunIds: [runA],
          includeTemplates: true,
          selectedTemplateIds: [tplB],
        },
        now,
      ).templates.map((t) => t.id),
    ).toEqual([tplB])

    const { ctx, calls, saved } = mockCtx(mgmtActor, ['courses.manage', 'jobs.manage'], (name, args) => {
      if (name === 'course_json_export') {
        if (args?.p_template_id)
          return {
            format: 'luminovia.course',
            version: 1,
            course: { title: 'Vorlage', topics: [] },
            materials: [],
          }
        return {
          ...portablePkg(args?.p_job_id ? 'Auftrag' : 'Alpha Offen', 'Alpha GmbH'),
          offer: args?.p_job_id
            ? {
                linked_course: true,
                title: 'Offener Auftrag',
                audience: 'marketplace',
                publication: 'published',
                terms: 'Standard',
                pricing: {
                  basis: 'gross',
                  currency: 'EUR',
                  amount: 500,
                  total_amount: 500,
                  rate_unit: 'fixed_total',
                },
              }
            : null,
          materials: [],
        }
      }
      return []
    })

    const result = await executeCourseCatalogueExport(
      ctx,
      scope,
      {
        ...base,
        selectionMode: 'manual',
        selectedRunIds: [runA, runDraft],
        includeTemplates: true,
        selectedTemplateIds: [tplA],
        includeOffers: true,
        includeBudget: true,
        includeAssignee: true,
        includeMaterials: false,
      },
      { now },
    )
    expect(result).toMatchObject({ courseCount: 2, templateCount: 1, skippedCount: 0 })
    const exportCalls = calls.filter((c) => c.name === 'course_json_export')
    expect(
      exportCalls.some(
        (c) =>
          c.args?.p_job_id === jobOpen &&
          c.args?.p_include_budget === true &&
          c.args?.p_include_assignee === true,
      ),
    ).toBe(true)
    const doc = (await saved()) as { scope: string; courses: unknown[]; templates: unknown[] }
    expect(doc.scope).toBe('management')
    expect(doc.courses).toHaveLength(2)
    expect(doc.templates).toHaveLength(1)
  })

  it('strictly isolates company exports even with injected foreign IDs and financial flags', async () => {
    const scope: CatalogueScope = {
      role: 'company',
      actor: companyActor,
      canPrepareOffers: false,
      allowedCompanies: [{ id: orgA, name: 'Alpha GmbH' }],
      runs: sampleRuns,
      templates: sampleTemplates,
    }
    const hostileFilters = {
      ...defaultCatalogueExportFilters(),
      selectionMode: 'manual' as const,
      companyId: orgB,
      selectedRunIds: [runA, runB, runArchived],
      includeTemplates: true,
      selectedTemplateIds: [tplA, tplB, tplArchived],
      includeOffers: true,
      includeAssignee: true,
      includeBudget: true,
      includeMaterials: true,
    }
    const filtered = filterCatalogueExportCandidates(scope, hostileFilters, now)
    expect(filtered.runs.map((r) => r.id)).toEqual([runA])
    expect(filtered.templates.map((t) => t.id)).toEqual([tplA])
    expect(filtered.effective.includeOffers).toBe(false)
    expect(filtered.effective.includeBudget).toBe(false)
    expect(filtered.effective.includeAssignee).toBe(false)
    expect(filtered.effective.includeMaterials).toBe(false)

    const { ctx, calls, saved } = mockCtx(companyActor, [], (name, args) => {
      if (name === 'organisation_directory') return [{ organisation_id: orgA }]
      if (name === 'client_organisations') return [{ id: orgA, name: 'Alpha GmbH' }]
      if (name === 'course_library' && args?.p_lookup === 'export') {
        expect(args.company).toBe(orgA)
        if (args.template)
          return {
            format: 'luminovia.course',
            version: 1,
            organisation_name: 'Alpha GmbH',
            course: { title: 'Alpha Vorlage', topics: [] },
          }
        return portablePkg('Alpha Offen', 'Alpha GmbH')
      }
      throw new Error(`unexpected ${name}`)
    })

    const result = await executeCourseCatalogueExport(ctx, scope, hostileFilters, { now })
    expect(result).toMatchObject({ courseCount: 1, templateCount: 1, skippedCount: 0 })
    expect(calls.some((c) => c.name === 'course_json_export')).toBe(false)
    const doc = (await saved()) as {
      scope: string
      options: Record<string, boolean>
      courses: { id: string }[]
    }
    expect(doc.scope).toBe('company')
    expect(doc.courses.map((c) => c.id)).toEqual([runA])
    expect(doc.options.include_offers).toBe(false)
    expect(doc.options.include_budget).toBe(false)
    expect(doc.options.include_assignee).toBe(false)
    expect(doc.options.include_materials).toBe(false)

    expect(() =>
      assertCleanCompanyPackage(
        portablePkg('Leaked', 'Alpha GmbH', {
          course: { title: 'Leaked', planning_budget: { amount: 100, currency: 'EUR' } },
        }) as never,
      ),
    ).toThrow('company_export_leak')
  })

  it('strictly isolates lecturer exports to own confirmed runs without fees, offers or templates', async () => {
    const scope: CatalogueScope = {
      role: 'lecturer',
      actor: lecturerActor,
      canPrepareOffers: false,
      allowedCompanies: [],
      runs: sampleRuns,
      templates: sampleTemplates,
    }
    const hostileFilters = {
      ...defaultCatalogueExportFilters(),
      selectionMode: 'manual' as const,
      companyId: orgA,
      selectedRunIds: [runA, runB, runArchived],
      includeTemplates: true,
      selectedTemplateIds: [tplA],
      includeOffers: true,
      includeAssignee: true,
      includeBudget: true,
      includeMaterials: true,
    }
    const filtered = filterCatalogueExportCandidates(scope, hostileFilters, now)
    expect(filtered.runs.map((r) => r.id)).toEqual([runB])
    expect(filtered.templates).toEqual([])
    expect(filtered.effective.includeTemplates).toBe(false)
    expect(filtered.effective.includeBudget).toBe(false)
    expect(filtered.effective.includeOffers).toBe(false)

    const { ctx, calls, saved } = mockCtx(lecturerActor, [], (name, args) => {
      if (name === 'course_library' && args?.p_lookup === 'runs') {
        return [
          {
            id: runB,
            archived_at: null,
            jobs: [{ id: jobFilled, own_claim: [{ lecturer_id: lecturerActor }] }],
          },
        ]
      }
      if (name === 'course_workspace') {
        return {
          id: runB,
          title: 'Beta Besetzt',
          description: 'Nur eigener Kurs',
          syllabus: 'Tag 1',
          time_zone: 'Europe/Berlin',
          delivery_type: 'online',
          ended: false,
          sessions: [{ starts_at: sessionStart, ends_at: sessionEnd }],
          secret_fee: 9999,
        }
      }
      throw new Error(`unexpected ${name}`)
    })

    const result = await executeCourseCatalogueExport(ctx, scope, hostileFilters, { now })
    expect(result).toMatchObject({ courseCount: 1, templateCount: 0, skippedCount: 0 })
    expect(calls.some((c) => c.name === 'course_json_export')).toBe(false)
    const rawText = JSON.stringify(await saved())
    expect(rawText).not.toContain('9999')
    expect(rawText).not.toContain('secret_fee')
    expect(rawText).not.toContain('Alpha Offen')
  })

  it('keeps mixed role exports split between owned company packages and own confirmed lecturer views', async () => {
    const scope: CatalogueScope = {
      role: 'mixed',
      actor: lecturerActor,
      canPrepareOffers: false,
      allowedCompanies: [{ id: orgA, name: 'Alpha GmbH' }],
      runs: sampleRuns,
      templates: sampleTemplates,
    }
    const { ctx, saved } = mockCtx(lecturerActor, [], (name, args) => {
      if (name === 'organisation_directory') return [{ organisation_id: orgA }]
      if (name === 'client_organisations') return [{ id: orgA, name: 'Alpha GmbH' }]
      if (name === 'course_library' && args?.p_lookup === 'export')
        return portablePkg('Alpha Offen', 'Alpha GmbH')
      if (name === 'course_library' && args?.p_lookup === 'runs') {
        return [
          {
            id: runB,
            archived_at: null,
            jobs: [{ id: jobFilled, own_claim: [{ lecturer_id: lecturerActor }] }],
          },
        ]
      }
      if (name === 'course_workspace') {
        return {
          id: runB,
          title: 'Beta Besetzt',
          description: 'Lehrauftrag',
          syllabus: 'Modul 1',
          time_zone: 'Europe/Berlin',
          delivery_type: 'online',
          ended: false,
          sessions: [{ starts_at: sessionStart, ends_at: sessionEnd }],
        }
      }
      return []
    })
    const result = await executeCourseCatalogueExport(
      ctx,
      scope,
      { ...defaultCatalogueExportFilters(), status: 'all' },
      { now },
    )
    expect(result).toMatchObject({ courseCount: 3, templateCount: 0 })
    const doc = (await saved()) as { courses: { kind: string; id: string; scheduled?: boolean }[] }
    expect(doc.courses.map((c) => [c.kind, c.id])).toEqual([
      ['course_run', runA],
      ['course_view', runB],
      ['course_run', runDraft],
    ])
    expect(doc.courses[2]?.scheduled).toBe(false)
  })
})
