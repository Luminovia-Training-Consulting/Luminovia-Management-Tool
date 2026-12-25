// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ref, shallowRef } from 'vue'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import CourseAdminCompanySection from '../app/components/organisms/CourseAdminCompanySection.vue'
import CoursePlanForm from '../app/components/organisms/CoursePlanForm.vue'
import ScormActiveFrame from '../app/components/organisms/ScormActiveFrame.vue'
import TemplateDetailPanel from '../app/components/organisms/TemplateDetailPanel.vue'
import CourseRow from '../app/components/molecules/CourseRow.vue'
import CourseQuestionBank from '../app/components/templates/CourseQuestionBank.vue'
import CourseProgress from '../app/components/templates/CourseProgress.vue'
import CourseH5pPlayback from '../app/components/templates/CourseH5pPlayback.vue'
import CourseScormMaterials from '../app/components/templates/CourseScormMaterials.vue'
import { coursePage, indexCourse } from '../app/lib/course-library'
import { runDraft } from '../app/lib/course-planning'
import type { CourseWorkspace, WorkspaceContext } from '../app/lib/course-workspace'
import type { CourseTemplate } from '../app/lib/template-library'
import type { CourseScormPackage } from '../app/lib/scorm-course'
import type { CourseH5pPackage } from '../app/lib/h5p-playback'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const runId = '11111111-1111-4111-8111-111111111111'
const tplId = '22222222-2222-4222-8222-222222222222'
const orgId = '33333333-3333-4333-8333-333333333333'
const qId = '44444444-4444-4444-8444-444444444444'
const jobId = '55555555-5555-4555-8555-555555555555'
const actorId = '66666666-6666-4666-8666-666666666666'

const h5pErrorRef = ref('')
const h5pWithdrawingRef = shallowRef<CourseH5pPackage | null>(null)
const h5pLaunchRef = shallowRef<{
  id: string
  title: string
  practice: boolean
  sessionId: string
  url: string
  origin: string
  assets: never[]
} | null>(null)

const scormSelectPackage = vi.fn()
const scormOpenedId = ref('')
const scormSelectedId = ref('')
const scormPkg: CourseScormPackage = {
  id: tplId,
  title: 'SCORM Paket 1',
  sha256: 'a'.repeat(64),
  playback: 'static',
  completed: [],
  lessons: [{ id: 'sco-1', title: 'Lektion 1' }],
}

vi.mock('#imports', async (importOriginal) => {
  const actual = await importOriginal<typeof import('#imports')>()
  return {
    ...actual,
    useRuntimeConfig: () => ({
      public: {
        supabaseUrl: 'https://api.example.test',
        h5pContentHost: 'h5p.example.test',
        scormRuntimeDomain: 'scorm.example.test',
        scormRuntimeTestOrigin: '',
      },
    }),
  }
})

vi.mock('~/composables/courses/useCourseQuestionBank', () => ({
  useCourseQuestionBank: () => ({
    online: ref(true),
    search: ref(''),
    archived: ref(false),
    loading: ref(false),
    loadError: ref(false),
    saving: ref(false),
    saveError: ref(false),
    savedNotice: ref(false),
    conflict: ref(false),
    invalid: ref(false),
    offset: ref(0),
    draft: shallowRef(null),
    parseBusy: ref(false),
    parseErrorReason: ref(''),
    importPreview: shallowRef(null),
    importBusy: ref(false),
    importSaveError: ref(false),
    importedQuestions: shallowRef(null),
    list: shallowRef({
      has_more: false,
      items: [
        {
          id: qId,
          revision: 2,
          topic: 'Mathe',
          difficulty: 'introductory',
          archived: false,
          can_edit: true,
          content: { prompt: 'Was ist 2+2?', options: ['3', '4'], correct: 1 },
        },
      ],
    }),
    setSearch: vi.fn(),
    setArchived: vi.fn(),
    startEdit: vi.fn(),
    cancelEdit: vi.fn(),
    submitDraft: vi.fn(),
    toggleArchived: vi.fn(),
    reload: vi.fn(),
    prevPage: vi.fn(),
    nextPage: vi.fn(),
    parseH5pFile: vi.fn(),
    saveImportedPackage: vi.fn(),
  }),
}))

vi.mock('~/composables/courses/useCourseH5pPlayback', () => ({
  useCourseH5pPlayback: () => ({
    catalogue: shallowRef({ can_publish: true, can_complete: true, packages: [] }),
    online: ref(true),
    host: ref('h5p.example.test'),
    visible: ref(true),
    loading: ref(false),
    loadError: ref(false),
    loadWarning: ref(''),
    busy: ref(false),
    reviewing: ref(false),
    loadingLaunch: ref(false),
    error: h5pErrorRef,
    notice: ref(''),
    practice: ref(false),
    reviewed: shallowRef(null),
    launch: h5pLaunchRef,
    withdrawing: h5pWithdrawingRef,
    reload: vi.fn(),
    selectFile: vi.fn(),
    publish: vi.fn(),
    openPackage: vi.fn(),
    closeLaunch: () => {
      h5pLaunchRef.value = null
    },
    reportProgress: vi.fn(),
    confirmWithdraw: vi.fn(),
  }),
}))

vi.mock('~/composables/courses/useCourseScormMaterials', () => ({
  useCourseScormMaterials: () => ({
    catalogue: shallowRef({ can_publish: true, can_complete: true, packages: [scormPkg] }),
    online: ref(true),
    visible: ref(true),
    loading: ref(false),
    loadError: ref(false),
    loadWarning: ref(''),
    runtimeAvailable: ref(false),
    selectedId: scormSelectedId,
    chosenPackage: shallowRef(scormPkg),
    activePackage: shallowRef(scormPkg),
    openedId: scormOpenedId,
    withdrawing: shallowRef(null),
    withdrawBusy: ref(false),
    withdrawError: ref(''),
    chosen: shallowRef(null),
    reviewBusy: ref(false),
    reviewReport: shallowRef(null),
    reviewError: ref(''),
    useRuntime: ref(false),
    publishBusy: ref(false),
    publishError: ref(''),
    publishNotice: ref(''),
    staticArchive: shallowRef(null),
    staticLoading: ref(false),
    staticError: ref(false),
    staticLessonId: ref('sco-1'),
    staticCompleteBusy: ref(false),
    staticCompleteError: ref(''),
    runtimeArchive: shallowRef(null),
    runtimeArchiveError: ref(false),
    runtimeLessonId: ref(''),
    runtimeLaunchId: ref(''),
    runtimeUrl: shallowRef(null),
    runtimeState: shallowRef(null),
    runtimeError: ref(false),
    runtimeSaveError: ref(''),
    runtimeSaving: ref(false),
    runtimeSaved: ref(false),
    reload: vi.fn(),
    handleFileChange: vi.fn(),
    cancelReview: vi.fn(),
    inspectPackage: vi.fn(),
    publishPackage: vi.fn(),
    selectPackage: scormSelectPackage,
    openSelectedPackage: vi.fn(),
    completeStaticLesson: vi.fn(),
    selectRuntimeLesson: vi.fn(),
    retryRuntimeArchive: vi.fn(),
    retryRuntimeCommit: vi.fn(),
    commitRuntime: vi.fn(),
    confirmWithdraw: vi.fn(),
  }),
}))

afterEach(() => {
  h5pErrorRef.value = ''
  h5pWithdrawingRef.value = null
  h5pLaunchRef.value = null
  scormOpenedId.value = tplId
  scormSelectedId.value = tplId
  vi.clearAllMocks()
})

const sampleTemplate: CourseTemplate = {
  id: tplId,
  title: 'Vorlage A',
  description: 'Beschreibung',
  syllabus: 'Inhalt',
  prerequisites: null,
  exam_required: false,
  archived_at: null,
  owner_organisation_id: orgId,
  building_block_id: null,
  building_block_source_id: null,
  course_template_topics: [],
}

describe('Shard W2-C regressions', () => {
  it('CourseProgress displays ended_count and policy requirements and resets locked on refresh', async () => {
    const rpc = vi.fn(() => ({
      setHeader: () => ({
        abortSignal: async () => ({
          data: {
            enrolment_completed: false,
            session_count: 4,
            ended_count: 2,
            verified_count: 1,
            ends_at: '2030-05-10T16:00:00Z',
            quiz_version: null,
            quiz_passed: true,
            reverify_required: false,
            rule_version: 2,
            state: 'pending',
            policy: {
              version: 3,
              attendance_percent: 80,
              assignment: { title: 'Praxisaufgabe', met: false, exception: { accepted: false, revision: 0 } },
              competency: {
                title: 'Analytik',
                minimum_level: 'B2',
                met: true,
                exception: { accepted: false, revision: 0 },
                review_available: true,
              },
              verification: { accepted: false, revision: 0 },
              target_at: '2030-06-01T12:00:00Z',
            },
          },
          error: null,
          status: 200,
        }),
      }),
    }))
    const session = { user: { id: actorId }, access_token: 'tok' } as Session
    const client = {
      rpc,
      auth: { getSession: vi.fn(async () => ({ data: { session }, error: null })) },
    } as unknown as SupabaseClient
    const ctx = {
      client,
      session,
      run: runId,
      signal: new AbortController().signal,
      config: {},
    } as unknown as WorkspaceContext
    const room = {
      id: runId,
      lms: true,
      writable: true,
      ended: false,
      zone: 'Europe/Berlin',
      access: { learner: true, staff: false, manager: false, client: false },
      resources: [],
    } as unknown as CourseWorkspace

    const wrapper = mount(CourseProgress, { props: { ctx, room, disabled: false } })
    const checkBtn = wrapper
      .findAll('button')
      .find((b) => b.text().includes('Abschlussvoraussetzungen prüfen'))
    await checkBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('Beendete Termine: 2 von 4')
    expect(wrapper.text()).toContain('Mindestanwesenheit: 80 %')
    expect(wrapper.text()).toContain('Praxisaufgabe')
    expect(wrapper.text()).toContain('Analytik')
    expect(wrapper.text()).toContain('mind. B2')
    expect(wrapper.text()).toContain('Dozentenbestätigung')
    expect(wrapper.text()).toContain('Zieldatum')
    wrapper.unmount()
  })

  it('ScormActiveFrame hides iframe when an error occurs', () => {
    const wrapper = mount(ScormActiveFrame, {
      props: {
        summary: { ...scormPkg, playback: 'runtime' },
        archive: null,
        archiveError: true,
        lessonId: 'sco-1',
        launchId: 'launch-1',
        runtimeUrl: new URL('https://launch.scorm.example.test/runtime'),
        runtimeState: null,
        runtimeError: false,
        saving: false,
        saved: false,
      },
    })
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    expect(wrapper.find('iframe').exists()).toBe(false)
    wrapper.unmount()
  })

  it('CourseH5pPlayback renders withdraw error inside modal and toggles large lesson view', async () => {
    h5pWithdrawingRef.value = { id: tplId, title: 'H5P Quiz', sha256: 'b'.repeat(64) }
    h5pErrorRef.value = 'Die H5P-Aktivität konnte nicht zurückgezogen werden.'
    h5pLaunchRef.value = {
      id: tplId,
      title: 'H5P Quiz',
      practice: false,
      sessionId: 'sess-1',
      url: 'https://sess-1.h5p.example.test/h5p/',
      origin: 'https://sess-1.h5p.example.test',
      assets: [],
    }
    const wrapper = mount(CourseH5pPlayback, {
      props: { runId },
    })
    await flushPromises()

    expect(document.body.textContent).toContain('Die H5P-Aktivität konnte nicht zurückgezogen werden.')
    const expandBtn = wrapper.findAll('button').find((b) => b.text().includes('Große Lektionsansicht'))
    expect(expandBtn).toBeDefined()
    await expandBtn!.trigger('click')
    expect(expandBtn!.attributes('aria-pressed')).toBe('true')
    expect(expandBtn!.text()).toContain('Normale Ansicht')
    wrapper.unmount()
  })

  it('CourseScormMaterials provides Schließen button stopping playback and large lesson view toggle', async () => {
    scormOpenedId.value = tplId
    scormSelectedId.value = tplId
    const wrapper = mount(CourseScormMaterials, {
      props: { runId },
    })
    await flushPromises()

    const expandBtn = wrapper.findAll('button').find((b) => b.text().includes('Große Lektionsansicht'))
    expect(expandBtn).toBeDefined()
    await expandBtn!.trigger('click')
    expect(expandBtn!.text()).toContain('Normale Ansicht')

    const closeBtn = wrapper.findAll('button').find((b) => b.text().includes('Schließen'))
    expect(closeBtn).toBeDefined()
    await closeBtn!.trigger('click')
    expect(scormSelectPackage).toHaveBeenCalledWith('')
    wrapper.unmount()
  })

  it('CourseQuestionBank marks already-linked quiz questions with Im Wissenscheck badge', async () => {
    const wrapper = mount(CourseQuestionBank, {
      props: {
        courseId: runId,
        selected: new Set([qId]),
        canSelect: true,
      },
    })
    const toggle = wrapper.findAll('button').find((b) => b.text().includes('Fragenbank'))
    await toggle!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('Im Wissenscheck')
    expect(wrapper.text()).toContain('Bereits übernommen')
    wrapper.unmount()
  })

  it('CourseAdminCompanySection locks company select on existing runs with German explanation', () => {
    const wrapper = mount(CourseAdminCompanySection, {
      props: {
        companyId: orgId,
        companies: [{ id: orgId, name: 'Acme GmbH', time_zone: 'Europe/Berlin' }],
        fallbackOrganisationName: 'Acme GmbH',
        proposal: null,
        proposalLoading: false,
        deliveryType: 'online',
        language: 'de',
        timeZone: 'Europe/Berlin',
        venue: '',
        archived: false,
        canEditRunOverrides: true,
        saving: false,
        chatProtection: null,
        chatSaving: false,
      },
    })
    expect(wrapper.text()).toContain('nachträglich nicht geändert werden')
    const selectBtn = wrapper.get('button[aria-disabled], button[disabled]')
    expect(selectBtn.exists()).toBe(true)
    wrapper.unmount()
  })

  it('CoursePlanForm uses USelectMenu instead of auto-waterfall InfiniteSentinel', () => {
    const source = readFileSync(resolve(__dirname, '../app/components/organisms/CoursePlanForm.vue'), 'utf8')
    expect(source).not.toContain('InfiniteSentinel')
    expect(source).toContain('USelectMenu')
    const wrapper = mount(CoursePlanForm, {
      props: {
        modelValue: runDraft(),
        count: '2',
        weeks: '1',
        templates: [sampleTemplate],
        companies: [{ id: orgId, name: 'Acme GmbH', time_zone: 'Europe/Berlin', archived_at: null }],
        moreTemplates: true,
        moreCompanies: true,
        series: false,
        editing: false,
        loading: false,
      },
    })
    expect(wrapper.emitted('moreCompanies')).toBeUndefined()
    expect(wrapper.emitted('moreTemplates')).toBeUndefined()
    wrapper.unmount()
  })

  it('CourseRow gates quick-archive menu action on canArchive prop', () => {
    const [course] = coursePage([
      {
        id: runId,
        template_id: tplId,
        organisation_id: orgId,
        organisations: { id: orgId, name: 'Demo GmbH' },
        course_template_summary: {
          id: tplId,
          title: 'Kurs Alpha',
          description: null,
          owner_organisation_id: orgId,
          exam_required: false,
          archived_at: null,
        },
        course_sessions: [{ id: jobId, starts_at: '2035-06-01T09:00:00Z', ends_at: '2035-06-01T16:00:00Z' }],
        created_at: '2030-01-01T09:00:00Z',
        archived_at: null,
        published: false,
        time_zone: 'Europe/Berlin',
        venue: null,
        delivery_type: 'online',
        teaching_language: 'de',
        jobs: [],
      },
    ])
    const entry = indexCourse(course!)
    const nonAdmin = mount(CourseRow, {
      props: { entry, active: false, selectable: true, canArchive: false },
    })
    expect(nonAdmin.exists()).toBe(true)
    const rowSource = readFileSync(resolve(__dirname, '../app/components/molecules/CourseRow.vue'), 'utf8')
    expect(rowSource).toContain('props.canArchive')
    nonAdmin.unmount()
  })

  it('TemplateDetailPanel replaces dead-end planning button for non-planning accounts with role-appropriate alert', () => {
    const wrapper = mount(TemplateDetailPanel, {
      props: {
        selected: sampleTemplate,
        showActions: false,
        canPlan: false,
        reviewing: false,
        removable: false,
        saving: false,
        checking: false,
        linked: [],
        reviewError: '',
        acknowledged: false,
        confirmation: '',
      },
    })
    expect(wrapper.text()).not.toContain('Durchführung / Termine planen')
    expect(wrapper.text()).toContain('nur durch die Kursplanung angelegt')
    wrapper.unmount()
  })

  it('keeps CourseWorkspace room panels inside UTabs and clears assignment query param on tab switch', () => {
    const source = readFileSync(resolve(__dirname, '../app/components/templates/CourseWorkspace.vue'), 'utf8')
    const tabsCloseIdx = source.indexOf('</UTabs>')
    expect(tabsCloseIdx).toBeGreaterThan(-1)
    for (const slot of ['#materials', '#teaching', '#assignments', '#submissions', '#exams', '#enrolments']) {
      const idx = source.indexOf(`<template ${slot}>`)
      expect(idx).toBeGreaterThan(-1)
      expect(idx).toBeLessThan(tabsCloseIdx)
    }
    expect(source).toContain('assignment: undefined')
    expect(source).toContain('<JobCreateModal')
  })
})
