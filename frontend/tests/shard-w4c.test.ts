// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { computed, defineComponent, ref } from 'vue'
import type { RouteLocationNormalized, RouteLocationNormalizedLoaded } from 'vue-router'
import routerOptions from '../app/router.options'
import { aggregateAgendaViewState } from '../app/lib/agenda-view-state'
import { shiftIsoDayByMonths, matchesAgendaCategory } from '../app/lib/agenda-ics'
import { buildCourseWorkspaceTabs } from '../app/lib/course-workspace-tabs'
import type { FinanceInvoice, FinanceMode } from '../app/lib/finance'

const deletionAccessMock = vi.fn()
const portalRef = ref<SupabaseClient | undefined>({} as SupabaseClient)
const sessionRef = ref<Session | undefined>({
  user: { id: '11111111-1111-4111-8111-111111111111' },
  access_token: 'tok',
} as Session)

vi.mock('~/composables/usePortal', () => ({ usePortal: () => portalRef.value }))
vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({ session: sessionRef, permissions: ref(['finance.manage']) }),
}))
vi.mock('~/lib/entity-removal', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../app/lib/entity-removal')>()
  return {
    ...actual,
    deletionAccess: (...args: unknown[]) => deletionAccessMock(...args),
  }
})

import { useFinanceBulkAndDeletion } from '../app/composables/finance/useFinanceBulkAndDeletion'

function makeInvoice(n: number): FinanceInvoice {
  return {
    id: `e4000000-0000-4000-8000-00000000000${n}`,
    number: `RE-2026-00${n}`,
    status: 'submitted',
    user_id: 'f1000000-0000-4000-8000-000000000001',
    user_name: 'Dozent A',
    issued_on: '2026-02-10',
    due_on: '2026-02-24',
    currency: 'EUR',
    total_amount: 100 * n,
    paid_amount: 0,
    document_version_id: `f4000000-0000-4000-8000-00000000000${n}`,
    labels: [],
    created_at: '2026-02-10T10:00:00Z',
  }
}

afterEach(() => {
  deletionAccessMock.mockReset()
})

describe('Shard W4-C splits, deduplication, and wirings', () => {
  it('consolidates /forum redirect into router.options.ts and removes forum-redirect.vue', () => {
    expect(existsSync(resolve('app/pages/forum-redirect.vue'))).toBe(false)
    const routes = routerOptions.routes([])
    const forumAlias = routes.find((r) => r.path === '/forum')
    expect(forumAlias).toBeDefined()
    expect(typeof forumAlias?.redirect).toBe('function')
    const redirectFn = forumAlias!.redirect as (to: {
      query: Record<string, string>
      hash: string
    }) => unknown
    expect(redirectFn({ query: { thread: 'abc' }, hash: '#post-1' })).toEqual({
      path: '/chats/forum',
      query: { thread: 'abc' },
      hash: '#post-1',
    })
  })

  it('keeps scroll position on same-path query changes and handles hash, savedPosition, and path changes', () => {
    const makeRoute = (
      path: string,
      name: 'calendar' | 'courses',
      options: { query?: Record<string, string>; hash?: string } = {},
    ): RouteLocationNormalized & RouteLocationNormalizedLoaded => {
      const query = options.query ?? {}
      const hash = options.hash ?? ''
      const search = new URLSearchParams(query).toString()
      const base = {
        path,
        fullPath: `${path}${search ? `?${search}` : ''}${hash}`,
        params: {},
        query,
        hash,
        matched: [],
        meta: {},
        redirectedFrom: undefined,
      }
      return name === 'calendar' ? { ...base, name: 'calendar' } : { ...base, name: 'courses' }
    }

    const calendar = makeRoute('/calendar', 'calendar')
    const calendarDay = makeRoute('/calendar', 'calendar', { query: { day: '2030-07-08' } })
    const calendarSection = makeRoute('/calendar', 'calendar', { hash: '#sec' })
    const courses = makeRoute('/courses', 'courses')
    const saved = { left: 12, top: 240 }

    expect(routerOptions.scrollBehavior(calendarDay, calendar, null)).toBe(false)
    expect(routerOptions.scrollBehavior(calendarSection, calendar, null)).toEqual({ el: '#sec' })
    expect(routerOptions.scrollBehavior(courses, calendar, saved)).toEqual(saved)
    expect(routerOptions.scrollBehavior(courses, calendar, null)).toEqual({ top: 0, behavior: 'instant' })
  })

  it('wires W3A-1 admin bulk invoice permanent deletion queue in FinanceWorkspace and composable', async () => {
    const source = readFileSync(resolve('app/components/templates/FinanceWorkspace.vue'), 'utf8')
    expect(source).toContain(':can-delete="mode === \'staff\' && bulk.canDeleteInvoices.value"')
    expect(source).toContain('@bulk-delete="bulk.startBulkInvoiceDelete"')
    expect(source).toContain('kind="invoice"')
    expect(source).toContain('<PermanentDeletionDialog')

    deletionAccessMock.mockResolvedValue({ can_admin: true, kinds: ['invoice'] })
    const refreshMock = vi.fn().mockResolvedValue(undefined)
    const mode = ref<FinanceMode>('staff')
    let api!: ReturnType<typeof useFinanceBulkAndDeletion>
    const Host = defineComponent({
      setup() {
        api = useFinanceBulkAndDeletion({
          mode,
          permissions: computed(() => ['finance.manage']),
          refresh: refreshMock,
        })
        return () => null
      },
    })
    const wrapper = mount(Host)
    await flushPromises()
    expect(deletionAccessMock).toHaveBeenCalledTimes(1)
    expect(api.canDeleteInvoices.value).toBe(true)

    const inv1 = makeInvoice(1)
    const inv2 = makeInvoice(2)
    api.startBulkInvoiceDelete([inv1, inv2])
    expect(api.activeDeleteInvoice.value?.id).toBe(inv1.id)
    expect(api.invoiceDeleteTotal.value).toBe(2)

    api.onInvoiceDeleted()
    expect(api.activeDeleteInvoice.value?.id).toBe(inv2.id)
    expect(api.invoiceDeleteDone.value).toBe(1)

    // Dialog closing during queue advance must not abort the remaining queue
    api.onInvoiceDeleteOpen(false)
    expect(api.activeDeleteInvoice.value?.id).toBe(inv2.id)

    api.skipInvoiceDelete()
    expect(api.activeDeleteInvoice.value).toBeUndefined()
    expect(api.bulkMessage.value).toBe('Rechnung endgültig gelöscht.')
    expect(refreshMock).toHaveBeenCalledWith('staff')

    // Non-staff mode disables delete access
    mode.value = 'personal'
    await flushPromises()
    expect(api.canDeleteInvoices.value).toBe(false)
    wrapper.unmount()
  })

  it('keeps non-admin or invoice-less deletion access disabled', async () => {
    deletionAccessMock.mockResolvedValue({ can_admin: false, kinds: ['invoice'] })
    const mode = ref<FinanceMode>('staff')
    let api!: ReturnType<typeof useFinanceBulkAndDeletion>
    const Host = defineComponent({
      setup() {
        api = useFinanceBulkAndDeletion({
          mode,
          permissions: computed(() => []),
          refresh: vi.fn().mockResolvedValue(undefined),
        })
        return () => null
      },
    })
    const wrapper = mount(Host)
    await flushPromises()
    expect(api.canDeleteInvoices.value).toBe(false)
    api.startBulkInvoiceDelete([makeInvoice(1)])
    expect(api.activeDeleteInvoice.value).toBeUndefined()
    wrapper.unmount()
  })

  it('uses shared downloadJson helper across all split W4-C modules', () => {
    for (const rel of [
      'app/components/templates/CourseReviews.vue',
      'app/composables/profile/useProfilePassport.ts',
      'app/composables/profile/useProfileQualificationHistory.ts',
      'app/composables/people/usePeopleDirectoryExports.ts',
    ]) {
      const content = readFileSync(resolve(rel), 'utf8')
      expect(content).toContain('downloadJson')
      expect(content).not.toContain('new Blob([JSON.stringify')
    }
  })

  it('aggregates agenda bucket states accurately and preserves pure helpers', () => {
    const start = new Date('2026-03-01T00:00:00Z')
    const end = new Date('2026-03-31T23:59:59Z')
    const deniedState = aggregateAgendaViewState({
      hasActorAndClient: true,
      tasks: [{ source: 'personal', queryKey: ['portal', 'u', 'p', 'personal'] }],
      results: [
        { isFetching: false, isError: true, isPending: false, error: { code: '42501' }, data: undefined },
      ],
      range: { start, end },
      shared: false,
    })
    expect(deniedState.status).toBe('denied')
    expect(deniedState.allDenied).toBe(true)

    const partialState = aggregateAgendaViewState({
      hasActorAndClient: true,
      tasks: [
        { source: 'courses', queryKey: ['portal', 'u', 'p', 'courses'] },
        { source: 'events', queryKey: ['portal', 'u', 'p', 'events'] },
      ],
      results: [
        {
          isFetching: false,
          isError: false,
          isPending: false,
          error: null,
          data: [
            {
              id: 'c1',
              title: 'Kurs',
              description: '',
              start: '2026-03-05T09:00:00Z',
              end: '2026-03-05T11:00:00Z',
              run: 'r1',
            },
          ],
        },
        {
          isFetching: false,
          isError: true,
          isPending: false,
          error: new Error('timeout'),
          data: undefined,
        },
      ],
      range: { start, end },
      shared: true,
    })
    expect(partialState.status).toBeUndefined()
    expect(partialState.warningCanRetry).toBe(true)
    expect(partialState.items).toHaveLength(1)

    expect(shiftIsoDayByMonths('2026-03-29', 1)).toBe('2026-04-29')
    expect(
      matchesAgendaCategory(
        {
          id: '1',
          title: 'T',
          description: '',
          start: '2026-03-05T09:00:00Z',
          end: '2026-03-05T10:00:00Z',
          run: 'r1',
        },
        'course',
      ),
    ).toBe(true)
    expect(buildCourseWorkspaceTabs(3, 2, false).some((t) => t.value === 'teaching')).toBe(false)
    expect(buildCourseWorkspaceTabs(3, 2, true).some((t) => t.value === 'teaching')).toBe(true)
  })
})
