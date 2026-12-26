import { computed, effectScope, nextTick } from 'vue'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  buildSynthesizedCompanyOffer,
  createCourseJsonBatchPlan,
  defaultSynthesizedOfferTerms,
} from '../shared/courses/course-json-batch'
import {
  courseJsonExample,
  courseJsonImportPayloadSchema,
  courseJsonSha256,
  type CourseJsonPackage,
} from '../shared/courses/course-json-package'
import { prepareCourseJsonImport } from '../shared/courses/prepare'
import {
  listLecturerCandidates,
  listMarketplaceLecturerCandidates,
  type ExchangeContext,
} from '../app/lib/course-exchange'
import {
  buildExchangePreview,
  formatBytes,
  localReview,
  matchReview,
  matchUnambiguousCompanyId,
  NO_COMPANY_VALUE,
  resolveRowCompany,
  reviewedAction,
  type Access,
} from '../app/lib/exchange-review'
import { useCourseExchangeImport } from '../app/composables/courses/useCourseExchangeImport'
import type { ReviewEntry } from '../app/lib/exchange-inspect'

const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const orgAlpha = '4feb9bf8-a954-4a56-886a-2862c55de1b9'
const orgBeta = '9d387a24-6620-45e1-9311-1188a7d6c2c1'
const lecturerAlice = { id: '11111111-1111-4111-8111-111111111111', display_name: 'Alice Weber' }
const lecturerBob = { id: '22222222-2222-4222-8222-222222222222', display_name: 'Bob Richter' }

const staffAccess: Access = {
  scope: 'staff',
  offers: true,
  companies: [
    { id: orgAlpha, name: 'Alpha GmbH' },
    { id: orgBeta, name: 'Beta AG' },
  ],
}

function futureOnsiteCourse(title: string, orgName?: string): CourseJsonPackage {
  return {
    format: 'luminovia.course',
    version: 1,
    ...(orgName ? { organisation_name: orgName } : {}),
    course: {
      title,
      description: 'Ausführliche Kursbeschreibung',
      syllabus: 'Modul 1: Grundlagen\nModul 2: Praxis',
      prerequisites: 'Keine Vorkenntnisse nötig',
      exam_required: true,
      topics: [{ kind: 'topic', label_de: 'Projektmanagement', label_en: 'Project Management' }],
      planning_budget: { amount: 1500, currency: 'EUR', rate_unit: 'fixed_total' },
    },
    run: {
      time_zone: 'Europe/Berlin',
      delivery_type: 'onsite',
      venue: 'Berlin Mitte, Raum 204',
      teaching_language: 'de',
      exam_required: true,
      sessions: [
        { starts_at: '2038-03-10T09:00:00Z', ends_at: '2038-03-10T12:30:00Z' },
        { starts_at: '2038-03-11T09:00:00Z', ends_at: '2038-03-11T12:00:00Z' },
      ],
    },
    materials: [],
  }
}

function futureMarketplaceOffer(title: string, orgName?: string): CourseJsonPackage {
  const pkg = futureOnsiteCourse(title, orgName)
  pkg.offer = {
    linked_course: true,
    title,
    description: 'Auftrag für erfahrenes Lehrteam',
    audience: 'marketplace',
    publication: 'draft',
    terms: 'Standardbedingungen für den Lehrauftrag',
    requires_contract: true,
    claim_deadline: '2038-03-01T12:00:00Z',
    pricing: {
      basis: 'gross',
      amount: 1200,
      total_amount: 1200,
      rate_unit: 'fixed_total',
      currency: 'EUR',
      platform_percent: 15,
    },
  }
  return pkg
}

function readyEntry(key: string, name: string, packageData: CourseJsonPackage): ReviewEntry {
  return { key, name, status: 'ready', packageData }
}

function mockContext(
  handler: (name: string, args: Record<string, unknown>) => { data: unknown; error: unknown; status: number },
  signal = new AbortController().signal,
): ExchangeContext {
  const session = { access_token: 'test-token', user: { id: actor } }
  const client = {
    auth: { getSession: async () => ({ data: { session }, error: null }) },
    rpc: (name: string, args: Record<string, unknown>) => {
      const builder = {
        setHeader: () => builder,
        abortSignal: async () => handler(name, args),
      }
      return builder
    },
  }
  return {
    client: client as unknown as ExchangeContext['client'],
    session: session as unknown as ExchangeContext['session'],
    permissions: ['courses.manage', 'jobs.manage'],
    signal,
    config: { supabaseUrl: 'https://example.supabase.co', supabasePublishableKey: 'anon' },
  }
}

afterEach(() => {
  vi.useRealTimers()
})

describe('course exchange studio helpers', () => {
  it('resolves per-row company overrides, explicit no-company sentinel, and unambiguous name matches', () => {
    expect(resolveRowCompany('0', {}, orgAlpha)).toBe(orgAlpha)
    expect(resolveRowCompany('0', { '0': orgBeta }, orgAlpha)).toBe(orgBeta)
    expect(resolveRowCompany('0', { '0': NO_COMPANY_VALUE }, orgAlpha)).toBeNull()
    expect(resolveRowCompany('0', { '0': '' }, orgAlpha)).toBe(orgAlpha)
    expect(resolveRowCompany('0', {}, '')).toBeNull()

    expect(matchUnambiguousCompanyId('  alpha gmbh ', staffAccess.companies)).toBe(orgAlpha)
    expect(matchUnambiguousCompanyId('Missing GmbH', staffAccess.companies)).toBeUndefined()
    expect(
      matchUnambiguousCompanyId('Same', [
        { id: orgAlpha, name: 'Same' },
        { id: orgBeta, name: 'same' },
      ]),
    ).toBeUndefined()
  })

  it('evaluates per-row candidate companies, mismatch flags, and synthesis eligibility in localReview', () => {
    const entries: ReviewEntry[] = [
      readyEntry('0', 'alpha.json', futureOnsiteCourse('Alpha Run', 'Alpha GmbH')),
      readyEntry('1', 'beta.json', futureOnsiteCourse('Beta Run', 'Beta AG')),
      readyEntry('2', 'tpl.json', courseJsonExample('template')),
    ]
    const onlineNeedsMeeting = futureOnsiteCourse('Online Meeting Course')
    onlineNeedsMeeting.run!.delivery_type = 'online'
    onlineNeedsMeeting.run!.delivery = {
      defaults: { mode: 'online', meeting_platform: 'teams' },
      overrides_enabled: false,
      overrides: [],
    }
    entries.push(readyEntry('3', 'online.json', onlineNeedsMeeting))

    const rev = localReview(entries, staffAccess, orgAlpha, { '1': orgBeta })
    expect(rev.rows[0]?.companyId).toBe(orgAlpha)
    expect(rev.rows[0]?.companyMismatch).toBe(false)
    expect(rev.rows[0]?.canSynthesizeOffer).toBe(true)
    expect(rev.rows[0]?.canPublish).toBe(true)
    expect(rev.rows[0]?.canAssign).toBe(true)

    expect(rev.rows[1]?.companyId).toBe(orgBeta)
    expect(rev.rows[1]?.companyMismatch).toBe(false)
    expect(rev.groups.find((g) => g.key === '1')?.candidates[0]?.organisation_id).toBe(orgBeta)

    expect(rev.rows[2]?.canSynthesizeOffer).toBe(false)
    expect(rev.rows[2]?.canPublish).toBe(false)
    expect(rev.rows[2]?.canAssign).toBe(false)

    expect(rev.rows[3]?.canSynthesizeOffer).toBe(true)
    expect(rev.rows[3]?.companyPlatform).toBe(true)
    expect(rev.rows[3]?.canPublish).toBe(true)
    expect(rev.rows[3]?.canAssign).toBe(true)

    const mismatchRev = localReview([entries[1]!], staffAccess, orgAlpha)
    expect(mismatchRev.rows[0]?.companyMismatch).toBe(true)
  })

  it('synthesizes linked company offers and injects assignee overrides with distinct idempotency keys', async () => {
    const runOnly = readyEntry('0', 'run.json', futureOnsiteCourse('Synthese Kurs'))
    if (runOnly.status !== 'ready') throw new Error('expected ready')
    const rev = localReview([runOnly], staffAccess, orgAlpha)
    const row = matchReview(rev, {})[0]!

    // Draft keeps run-only package intact without synthesizing an offer
    const draftSel = reviewedAction(row, runOnly, orgAlpha, 'staff', 'draft', false, lecturerAlice)
    expect(draftSel.synthesizeOffer).toBeUndefined()
    expect(draftSel.assignee).toBeUndefined()
    const [draftAttempt] = await createCourseJsonBatchPlan([draftSel], actor, 'staff')
    expect(draftAttempt?.packageData.offer).toBeNull()
    expect(draftAttempt?.publish).toBe(false)

    // Publish synthesizes a valid linked company offer without assignee
    const pubSel = reviewedAction(row, runOnly, orgAlpha, 'staff', 'publish', false)
    expect(pubSel.synthesizeOffer).toBe(true)
    const [pubAttempt] = await createCourseJsonBatchPlan([pubSel], actor, 'staff')
    expect(pubAttempt?.packageData.offer).toEqual(buildSynthesizedCompanyOffer('Synthese Kurs'))
    expect(pubAttempt?.packageData.offer?.terms).toBe(defaultSynthesizedOfferTerms)

    // Assign synthesizes offer + injects chosen lecturer with distinct requestIds per assignee
    const assignAlice = reviewedAction(row, runOnly, orgAlpha, 'staff', 'assign', false, lecturerAlice)
    const assignBob = reviewedAction(row, runOnly, orgAlpha, 'staff', 'assign', false, lecturerBob)
    const [attemptAlice] = await createCourseJsonBatchPlan([assignAlice], actor, 'staff')
    const [attemptBob] = await createCourseJsonBatchPlan([assignBob], actor, 'staff')
    const [attemptAliceRepeat] = await createCourseJsonBatchPlan([assignAlice], actor, 'staff')

    expect(attemptAlice?.requestId).toBe(attemptAliceRepeat?.requestId)
    expect(attemptAlice?.requestId).not.toBe(attemptBob?.requestId)
    expect(attemptAlice?.requestId).not.toBe(pubAttempt?.requestId)
    expect(attemptAlice?.packageData.offer).toEqual({
      linked_course: true,
      title: 'Synthese Kurs',
      audience: 'company',
      publication: 'published',
      terms: defaultSynthesizedOfferTerms,
      assignee: { display_name: lecturerAlice.display_name, account_id: lecturerAlice.id },
    })

    // Zod payload validation succeeds for synthesized offer
    expect(() =>
      courseJsonImportPayloadSchema.parse({
        ...attemptAlice!.packageData,
        materials: [],
      }),
    ).not.toThrow()

    // Company scope refuses synthesis and forced assignment
    await expect(createCourseJsonBatchPlan([assignAlice], actor, 'company')).rejects.toThrow(
      'company_course_json_package',
    )

    // prepareCourseJsonImport directly supports synthesizeOffer & assignee injection
    const prepared = await prepareCourseJsonImport(
      {
        packageData: runOnly.packageData,
        organisationId: orgAlpha,
        requestId: attemptAlice!.requestId,
        publish: true,
        assign: true,
        synthesizeOffer: true,
        assignee: lecturerBob,
      },
      async () => actor,
    )
    expect(prepared.p_payload.offer?.audience).toBe('company')
    expect(prepared.p_payload.offer?.publication).toBe('published')
    expect(prepared.p_payload.offer?.assignee).toEqual({
      display_name: lecturerBob.display_name,
      account_id: lecturerBob.id,
    })

    // prepareCourseJsonImport strips assignee when assign is false
    const preparedPublishOnly = await prepareCourseJsonImport(
      {
        packageData: {
          ...futureMarketplaceOffer('Open Offer'),
          offer: {
            ...futureMarketplaceOffer('Open Offer').offer!,
            assignee: { display_name: lecturerAlice.display_name, account_id: lecturerAlice.id },
          },
        },
        organisationId: orgAlpha,
        requestId: attemptBob!.requestId,
        publish: true,
        assign: false,
        assignee: lecturerBob,
      },
      async () => actor,
    )
    expect(preparedPublishOnly.p_payload.offer?.assignee).toBeUndefined()
  })

  it('calls lecturer candidate RPCs with exact backend argument names and parses responses', async () => {
    const calls: { name: string; args: Record<string, unknown> }[] = []
    const ctx = mockContext((name, args) => {
      calls.push({ name, args })
      return { data: [lecturerAlice, lecturerBob], error: null, status: 200 }
    })

    const roster = await listLecturerCandidates(ctx, {
      rosterOrganisationIds: [orgAlpha, orgAlpha],
      marketplaceOrganisationIds: [orgBeta],
      search: '  Alice  ',
      limit: 100,
    })
    expect(roster).toEqual([lecturerAlice, lecturerBob])
    expect(calls[0]).toEqual({
      name: 'course_json_lecturer_candidates',
      args: {
        p_roster_organisation_ids: [orgAlpha],
        p_marketplace_organisation_ids: [orgBeta],
        p_search: 'Alice',
        p_limit: 50,
      },
    })

    const market = await listMarketplaceLecturerCandidates(ctx, {
      organisationIds: [orgAlpha, orgBeta, orgAlpha],
      search: 'Bob',
      limit: 0,
    })
    expect(market).toEqual([lecturerAlice, lecturerBob])
    expect(calls[1]).toEqual({
      name: 'course_json_marketplace_lecturer_candidates',
      args: {
        p_organisation_ids: [orgAlpha, orgBeta],
        p_search: 'Bob',
        p_limit: 1,
      },
    })
  })

  it('builds complete pre-import preview data including sessions, pricing, lecturer override, and attachments', async () => {
    const pkg = futureMarketplaceOffer('Vollvorschau Kurs', 'Alpha GmbH')
    pkg.offer!.assignee = { display_name: 'Datei Dozent' }
    const txtBytes = new TextEncoder().encode('hello')
    pkg.materials = [
      {
        name: 'handout.txt',
        audience: 'participants',
        category: 'material',
        mime_type: 'text/plain',
        size_bytes: txtBytes.length,
        sha256: await courseJsonSha256(txtBytes),
        content_base64: Buffer.from(txtBytes).toString('base64'),
      },
      {
        name: 'slides.pdf',
        audience: 'staff',
        category: 'material',
        mime_type: 'application/pdf',
        size_bytes: 2048,
        sha256: '0'.repeat(64),
        content_base64: Buffer.from('%PDF-1.4\n%%EOF').toString('base64'),
      },
    ]
    const entry = readyEntry('0', 'preview.json', pkg)
    if (entry.status !== 'ready') throw new Error('expected ready')
    const rev = localReview([entry], staffAccess, orgBeta, undefined, { '0': lecturerAlice })
    const row = matchReview(rev, {
      '0:course_run': [{ id: orgAlpha, label: 'Existing Run', kind: 'course_run' }],
    })[0]!
    const preview = buildExchangePreview(pkg, row, 'assign', 'Beta AG', lecturerAlice)

    expect(preview.courseTitle).toBe('Vollvorschau Kurs')
    expect(preview.sourceCompany).toBe('Alpha GmbH')
    expect(preview.targetCompany).toBe('Beta AG')
    expect(preview.companyMismatch).toBe(true)
    expect(preview.description).toBe('Ausführliche Kursbeschreibung')
    expect(preview.syllabus).toContain('Modul 1')
    expect(preview.prerequisites).toContain('Vorkenntnisse')
    expect(preview.examRequired).toBe(true)
    expect(preview.teachingLanguage).toBe('Deutsch')
    expect(preview.planningBudget?.rateUnitLabel).toBe('Pauschal')
    expect(preview.sessions).toHaveLength(2)
    expect(preview.sessions[0]?.durationLabel).toBe('3 Std. 30 Min.')
    expect(preview.sessions[1]?.durationLabel).toBe('3 Std.')
    expect(preview.totalDurationLabel).toBe('6 Std. 30 Min.')
    expect(preview.offer?.pricing?.platformShareLabel).toBe('15,00 %')
    expect(preview.offer?.requiresContract).toBe(true)
    expect(preview.offer?.terms).toContain('Standardbedingungen')
    expect(preview.fileAssignee?.displayName).toBe('Datei Dozent')
    expect(preview.selectedAssignee).toEqual({
      displayName: lecturerAlice.display_name,
      accountId: lecturerAlice.id,
    })
    expect(preview.attachments).toHaveLength(1)
    expect(preview.attachments[0]?.sizeLabel).toBe('5 B')
    expect(preview.skippedPdfs).toHaveLength(1)
    expect(preview.skippedPdfs[0]?.sizeLabel).toBe(formatBytes(2048))
    expect(preview.matches).toHaveLength(1)
  })

  it('supports per-course company auto-preselect, debounced re-check, bulk actions, and lecturer lookup in composable', async () => {
    vi.useFakeTimers()
    const checkCalls: unknown[] = []
    const rpcCalls: string[] = []
    const scope = effectScope()
    const studio = scope.run(() =>
      useCourseExchangeImport({
        access: computed(() => staffAccess),
        initialCompany: computed(() => ''),
        makeContext: (signal) =>
          mockContext((name, args) => {
            rpcCalls.push(name)
            if (name === 'course_json_batch_existing') {
              checkCalls.push(args.p_items)
              return { data: {}, error: null, status: 200 }
            }
            if (
              name === 'course_json_marketplace_lecturer_candidates' ||
              name === 'course_json_lecturer_candidates'
            ) {
              return { data: [lecturerAlice, lecturerBob], error: null, status: 200 }
            }
            return { data: [], error: null, status: 200 }
          }, signal),
      }),
    )!

    const alphaFile = new File([JSON.stringify(futureOnsiteCourse('Alpha Kurs', 'Alpha GmbH'))], 'alpha.json')
    const betaFile = new File([JSON.stringify(futureOnsiteCourse('Beta Kurs', 'Beta AG'))], 'beta.json')
    await studio.inspect([alphaFile, betaFile])

    expect(studio.companies.value['0']).toBe(orgAlpha)
    expect(studio.companies.value['1']).toBe(orgBeta)
    expect(checkCalls).toHaveLength(1)

    // Updating row companies rapidly triggers a single debounced re-check
    studio.setRowCompany('0', orgBeta)
    await nextTick()
    await vi.advanceTimersByTimeAsync(100)
    studio.setRowCompany('1', orgAlpha)
    await nextTick()
    expect(checkCalls).toHaveLength(1)
    await vi.advanceTimersByTimeAsync(260)
    expect(checkCalls).toHaveLength(2)

    // Global company apply-all updates all ready entries immediately
    studio.company.value = orgBeta
    await nextTick()
    await studio.applyCompanyToAll()
    expect(studio.companies.value['0']).toBe(orgBeta)
    expect(studio.companies.value['1']).toBe(orgBeta)
    expect(checkCalls).toHaveLength(3)

    // Search lecturers (marketplace) and apply bulk assignee + assign action
    await studio.searchLecturers('Alice')
    expect(rpcCalls).toContain('course_json_marketplace_lecturer_candidates')
    studio.bulkAssignee.value = lecturerAlice
    studio.applyBulkAssignee()
    expect(studio.assignees.value['0']).toEqual(lecturerAlice)
    expect(studio.assignees.value['1']).toEqual(lecturerAlice)

    const result = studio.applyBulkAction('assign')
    expect(result).toEqual({ applied: 2, skipped: 0 })
    expect(studio.actions.value['0']).toBe('assign')
    expect(studio.actions.value['1']).toBe('assign')

    // Roster mode queries course_json_lecturer_candidates
    studio.lecturerRosterOnly.value = true
    await studio.searchLecturers('Bob')
    expect(rpcCalls).toContain('course_json_lecturer_candidates')

    // Preview dialog state
    studio.openPreview('0')
    expect(studio.previewData.value?.courseTitle).toBe('Alpha Kurs')
    expect(studio.previewData.value?.offer?.synthesized).toBe(true)
    expect(studio.previewData.value?.selectedAssignee?.displayName).toBe(lecturerAlice.display_name)
    studio.closePreview()
    expect(studio.previewData.value).toBeNull()

    scope.stop()
  })
})
