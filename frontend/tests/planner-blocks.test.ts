// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import JobCreateDraftsBar from '../app/components/organisms/JobCreateDraftsBar.vue'
import JobCreatePricingFields from '../app/components/organisms/JobCreatePricingFields.vue'
import JobCreateQuotePreview from '../app/components/organisms/JobCreateQuotePreview.vue'
import PlannerBlockImporterModal from '../app/components/organisms/PlannerBlockImporterModal.vue'
import CoursePlanForm from '../app/components/organisms/CoursePlanForm.vue'
import { runDraft } from '../app/lib/course-planning'
import { createEmptyJobDraft } from '../app/lib/job-create'
import {
  filterReusableTemplates,
  filterTrainingBlockImports,
  importTrainingBlocks,
  listTrainingBlockImports,
  listTrainingBlockOffers,
  mergeSlotDrafts,
  previewTrainingBlockImport,
  readTrainingBlockReview,
  sessionsToSlotDrafts,
  validateBlockImportPackageJson,
  type TrainingBlockImportPreview,
  type TrainingBlockListItem,
  type TrainingBlockReviewDetail,
} from '../app/lib/planner-blocks'
import type { CourseTemplate } from '../app/lib/template-library'

const orgId = '11111111-1111-4111-8111-111111111111'
const jobId = '22222222-2222-4222-8222-222222222222'
const tplId = '33333333-3333-4333-8333-333333333333'
const blockId = '44444444-4444-4444-8444-444444444444'
const token = 'a'.repeat(64)

const sampleTemplate: CourseTemplate = {
  id: tplId,
  title: 'Security Baustein',
  description: 'Wiederverwendbares Sicherheitsmodul',
  syllabus: 'OWASP Top 10',
  prerequisites: 'Web Grundlagen',
  exam_required: true,
  archived_at: null,
  owner_organisation_id: orgId,
  building_block_id: blockId,
  building_block_source_id: blockId,
  course_template_topics: [],
}

const sampleDetail: TrainingBlockReviewDetail = {
  job_id: jobId,
  title: 'Security Baustein Live',
  description: 'Geprüfter Block',
  code: 'SEC-101',
  department: 'security',
  status: 'published',
  provisional: false,
  delivery_type: 'onsite',
  location: 'München',
  version: 2,
  response: 'none',
  scheduled_minutes: 480,
  sessions: [{ starts_at: '2027-06-01T07:00:00Z', ends_at: '2027-06-01T15:00:00Z' }],
  eligibility: 'self_claim',
  management: true,
}

const sampleImportRow: TrainingBlockListItem = {
  job_id: jobId,
  external_id: 'ext-sec-1',
  title: 'Security Baustein Live',
  code: 'SEC-101',
  department: 'security',
  status: 'draft',
  provisional: false,
  session_count: 1,
  scheduled_minutes: 480,
  starts_at: '2027-06-01T07:00:00Z',
  ends_at: '2027-06-01T15:00:00Z',
}

const samplePreview: TrainingBlockImportPreview = {
  review_token: token,
  blocks: [
    {
      external_id: 'ext-sec-1',
      job_id: null,
      decision: 'new',
      candidate_count: 0,
      review_warning: null,
      session_count: 1,
      provisional: false,
      changed_fields: [],
    },
  ],
  internal_rows: 0,
  internal_changes: [],
}

const pkgString = JSON.stringify({
  schema_version: 2,
  source_key: 'demo-src',
  source_version: '2026.1',
  jobs: [{ external_id: 'ext-sec-1', title: 'Security Baustein Live' }],
})

describe('planner blocks helpers', () => {
  it('calls training block RPCs and validates response shapes', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce(sampleDetail)
      .mockResolvedValueOnce([sampleImportRow])
      .mockResolvedValueOnce([sampleImportRow])
      .mockResolvedValueOnce(samplePreview)
      .mockResolvedValueOnce({ ...samplePreview, imported: 1 })

    expect((await readTrainingBlockReview(rpc, jobId))?.job_id).toBe(jobId)
    expect(rpc).toHaveBeenNthCalledWith(1, 'training_block_review', { p_job_id: jobId })
    expect(await listTrainingBlockImports(rpc, orgId)).toHaveLength(1)
    expect(rpc).toHaveBeenNthCalledWith(2, 'list_training_block_imports', { p_organisation_id: orgId })
    expect(await listTrainingBlockOffers(rpc, [jobId])).toHaveLength(1)
    expect(rpc).toHaveBeenNthCalledWith(3, 'list_training_block_offers', { p_job_ids: [jobId] })
    const parsedPkg = validateBlockImportPackageJson(pkgString)
    expect((await previewTrainingBlockImport(rpc, orgId, parsedPkg)).review_token).toBe(token)
    expect((await importTrainingBlocks(rpc, orgId, parsedPkg, token)).imported).toBe(1)
  })

  it('validates schema_version 2 JSON packages and rejects malformed input', () => {
    expect(() => validateBlockImportPackageJson('')).toThrow(/JSON-Paket/)
    expect(() => validateBlockImportPackageJson('{')).toThrow(/JSON-Format/)
    expect(() => validateBlockImportPackageJson('{"schema_version":1,"jobs":[]}')).toThrow(/schema_version 2/)
  })

  it('converts sessions to timezone-aware SlotDrafts and merges cleanly', () => {
    const slots = sessionsToSlotDrafts(sampleDetail.sessions, 'Europe/Berlin')
    expect(slots).toEqual([{ start: '2027-06-01T09:00', end: '2027-06-01T17:00' }])
    expect(mergeSlotDrafts([{ start: '', end: '' }], slots, 'append')).toEqual(slots)
    const existing = [{ start: '2027-06-02T09:00', end: '2027-06-02T12:00' }]
    expect(mergeSlotDrafts(existing, slots, 'append')).toEqual([...slots, ...existing])
    expect(mergeSlotDrafts(existing, slots, 'replace')).toEqual(slots)
  })

  it('filters reusable templates and imported training blocks', () => {
    const regular: CourseTemplate = {
      ...sampleTemplate,
      id: jobId,
      title: 'Allgemeines Modul',
      description: 'Basis',
      syllabus: null,
      building_block_id: null,
      building_block_source_id: null,
    }
    expect(filterReusableTemplates([sampleTemplate, regular], '', true)).toEqual([sampleTemplate])
    expect(filterReusableTemplates([sampleTemplate, regular], 'OWASP', false)).toEqual([sampleTemplate])
    expect(filterTrainingBlockImports([sampleImportRow], 'SEC-101')).toEqual([sampleImportRow])
    expect(filterTrainingBlockImports([sampleImportRow], 'nichtvorhanden')).toEqual([])
  })
})

describe('W3B-1 controlled organisms and integrations', () => {
  it('CoursePlanForm preserves searchable USelectMenu and exposes Baustein importieren trigger', () => {
    const source = readFileSync(resolve(__dirname, '../app/components/organisms/CoursePlanForm.vue'), 'utf8')
    expect(source).toContain('USelectMenu')
    expect(source).not.toContain('InfiniteSentinel')
    const wrapper = mount(CoursePlanForm, {
      props: {
        modelValue: runDraft(),
        count: '2',
        weeks: '1',
        templates: [sampleTemplate],
        companies: [{ id: orgId, name: 'Acme GmbH', time_zone: 'Europe/Berlin', archived_at: null }],
        moreTemplates: false,
        moreCompanies: false,
        series: false,
        editing: false,
        loading: false,
      },
    })
    expect(wrapper.text()).toContain('Baustein importieren')
    wrapper.unmount()
  })

  it('PlannerBlockImporterModal mounts cleanly and invokes template insert and review handlers', async () => {
    const loadDetail = vi.fn().mockResolvedValue(sampleDetail)
    const loadImports = vi.fn().mockResolvedValue([sampleImportRow])
    const previewPackage = vi.fn().mockResolvedValue(samplePreview)
    const importPackage = vi.fn().mockResolvedValue({ ...samplePreview, imported: 1 })
    const ModalStub = {
      name: 'UModal',
      props: ['open', 'title'],
      template: '<div v-if="open" data-testid="modal-stub"><slot name="body" /></div>',
    }
    const wrapper = mount(PlannerBlockImporterModal, {
      props: {
        open: true,
        organisationId: orgId,
        timeZone: 'Europe/Berlin',
        templates: [sampleTemplate],
        handlers: { loadDetail, loadImports, previewPackage, importPackage },
      },
      global: {
        stubs: {
          UModal: ModalStub,
          Modal: ModalStub,
        },
      },
    })
    await flushPromises()
    expect(wrapper.text()).toContain('Security Baustein')
    // Select template card and click insert
    await wrapper.find('.cursor-pointer').trigger('click')
    await flushPromises()
    const insertBtn = wrapper.findAll('button').find((btn) => btn.text().includes('Vorlage übernehmen'))
    expect(insertBtn).toBeDefined()
    await insertBtn!.trigger('click')
    expect(wrapper.emitted('insert')?.[0]?.[0]).toMatchObject({
      source: 'template',
      templateId: tplId,
      title: 'Security Baustein',
      mode: 'replace',
    })
    wrapper.unmount()
  })

  it('mounts JobCreateDraftsBar, JobCreatePricingFields, and JobCreateQuotePreview cleanly', () => {
    const draftsWrapper = mount(JobCreateDraftsBar, {
      props: {
        drafts: [],
        activeDraftId: '',
        activeDraftRevision: 0,
        modelValue: '',
      },
    })
    expect(draftsWrapper.text()).toContain('Gespeicherte Entwürfe')
    draftsWrapper.unmount()

    const pricingWrapper = mount(JobCreatePricingFields, {
      props: {
        draft: createEmptyJobDraft(orgId),
        selectedPresetId: '',
        isCourseRun: false,
        showGrossMode: true,
        showPresets: false,
        saving: false,
        creationModeItems: [{ label: 'Kapazitätsauftrag', value: 'capacity' }],
        currencyItems: [{ label: 'EUR', value: 'EUR' }],
        rateUnitItems: [{ label: 'Pro Tag', value: 'per_day' }],
        shareModeItems: [{ label: 'Standardregel', value: 'default' }],
        presets: [],
        presetsLoading: false,
        presetsError: '',
        appliedPreset: null,
        estimatedTotal: 900,
      },
    })
    expect(pricingWrapper.text()).toContain('Erstellungsmodus')
    pricingWrapper.unmount()

    const previewWrapper = mount(JobCreateQuotePreview, {
      props: {
        preview: {
          currency: 'EUR',
          grossMode: true,
          baseTotal: 1000,
          suggestedBaseTotal: 1000,
          estimatedLecturer: 750,
          estimatedPlatform: 250,
          shareHint: '25 % Plattformanteil',
          teachingDays: 1,
          unitCountLabel: '1 Unterrichtstag(e)',
          presetName: 'Standard EUR',
          presetUnitMinutes: 45,
          presetComponents: [],
        },
      },
    })
    expect(previewWrapper.text()).toContain('Kalkulationsvorschau')
    expect(previewWrapper.text()).toContain('25 % Plattformanteil')
    previewWrapper.unmount()
  })
})
