// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { effectScope, ref } from 'vue'
import NotificationRow from '../app/components/molecules/NotificationRow.vue'
import NotificationBellPopover from '../app/components/organisms/NotificationBellPopover.vue'

const toastAdd = vi.fn()
const unreadState = ref(0)
const sessionRef = ref<Session | null>(null)
const authRef = ref(true)
const rpcMock = vi.fn()
const clientStub = {
  rpc: rpcMock,
  auth: {
    getSession: vi.fn(async () => ({ data: { session: sessionRef.value }, error: null })),
  },
} as unknown as SupabaseClient

vi.mock('#imports', async (importOriginal) => ({
  ...(await importOriginal<typeof import('#imports')>()),
  useToast: () => ({ add: toastAdd }),
  useState: () => unreadState,
}))
vi.mock('~/composables/usePortal', () => ({ usePortal: () => clientStub }))
vi.mock('~/composables/usePortalAuth', () => ({
  usePortalAuth: () => ({ session: sessionRef, authenticated: authRef }),
}))
vi.mock('~/lib/portal-events', () => ({
  subscribePortalEvents: () => () => {},
}))

import { useUnreadNotifications } from '../app/composables/useUnreadNotifications'

const actorId = '11111111-1111-4111-8111-111111111111'
const idA = '22222222-2222-4222-8222-222222222221'
const idB = '22222222-2222-4222-8222-222222222222'
const nowIso = '2026-12-26T12:00:00Z'

afterEach(() => {
  toastAdd.mockReset()
  rpcMock.mockReset()
  unreadState.value = 0
  document.body.innerHTML = ''
})

describe('useUnreadNotifications', () => {
  it('tracks inFlightIds per notification without blocking concurrent clicks or double-sending, and resets attentionCount at 0', async () => {
    sessionRef.value = { user: { id: actorId }, access_token: 'tok-notif' } as Session
    authRef.value = true

    const resolvers = new Map<string, (value: unknown) => void>()
    rpcMock.mockImplementation((name: string, args: Record<string, unknown>) => ({
      setHeader: () => ({
        abortSignal: () => {
          if (name === 'notification_inbox') {
            return Promise.resolve({
              data: {
                items: [
                  { id: idA, created_at: nowIso, read_at: null, title: 'Erste' },
                  { id: idB, created_at: nowIso, read_at: null, title: 'Zweite' },
                ],
                unread_count: 2,
                as_of: nowIso,
                quiet_active: true,
                attention_count: 2,
              },
              status: 200,
              error: null,
            })
          }
          if (name === 'mark_notifications') {
            const ids = args.p_ids as string[]
            const key = ids[0]!
            return new Promise((resolve) => {
              resolvers.set(key, resolve)
            })
          }
          return Promise.resolve({ data: true, status: 200, error: null })
        },
      }),
    }))

    const scope = effectScope()
    const store = scope.run(() => useUnreadNotifications())!
    store.reset()
    await store.refresh({ force: true })
    expect(store.unreadCount.value).toBe(2)
    expect(store.attentionCount.value).toBe(2)

    const pA1 = store.markRead(idA, true)
    const pA2 = store.markRead(idA, true)
    const pB = store.markRead(idB, true)
    await flushPromises()

    expect(store.busy.value).toBe(true)
    expect(store.unreadCount.value).toBe(0)
    expect(store.attentionCount.value).toBe(0)

    const markCalls = rpcMock.mock.calls.filter(([name]) => name === 'mark_notifications')
    expect(markCalls).toHaveLength(2)

    resolvers.get(idA)?.({ data: true, status: 200, error: null })
    resolvers.get(idB)?.({ data: true, status: 200, error: null })
    await Promise.all([pA1, pA2, pB])

    expect(store.busy.value).toBe(false)
    expect(store.unreadCount.value).toBe(0)
    expect(store.attentionCount.value).toBe(0)
    store.reset()
    scope.stop()
  })
})

describe('Notification click-to-read components', () => {
  it('marks unread NotificationBellPopover rows read on Cmd/Ctrl-click and non-link row click', async () => {
    const view = mount(NotificationBellPopover, {
      attachTo: document.body,
      props: {
        unreadCount: 2,
        unreadOnly: false,
        label: 'Benachrichtigungen',
        items: [
          { id: idA, created_at: nowIso, read_at: null, title: 'Link Meldung', href: '/courses' },
          { id: idB, created_at: nowIso, read_at: null, title: 'Text Meldung' },
        ],
      },
      global: {
        stubs: {
          RouterLink: {
            props: ['to'],
            template: '<a :href="to"><slot /></a>',
          },
        },
      },
    })

    const trigger = view.get('button[aria-label="Benachrichtigungen"]')
    await trigger.trigger('click')
    await flushPromises()

    const link = document.body.querySelector('a[href="/courses"]') as HTMLAnchorElement
    expect(link).not.toBeNull()
    link.dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true, cancelable: true }))
    await flushPromises()

    const plainText = Array.from(document.body.querySelectorAll('p')).find((el) =>
      el.textContent?.includes('Text Meldung'),
    )!
    plainText.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await flushPromises()

    expect(view.emitted('markRead')).toEqual([
      [idA, true],
      [idB, true],
    ])
    view.unmount()
  })

  it('marks unread NotificationRow read on row click and open button Ctrl-click', async () => {
    const view = mount(NotificationRow, {
      props: {
        item: { id: idA, created_at: nowIso, read_at: null, title: 'Wichtige Nachricht', href: '/orders' },
        time: '12:00',
        internal: false,
        busy: false,
      },
      global: {
        stubs: {
          UButton: {
            props: ['to', 'disabled', 'type'],
            template:
              '<component :is="to ? \'a\' : \'button\'" :href="to" :type="to ? undefined : type" @click="$emit(\'click\', $event)" @auxclick="$emit(\'auxclick\', $event)"><slot /></component>',
          },
        },
      },
    })

    await view.get('p').trigger('click')
    await view.get('a[href="/orders"]').trigger('click', { ctrlKey: true })
    expect(view.emitted('open')).toEqual([[idA], [idA]])
    view.unmount()
  })
})
