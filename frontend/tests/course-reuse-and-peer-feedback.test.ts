// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { defineComponent, h, ref } from 'vue'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  buildCopyOptionsPayload,
  buildCopyRpcArgs,
  canRequestCourseCopyPreview,
  classifyCourseReuseError,
  commitCourseCopy,
  copyPlanSchema,
  courseReuseErrorMessages,
  defaultCopyOptions,
  formatOfferReviewSummary,
  loadCourseReuseOffers,
  normalizeCopyOptions,
  previewCourseCopy,
} from '../app/lib/course-reuse'
import {
  buildPeerFeedbackPayload,
  computePeerScoreSummary,
  isPeerFeedbackConflict,
  isValidPeerAttachmentFile,
  loadPeerAttachmentGrant,
  loadPeerFeedback,
  nextPeerRoundNumber,
  peerAttachmentGrantSchema,
  peerFeedbackStateSchema,
  runPeerFeedbackAction,
} from '../app/lib/course-peer-feedback'
import type { CourseDetail } from '../app/lib/course-library'

const runId = '11111111-1111-4111-8111-111111111111'
const newRunId = '22222222-2222-4222-8222-222222222222'
const orgId = '33333333-3333-4333-8333-333333333333'
const offerId = '44444444-4444-4444-8444-444444444444'
const reqId = '55555555-5555-4555-8555-555555555555'
const entryId = '66666666-6666-4666-8666-666666666666'
const versionId = '77777777-7777-4777-8777-777777777777'
const assignmentId = '88888888-8888-4888-8888-888888888888'
const userId = '99999999-9999-4999-8999-999999999999'
const sha256 = 'a'.repeat(64)

function makeCourse(overrides: Partial<CourseDetail> = {}): CourseDetail {
  return {
    id: runId,
    template_id: orgId,
    organisation_id: orgId,
    created_at: '2026-01-10T09:00:00Z',
    archived_at: null,
    published: true,
    time_zone: 'Europe/Berlin',
    venue: 'Berlin',
    delivery_type: 'online',
    teaching_language: 'de',
    organisations: { name: 'Acme GmbH' },
    course_sessions: [
      { id: assignmentId, starts_at: '2026-06-01T08:00:00Z', ends_at: '2026-06-01T15:00:00Z' },
    ],
    jobs: [{ id: offerId, title: 'Trainerauftrag', status: 'draft', company_internal: false }],
    course_templates: { title: 'TypeScript Basics', description: 'Intro', exam_required: false },
    ...overrides,
  }
}

function makeRpcFixture(results: Array<{ data?: unknown; error?: unknown; status?: number }>) {
  const session = { access_token: 'tok', user: { id: userId } } as Session
  const abortSignal = vi.fn()
  for (const result of results) {
    abortSignal.mockResolvedValueOnce({
      data: result.data ?? null,
      error: result.error ?? null,
      status: result.status,
    })
  }
  const rpc = vi.fn(() => ({ setHeader: () => ({ abortSignal }) }))
  const client = {
    auth: { getSession: vi.fn(async () => ({ data: { session } })) },
    rpc,
  } as unknown as SupabaseClient
  return {
    ctx: { client, session, signal: new AbortController().signal, permissions: ['courses.manage'] },
    rpc,
  }
}

const samplePlan = {
  source_run_id: runId,
  organisation_id: orgId,
  time_zone: 'Europe/Berlin',
  teaching_language: 'de',
  title: 'TypeScript Basics',
  revision: sha256,
  sessions: [{ starts_at: '2026-07-01T08:00:00Z', ends_at: '2026-07-01T15:00:00Z', override: null }],
  structured_delivery: true,
  preparation_count: 2,
  material_count: 3,
  contact: true,
  offer: { title: 'Standardhonorar', currency: 'EUR', base_total: 1200, requirements: true },
}

const sampleRubric = [
  {
    label: 'Struktur',
    levels: [
      { label: 'Ausbaufähig', points: 1 },
      { label: 'Sehr gut', points: 3 },
    ],
  },
]

const samplePeerState = {
  assignment_rubric: { title: 'Aufgabe 1', version: 2, criteria: ['Struktur'] },
  scoring_rubric: sampleRubric,
  available_assignments: [{ id: assignmentId, title: 'Aufgabe 1', version: 2 }],
  round_number: 1,
  rounds: [{ number: 1, prompt: 'Bitte klar strukturieren.', stage: 'collecting' as const }],
  prompt: 'Bitte klar strukturieren.',
  stage: 'collecting' as const,
  can_write: true,
  can_moderate: true,
  own_entry: {
    body: 'Mein anonymer Beitrag',
    revision: 1,
    approved: false,
    attachment: { version_id: versionId, name: 'peer-attachment.pdf' as const },
  },
  assignment: null,
  received: null,
  entries: [
    {
      id: entryId,
      body: 'Anonymer Beitrag A',
      revision: 1,
      approved: false,
      attachment: { version_id: versionId, name: 'peer-attachment.pdf' as const },
    },
  ],
  reviews: [],
}

const uiStubs = {
  UModal: defineComponent({
    props: { open: Boolean, title: String },
    setup(props, { slots }) {
      return () =>
        props.open ? h('div', { 'data-testid': 'modal' }, [slots.body?.(), slots.footer?.()]) : null
    },
  }),
  UAlert: defineComponent({
    props: { description: String },
    setup: (props) => () => h('div', { role: 'alert' }, props.description),
  }),
  UButton: defineComponent({
    props: { disabled: Boolean, loading: Boolean },
    emits: ['click'],
    setup(props, { slots, emit }) {
      return () =>
        h(
          'button',
          { type: 'button', disabled: props.disabled, onClick: () => emit('click') },
          slots.default?.(),
        )
    },
  }),
  USelect: defineComponent({
    props: { items: Array, modelValue: [String, Number] },
    setup: () => () => h('div'),
  }),
  UInput: defineComponent({ props: { modelValue: [String, Number] }, setup: () => () => h('div') }),
  UTextarea: defineComponent({ props: { modelValue: String }, setup: () => () => h('div') }),
  UCheckbox: defineComponent({
    props: { modelValue: Boolean, label: String },
    setup: (p) => () => h('label', p.label),
  }),
  UFormField: defineComponent({
    props: { label: String },
    setup:
      (p, { slots }) =>
      () =>
        h('div', [p.label, slots.default?.()]),
  }),
  UCard: defineComponent({
    setup:
      (_, { slots }) =>
      () =>
        h('div', slots.default?.()),
  }),
  UBadge: defineComponent({
    setup:
      (_, { slots }) =>
      () =>
        h('span', slots.default?.()),
  }),
  UIcon: defineComponent({ setup: () => () => h('span') }),
  UCollapsible: defineComponent({
    props: { open: Boolean },
    emits: ['update:open'],
    setup(props, { slots }) {
      return () => h('div', [slots.default?.(), props.open ? slots.content?.() : null])
    },
  }),
  PortalDisclosure: defineComponent({
    props: { open: Boolean, label: String },
    emits: ['update:open'],
    setup(props, { slots, emit }) {
      return () =>
        h('div', [
          h(
            'button',
            { 'data-testid': 'disclosure-toggle', onClick: () => emit('update:open', !props.open) },
            props.label,
          ),
          props.open ? slots.default?.() : null,
        ])
    },
  }),
  PortalFilePicker: defineComponent({ setup: () => () => h('div') }),
  AsyncState: defineComponent({
    props: { state: String },
    setup: (p) => () => h('div', { 'data-testid': `async-${p.state}` }, p.state),
  }),
}

const mockPortalClient = ref<SupabaseClient | null>(null)
const mockSession = ref<Session | null>(null)
const mockPermissions = ref<string[]>(['courses.manage'])
const mockToastAdd = vi.fn()

vi.mock('~/composables/usePortal', () => ({ usePortal: () => mockPortalClient.value }))
vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({ session: mockSession, permissions: mockPermissions }),
}))
vi.mock('#imports', async (importOriginal) => ({
  ...(await importOriginal<typeof import('#imports')>()),
  useToast: () => ({ add: mockToastAdd }),
}))

afterEach(() => {
  vi.restoreAllMocks()
  mockToastAdd.mockReset()
  Object.defineProperty(navigator, 'onLine', { value: true, configurable: true })
})

describe('course-reuse schemas, RPC payloads, and error classification', () => {
  it('normalizes dependent flags and builds options/preview/save payloads', () => {
    const initial = defaultCopyOptions(makeCourse(), 'TypeScript Basics')
    expect(initial.schedule).toBe('same')
    expect(
      normalizeCopyOptions(
        {
          ...initial,
          delivery: false,
          venue: true,
          contact: true,
          materials: true,
          schedule: 'none',
          offer_id: offerId,
          offer_requirements: true,
        },
        false,
        false,
      ),
    ).toMatchObject({
      schedule: 'none',
      venue: false,
      contact: false,
      materials: false,
      offer_id: null,
      offer_requirements: false,
    })

    expect(
      buildCopyOptionsPayload({
        ...initial,
        template: 'copy',
        title: '  Neu  ',
        schedule: 'shift',
        first_day: '2027-01-15',
      }),
    ).toEqual({
      template: 'copy',
      title: 'Neu',
      schedule: 'shift',
      first_day: '2027-01-15',
      delivery: true,
      venue: false,
      preparation: false,
      contact: false,
      materials: false,
      offer_id: null,
      offer_requirements: false,
    })
    expect(buildCopyRpcArgs(runId, 'options')).toEqual({
      p_source_run_id: runId,
      p_action: 'options',
      p_options: {},
      p_expected_revision: null,
      p_request_id: null,
    })
    expect(buildCopyRpcArgs(runId, 'save', initial, sha256, reqId).p_request_id).toBe(reqId)
    expect(
      canRequestCourseCopyPreview({ ...initial, schedule: 'shift', first_day: '2026-01-01' }, '2026-12-25'),
    ).toBe(false)
    expect(canRequestCourseCopyPreview({ ...initial, template: 'blank', title: '   ' })).toBe(false)
  })

  it('validates copyPlan schema and classifies stale/DST errors', async () => {
    expect(copyPlanSchema.parse(samplePlan).revision).toBe(sha256)
    expect(formatOfferReviewSummary(samplePlan.offer)).toContain('Standardhonorar')
    expect(classifyCourseReuseError({ code: 'PT409' })).toBe('stale')
    expect(classifyCourseReuseError({ code: 'revision_conflict', status: 409 })).toBe('stale')
    expect(classifyCourseReuseError({ message: 'Shifted course session overlaps' })).toBe('invalidTime')
    expect(classifyCourseReuseError({ message: 'Copied schedule falls in DST' })).toBe('invalidTime')
    expect(classifyCourseReuseError({ code: 'invalid_arguments', status: 400 }, 'shift')).toBe('invalidTime')
    expect(classifyCourseReuseError({ message: 'boom' })).toBe('failed')
    expect(courseReuseErrorMessages.stale).toContain('Vorschau')

    const { ctx, rpc } = makeRpcFixture([
      { data: [{ id: offerId, title: 'Basisangebot', currency: 'EUR' }] },
      { data: samplePlan },
      { data: { course_run_id: newRunId } },
    ])
    const offers = await loadCourseReuseOffers(ctx, runId)
    expect(offers[0]?.id).toBe(offerId)
    const opts = defaultCopyOptions(makeCourse(), 'TypeScript Basics')
    const preview = await previewCourseCopy(ctx, runId, opts)
    expect(preview.material_count).toBe(3)
    expect(await commitCourseCopy(ctx, runId, opts, sha256, reqId)).toBe(newRunId)
    expect(rpc).toHaveBeenCalledTimes(3)
  })
})

describe('course-peer-feedback schemas, payloads, and RPC helpers', () => {
  it('validates state, attachments, conflict detection, and builds exact action payloads', async () => {
    const state = peerFeedbackStateSchema.parse(samplePeerState)
    expect(nextPeerRoundNumber(state, 'open')).toBe(2)
    expect(nextPeerRoundNumber(state, 'entry')).toBe(1)
    expect(isPeerFeedbackConflict({ code: 'PT409' })).toBe(true)
    expect(isPeerFeedbackConflict({ status: 409 })).toBe(true)
    expect(isPeerFeedbackConflict({ code: '22023' })).toBe(false)
    expect(isValidPeerAttachmentFile({ name: 'notes.pdf', size: 100 })).toBe(true)
    expect(isValidPeerAttachmentFile({ name: 'evil.exe', size: 100 })).toBe(false)
    expect(isValidPeerAttachmentFile({ name: 'big.txt', size: 11 * 1024 * 1024 })).toBe(false)

    expect(
      buildPeerFeedbackPayload('open', 1, {
        body: 'Thema',
        assignment_id: assignmentId,
        assignment_version: 2,
        scored: true,
      }),
    ).toEqual({
      round: 1,
      body: 'Thema',
      assignment_id: assignmentId,
      assignment_version: 2,
      scored: true,
    })
    expect(buildPeerFeedbackPayload('entry', 1, { body: 'Beitrag', revision: 0 }, versionId)).toEqual({
      round: 1,
      body: 'Beitrag',
      revision: 0,
      attachment_version: versionId,
    })
    expect(buildPeerFeedbackPayload('withdraw', 1, { revision: 1 })).toEqual({ round: 1, revision: 1 })
    expect(buildPeerFeedbackPayload('approve_entry', 1, { id: entryId, revision: 1 })).toEqual({
      round: 1,
      id: entryId,
      revision: 1,
    })
    expect(buildPeerFeedbackPayload('start', 1)).toEqual({ round: 1 })
    expect(buildPeerFeedbackPayload('feedback', 1, { body: 'Gut gemacht', scores: [3] })).toEqual({
      round: 1,
      body: 'Gut gemacht',
      scores: [3],
    })
    expect(buildPeerFeedbackPayload('approve_feedback', 1, { id: entryId })).toEqual({
      round: 1,
      id: entryId,
    })
    expect(buildPeerFeedbackPayload('release', 1)).toEqual({ round: 1 })
    expect(buildPeerFeedbackPayload('dispute', 1, { body: 'Unklar' })).toEqual({ round: 1, body: 'Unklar' })
    expect(buildPeerFeedbackPayload('resolve', 1, { id: entryId, body: 'Geprüft', keep: true })).toEqual({
      round: 1,
      id: entryId,
      body: 'Geprüft',
      keep: true,
    })

    const summary = computePeerScoreSummary(sampleRubric, [3])
    expect(summary).toEqual({
      earned: 3,
      maximum: 3,
      rows: [{ criterion: 'Struktur', level: 'Sehr gut', points: 3 }],
    })

    const grant = {
      version_id: versionId,
      size_bytes: 512,
      sha256,
      name: 'peer-attachment.pdf' as const,
      mime_type: 'application/pdf' as const,
    }
    expect(peerAttachmentGrantSchema.parse(grant).name).toBe('peer-attachment.pdf')
    const { ctx, rpc } = makeRpcFixture([{ data: samplePeerState }, { data: true }, { data: grant }])
    expect((await loadPeerFeedback(ctx, runId)).round_number).toBe(1)
    expect(await runPeerFeedbackAction(ctx, runId, 'start', { round: 1 })).toBe(true)
    expect((await loadPeerAttachmentGrant(ctx, runId, 1, versionId)).size_bytes).toBe(512)
    expect(rpc).toHaveBeenCalledTimes(3)
  })
})

describe('component mount states', () => {
  it('mounts CourseReuseDialog, previews, and commits with toast + emitted created event', async () => {
    const { ctx, rpc } = makeRpcFixture([
      { data: [{ id: offerId, title: 'Basisangebot', currency: 'EUR' }] },
      { data: samplePlan },
      { data: { course_run_id: newRunId } },
    ])
    mockPortalClient.value = ctx.client
    mockSession.value = ctx.session
    const { default: CourseReuseDialog } = await import('../app/components/templates/CourseReuseDialog.vue')
    const wrapper = mount(CourseReuseDialog, {
      attachTo: document.body,
      props: { course: makeCourse(), open: true },
      global: { stubs: uiStubs },
    })
    await flushPromises()
    expect(document.body.textContent).toContain('Meeting-Links')
    const buttons = Array.from(document.body.querySelectorAll('button'))
    const previewBtn = buttons.find((b) => b.textContent?.includes('Kurskopie prüfen'))
    expect(previewBtn).toBeDefined()
    previewBtn!.click()
    await flushPromises()
    expect(document.body.textContent).toContain('01.07.2026, 10:00–17:00 Uhr')
    expect(document.body.textContent).toContain('Kontaktperson wird übernommen.')
    expect(document.body.textContent).toContain('Standardhonorar')
    expect(document.body.textContent).toContain('Durchführungsdaten werden übernommen.')
    expect(document.body.textContent).not.toContain('2 Vorbereitungsaufgaben')
    const checkboxes = Array.from(
      document.body.querySelectorAll('button[role="checkbox"]'),
    ) as HTMLButtonElement[]
    expect(checkboxes.length).toBeGreaterThanOrEqual(5)
    const commitBtn = Array.from(document.body.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Kursentwurf erstellen'),
    )
    expect(commitBtn).toBeDefined()
    commitBtn!.click()
    await flushPromises()
    expect(wrapper.emitted('created')).toEqual([[newRunId]])
    expect(mockToastAdd).toHaveBeenCalledWith(expect.objectContaining({ color: 'success' }))
    expect(rpc).toHaveBeenCalledTimes(3)
    wrapper.unmount()
  })

  it('shows preparation/materials counts when selected and displays German stale error on PT409', async () => {
    const { ctx } = makeRpcFixture([
      { data: samplePlan },
      { error: { code: 'PT409', message: 'Record changed' }, status: 409 },
    ])
    mockPortalClient.value = ctx.client
    mockSession.value = ctx.session
    const { default: CourseReuseDialog } = await import('../app/components/templates/CourseReuseDialog.vue')
    const wrapper = mount(CourseReuseDialog, {
      attachTo: document.body,
      props: { course: makeCourse({ jobs: [] }), open: true },
      global: { stubs: uiStubs },
    })
    await flushPromises()
    const checkboxes = Array.from(
      document.body.querySelectorAll('button[role="checkbox"]'),
    ) as HTMLButtonElement[]
    // Order: delivery (0), venue (1), preparation (2), contact (3), materials (4)
    checkboxes[2]!.click()
    checkboxes[4]!.click()
    await flushPromises()
    const previewBtn = Array.from(document.body.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Kurskopie prüfen'),
    )
    previewBtn!.click()
    await flushPromises()
    expect(document.body.textContent).toContain('2 Vorbereitungsaufgaben')
    expect(document.body.textContent).toContain('3 wiederverwendbare Materialien')
    const commitBtn = Array.from(document.body.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Kursentwurf erstellen'),
    )
    commitBtn!.click()
    await flushPromises()
    expect(document.body.textContent).toContain('Die Kursdaten haben sich geändert.')
    wrapper.unmount()
  })

  it('keeps CoursePeerFeedback collapsed lazily, shows offline alert, and loads staff entries on demand', async () => {
    const { ctx, rpc } = makeRpcFixture([{ data: samplePeerState }])
    const { default: CoursePeerFeedback } = await import('../app/components/templates/CoursePeerFeedback.vue')

    Object.defineProperty(navigator, 'onLine', { value: false, configurable: true })
    const offlineWrapper = mount(CoursePeerFeedback, {
      props: { ctx, course: runId, staff: true },
      global: { stubs: uiStubs },
    })
    expect(rpc).not.toHaveBeenCalled()
    await offlineWrapper.find('[data-testid="disclosure-toggle"]').trigger('click')
    await flushPromises()
    expect(offlineWrapper.text()).toContain('Peerfeedback ist online verfügbar.')
    expect(rpc).not.toHaveBeenCalled()

    Object.defineProperty(navigator, 'onLine', { value: true, configurable: true })
    const onlineWrapper = mount(CoursePeerFeedback, {
      props: { ctx, course: runId, staff: true },
      global: { stubs: uiStubs },
    })
    expect(rpc).not.toHaveBeenCalled()
    await onlineWrapper.find('[data-testid="disclosure-toggle"]').trigger('click')
    await flushPromises()
    expect(rpc).toHaveBeenCalledWith('course_peer_feedback', {
      p_run_id: runId,
      p_round_number: null,
    })
    expect(onlineWrapper.text()).toContain('Anonymer Beitrag A')
    expect(onlineWrapper.text()).toContain('Beitrag freigeben')
  })
})
