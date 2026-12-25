// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { computed, ref, shallowRef } from 'vue'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import JobAcceptance from '../app/components/organisms/JobAcceptance.vue'
import ChatWorkspaceArchiveModal from '../app/components/organisms/ChatWorkspaceArchiveModal.vue'
import { academyBrandColor } from '../shared/branding/academy-branding-schema'

const downloadTableMock = vi.fn().mockResolvedValue(undefined)
const scopedRpcMock = vi.fn()
const invalidateWikiCacheMock = vi.fn()

const wikiState = {
  redirecting: ref(false),
  state: ref<'ready' | 'loading' | 'unavailable' | 'denied'>('ready'),
  detailLoading: ref(false),
  detailError: ref(''),
  historyOpen: ref(false),
  historyLoading: ref(false),
  historyError: ref(''),
  busy: ref(false),
  uploading: ref(false),
  actionError: ref(''),
  actionSuccess: ref(''),
  access: shallowRef({ can_author: true, can_publish_wiki: true, can_moderate_forum: false }),
  appLocale: ref<'de' | 'en'>('de'),
  categories: shallowRef([
    {
      id: '11111111-1111-4111-8111-111111111111',
      kind: 'wiki' as const,
      slug: 'lehre',
      label_de: 'Lehre',
      label_en: 'Teaching',
      archived: false,
    },
  ]),
  activeCategories: shallowRef([
    {
      id: '11111111-1111-4111-8111-111111111111',
      kind: 'wiki' as const,
      slug: 'lehre',
      label_de: 'Lehre',
      label_en: 'Teaching',
      archived: false,
    },
  ]),
  pages: shallowRef([]),
  filteredPages: shallowRef([]),
  selectedId: ref('22222222-2222-4222-8222-222222222222'),
  selectedPage: shallowRef({
    id: '22222222-2222-4222-8222-222222222222',
    title: 'Wiki Seite',
    locale: 'de' as const,
    category_id: '11111111-1111-4111-8111-111111111111',
    category_label_de: 'Lehre',
    category_label_en: 'Teaching',
    owner_id: '33333333-3333-4333-8333-333333333333',
    owner_name: 'Alice',
    status: 'published' as const,
    version: 1,
    published_version: 1,
    has_draft: false,
    updated_at: '2026-01-01T10:00:00Z',
    content: { type: 'doc', content: [] },
  }),
  attachments: shallowRef([]),
  templates: shallowRef([
    {
      template_id: '44444444-4444-4444-8444-444444444444',
      title: 'TypeScript Grundlagen',
      archived: false,
    },
  ]),
  templateChoices: shallowRef([]),
  history: shallowRef([]),
  search: ref(''),
  categoryFilter: ref(''),
  localeFilter: ref<'de' | 'en' | ''>(''),
  statusFilter: ref<'all' | 'draft' | 'published' | 'archived'>('all'),
  includeArchived: ref(false),
  editorOpen: ref(false),
  editorMode: ref<'create' | 'edit'>('create'),
  canPublish: computed(() => true),
  canEditSelected: computed(() => true),
  canManageSelectedLinks: computed(() => false),
  canDeletePages: ref(false),
  deleteDialogOpen: ref(false),
  deleteCtx: shallowRef(undefined),
  retry: vi.fn(),
  applyFilters: vi.fn(),
  toggleArchived: vi.fn(),
  selectPage: vi.fn(),
  clearSelection: vi.fn(),
  openCreateEditor: vi.fn(),
  openEditEditor: vi.fn(),
  closeEditor: vi.fn(),
  openHistory: vi.fn(),
  saveEditor: vi.fn(),
  publishSelected: vi.fn(),
  archiveSelected: vi.fn(),
  restoreSelected: vi.fn(),
  uploadAttachment: vi.fn(),
  removeAttachment: vi.fn(),
  downloadAttachment: vi.fn(),
  linkTemplate: vi.fn(),
  unlinkTemplate: vi.fn(),
  requestDeletePage: vi.fn(),
  onPageDeleted: vi.fn(),
}

vi.mock('~/composables/usePortal', () => ({ usePortal: () => ({}) }))
vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({
    session: ref({ user: { id: '33333333-3333-4333-8333-333333333333' }, access_token: 'tok' }),
    permissions: ref(['courses.manage']),
  }),
}))
vi.mock('~/composables/useSessionRoles', () => ({
  useSessionRoles: () => ({ roles: ref(['lecturer']) }),
}))
vi.mock('~/composables/useWikiWorkspace', () => ({ useWikiWorkspace: () => wikiState }))
vi.mock('~/composables/useCourseQuery', () => ({
  useCourseQuery: () => ({
    value: shallowRef([]),
    status: ref('ready'),
    reload: vi.fn(),
    save: vi.fn(),
    busy: ref(false),
    notice: ref(''),
    warning: ref(''),
  }),
}))
vi.mock('~/lib/scoped-rpc', () => ({
  scopedRpc: (...args: unknown[]) => scopedRpcMock(...args),
}))
vi.mock('~/lib/table-transfer', () => ({
  downloadTable: (...args: unknown[]) => downloadTableMock(...args),
}))
vi.mock('~/lib/wiki', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../app/lib/wiki')>()
  return {
    ...actual,
    invalidateWikiCache: (...args: unknown[]) => invalidateWikiCacheMock(...args),
  }
})

const childStubs = {
  CourseFeedback: true,
  CourseRating: true,
  WikiPageList: true,
  WikiPageView: true,
  WikiPageEditor: true,
  PermanentDeletionDialog: true,
  ChatArchiveImportPanel: true,
  ChatArchiveReader: true,
}

afterEach(() => {
  document.body.innerHTML = ''
  vi.clearAllMocks()
})

describe('Shard W3A-2 UI wirings', () => {
  it('renders join and leave waitlist controls in JobAcceptance without portal composables', async () => {
    const joinWrapper = mount(JobAcceptance, {
      props: {
        modelValue: false,
        review: { state: 'closed' },
        busy: false,
        notice: '',
        waitlist: { joined: false, can_join: true, available: true },
      },
      global: { stubs: childStubs },
    })
    const joinBtn = joinWrapper.findAll('button').find((b) => b.text().includes('Warteliste beitreten'))
    expect(joinBtn).toBeTruthy()
    await joinBtn!.trigger('click')
    expect(joinWrapper.emitted('join-waitlist')).toHaveLength(1)

    const leaveWrapper = mount(JobAcceptance, {
      props: {
        modelValue: false,
        review: { state: 'closed' },
        busy: false,
        notice: '',
        waitlist: { joined: true, can_join: false, available: true },
        waitlistNotice: 'Du stehst auf der Warteliste.',
      },
      global: { stubs: childStubs },
    })
    expect(leaveWrapper.text()).toContain('Auf der Warteliste')
    expect(leaveWrapper.text()).toContain('Du stehst auf der Warteliste.')
    const leaveBtn = leaveWrapper.findAll('button').find((b) => b.text().includes('Warteliste verlassen'))
    expect(leaveBtn).toBeTruthy()
    await leaveBtn!.trigger('click')
    expect(leaveWrapper.emitted('leave-waitlist')).toHaveLength(1)
  })

  it('shows the 400-message transcript export notice in ChatWorkspaceArchiveModal while preserving archive import/reader', async () => {
    const wrapper = mount(ChatWorkspaceArchiveModal, {
      attachTo: document.body,
      props: {
        open: true,
        roomTitle: 'Kursraum A',
        items: [],
        loading: false,
        busy: '',
        confirmDeleteId: '',
      },
      global: { stubs: childStubs },
    })
    await flushPromises()
    expect(document.body.textContent).toContain('2.000 Nachrichten (bis 8 MiB)')
    expect(document.body.textContent).toContain('400 neuesten Nachrichten')
    wrapper.unmount()

    const source = readFileSync(resolve('app/components/organisms/ChatWorkspaceArchiveModal.vue'), 'utf8')
    expect(source).toContain('ChatArchiveImportPanel')
    expect(source).toContain('ChatArchiveReader')
  })

  it('wires WikiWorkspace category saving with p_kind wiki and clickable /templates?template links', async () => {
    scopedRpcMock.mockResolvedValueOnce('99999999-9999-4999-8999-999999999999')
    const { default: WikiWorkspace } = await import('../app/components/templates/WikiWorkspace.vue')
    const wrapper = mount(WikiWorkspace, { attachTo: document.body, global: { stubs: childStubs } })
    await flushPromises()

    const tplLink = wrapper.find('a[href="/templates?template=44444444-4444-4444-8444-444444444444"]')
    expect(tplLink.exists()).toBe(true)

    const catBtn = wrapper.findAll('button').find((b) => b.text().includes('Kategorien'))
    expect(catBtn).toBeTruthy()
    await catBtn!.trigger('click')
    await flushPromises()

    const inputs = Array.from(document.body.querySelectorAll('input'))
    const form = document.body.querySelector('form')!
    const setInput = (el: HTMLInputElement, val: string) => {
      el.value = val
      el.dispatchEvent(new Event('input', { bubbles: true }))
    }
    expect(inputs.length).toBeGreaterThanOrEqual(3)
    setInput(inputs[0]!, 'onboarding-guide')
    setInput(inputs[1]!, 'Einarbeitung')
    setInput(inputs[2]!, 'Onboarding')
    await flushPromises()
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
    await flushPromises()

    expect(scopedRpcMock).toHaveBeenCalledWith(expect.any(Object), 'save_knowledge_category', {
      p_id: null,
      p_kind: 'wiki',
      p_slug: 'onboarding-guide',
      p_label_de: 'Einarbeitung',
      p_label_en: 'Onboarding',
      p_archived: false,
    })
    expect(invalidateWikiCacheMock).toHaveBeenCalledWith('33333333-3333-4333-8333-333333333333')
    expect(wikiState.retry).toHaveBeenCalled()
    wrapper.unmount()
  })

  it('enhances CourseReviews received tab with search, filter, sort, hidden badge, course link, and downloadTable CSV export', async () => {
    scopedRpcMock.mockResolvedValueOnce([
      {
        id: 'rev-1',
        course_run_id: '55555555-5555-4555-8555-555555555555',
        course_title: 'Vue Masterclass',
        rating: 5,
        comment: 'Sehr klar erklärt',
        version: 1,
        created_at: '2026-03-01T10:00:00Z',
        updated_at: '2026-03-01T10:00:00Z',
        mine: false,
        reviewer_label: 'Teilnehmende A',
        reviewer_id: null,
        hidden: false,
        moderation_reason: null,
      },
      {
        id: 'rev-2',
        course_run_id: null,
        course_title: 'Rust Praxis',
        rating: 2,
        comment: 'Moderierter Eintrag',
        version: 1,
        created_at: '2026-02-01T10:00:00Z',
        updated_at: '2026-02-01T10:00:00Z',
        mine: false,
        reviewer_label: 'Teilnehmende B',
        reviewer_id: null,
        hidden: true,
        moderation_reason: 'Off-Topic',
      },
    ])
    const { default: CourseReviews } = await import('../app/components/templates/CourseReviews.vue')
    const wrapper = mount(CourseReviews, { global: { stubs: childStubs } })
    const receivedTab = wrapper
      .findAll('[role="tab"]')
      .find((b) => b.text().includes('Erhaltene Bewertungen'))
    expect(receivedTab).toBeTruthy()
    await receivedTab!.trigger('mousedown', { button: 0 })
    await receivedTab!.trigger('click')
    await flushPromises()
    if (!wrapper.text().includes('Vue Masterclass')) {
      await receivedTab!.trigger('keydown', { key: 'Enter' })
      await flushPromises()
    }

    expect(wrapper.text()).toContain('Vue Masterclass')
    expect(wrapper.text()).toContain('Ausgeblendet')
    expect(wrapper.text()).toContain('Grund: Off-Topic')
    expect(
      wrapper.find('a[href="/courses?run=55555555-5555-4555-8555-555555555555&view=course"]').exists(),
    ).toBe(true)

    const hiddenFilter = wrapper.findAll('button').find((b) => b.text() === 'Ausgeblendet')
    await hiddenFilter!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Rust Praxis')
    expect(wrapper.text()).not.toContain('Vue Masterclass')

    const exportBtn = wrapper.findAll('button').find((b) => b.text().trim() === 'CSV')
    expect(exportBtn).toBeTruthy()
    await exportBtn!.trigger('click')
    await flushPromises()
    expect(downloadTableMock).toHaveBeenCalledWith(
      expect.any(Object),
      'luminovia-erhaltene-bewertungen',
      expect.arrayContaining(['Kurs', 'Status', 'Moderationsgrund']),
      'csv',
      [expect.arrayContaining(['Rust Praxis', 'Ausgeblendet', 'Off-Topic'])],
    )
    wrapper.unmount()
  })

  it('validates Academy theme_color and keeps PortalAuthenticatedShell and WorkbenchWorkspace wired cleanly', () => {
    expect(academyBrandColor.safeParse('#1749b5').success).toBe(true)
    expect(academyBrandColor.safeParse('javascript:alert(1)').success).toBe(false)
    expect(academyBrandColor.safeParse('#fff').success).toBe(false)

    const shellSource = readFileSync(resolve('app/components/templates/PortalAuthenticatedShell.vue'), 'utf8')
    expect(shellSource).toContain('academyBrandColor')
    expect(shellSource).toContain('AcademyPublicLinks')
    expect(shellSource).toContain("rel: 'icon', type: 'image/png'")
    expect(shellSource).not.toMatch(/:style=|#[\da-f]{3,8}\b/i)

    const workbenchSource = readFileSync(resolve('app/components/templates/WorkbenchWorkspace.vue'), 'utf8')
    expect(workbenchSource).toContain('training_escalation_assignees')
    expect(workbenchSource).toContain('draftAssigneeId')
    expect(workbenchSource).toContain('Zuständige Person')
  })
})
