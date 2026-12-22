// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { RequestContext } from '~/lib/scoped-rpc'

const mocked = vi.hoisted(() => ({
  scopedRpc: vi.fn(),
  readProfileRoles: vi.fn(),
  assertCurrent: vi.fn(),
}))

vi.mock('~/lib/scoped-rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('~/lib/scoped-rpc')>()
  return {
    ...actual,
    scopedRpc: mocked.scopedRpc,
  }
})

vi.mock('~/lib/profile', () => ({
  readProfileRoles: mocked.readProfileRoles,
}))

vi.mock('~/lib/portal-setup', () => ({
  assertCurrent: mocked.assertCurrent,
}))

import TakeoverExemption from '~/components/templates/TakeoverExemption.vue'
import { canManageTakeover, takeover } from '~/lib/takeover'

const lecturerId = 'a1000000-0000-4000-8000-000000000001'
const otherLecturerId = 'a1000000-0000-4000-8000-000000000002'
const orgId = 'b1000000-0000-4000-8000-000000000001'

function makeContext(permissions: readonly string[] = ['users.manage']): RequestContext {
  const session = { user: { id: 'c1000000-0000-4000-8000-000000000001' }, access_token: 'tok' } as Session
  const client = {} as SupabaseClient
  return {
    client,
    session,
    permissions,
    signal: new AbortController().signal,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  mocked.assertCurrent.mockResolvedValue(undefined)
  mocked.readProfileRoles.mockResolvedValue(['admin'])
})

describe('canManageTakeover', () => {
  it('allows admin and owner with matching permission and rejects other roles or missing permissions', () => {
    expect(canManageTakeover(['admin'], ['users.manage'], 'lecturer')).toBe(true)
    expect(canManageTakeover(['owner'], ['users.manage'], 'lecturer')).toBe(true)
    expect(canManageTakeover(['admin'], ['organisations.manage'], 'organisation')).toBe(true)
    expect(canManageTakeover(['owner'], ['organisations.manage'], 'organisation')).toBe(true)

    expect(canManageTakeover(['management'], ['users.manage'], 'lecturer')).toBe(false)
    expect(canManageTakeover(['lecturer'], ['users.manage'], 'lecturer')).toBe(false)
    expect(canManageTakeover(['admin'], ['organisations.manage'], 'lecturer')).toBe(false)
    expect(canManageTakeover(['owner'], ['users.manage'], 'organisation')).toBe(false)
    expect(canManageTakeover(['admin'], [], 'lecturer')).toBe(false)
    expect(canManageTakeover([], ['users.manage'], 'lecturer')).toBe(false)
  })
})

describe('takeover()', () => {
  it('allows admin and owner to read and toggle with exact p_expected and p_exempt booleans', async () => {
    const ctx = makeContext(['users.manage'])

    mocked.readProfileRoles.mockResolvedValueOnce(['admin'])
    mocked.scopedRpc.mockResolvedValueOnce(false)
    await expect(takeover(ctx, 'lecturer', lecturerId)).resolves.toBe(false)
    expect(mocked.scopedRpc).toHaveBeenLastCalledWith(ctx, 'takeover_exemption', {
      p_id: lecturerId,
      p_kind: 'lecturer',
    })

    mocked.readProfileRoles.mockResolvedValueOnce(['owner'])
    mocked.scopedRpc.mockResolvedValueOnce(true)
    await expect(takeover(ctx, 'lecturer', lecturerId, false)).resolves.toBe(true)
    expect(mocked.scopedRpc).toHaveBeenLastCalledWith(ctx, 'set_takeover_exemption', {
      p_id: lecturerId,
      p_kind: 'lecturer',
      p_expected: false,
      p_exempt: true,
    })

    mocked.readProfileRoles.mockResolvedValueOnce(['owner'])
    mocked.scopedRpc.mockResolvedValueOnce(false)
    await expect(takeover(ctx, 'lecturer', lecturerId, true)).resolves.toBe(false)
    expect(mocked.scopedRpc).toHaveBeenLastCalledWith(ctx, 'set_takeover_exemption', {
      p_id: lecturerId,
      p_kind: 'lecturer',
      p_expected: true,
      p_exempt: false,
    })
  })

  it('rejects unauthorized roles and missing permissions without invoking RPC writes', async () => {
    const noPerm = makeContext([])
    await expect(takeover(noPerm, 'lecturer', lecturerId, false)).rejects.toThrow('denied')
    expect(mocked.readProfileRoles).not.toHaveBeenCalled()
    expect(mocked.scopedRpc).not.toHaveBeenCalled()

    const ctx = makeContext(['users.manage'])
    mocked.readProfileRoles.mockResolvedValueOnce(['management'])
    await expect(takeover(ctx, 'lecturer', lecturerId, false)).rejects.toThrow('denied')
    expect(mocked.scopedRpc).not.toHaveBeenCalled()

    mocked.readProfileRoles.mockResolvedValueOnce(['lecturer'])
    await expect(takeover(ctx, 'lecturer', lecturerId)).rejects.toThrow('denied')
    expect(mocked.scopedRpc).not.toHaveBeenCalled()
  })

  it('throws changed when server echoes unchanged state on toggle', async () => {
    const ctx = makeContext(['users.manage'])
    mocked.scopedRpc.mockResolvedValueOnce(false)
    await expect(takeover(ctx, 'lecturer', lecturerId, false)).rejects.toThrow('changed')
  })
})

describe('TakeoverExemption.vue', () => {
  it('auto-loads status, explains company blocks and schedule overlaps, toggles via checkbox, and emits saved', async () => {
    mocked.scopedRpc.mockResolvedValueOnce(false)
    const wrapper = mount(TakeoverExemption, {
      props: { ctx: makeContext(['users.manage']), kind: 'lecturer', id: lecturerId },
    })
    await flushPromises()

    expect(mocked.scopedRpc).toHaveBeenCalledTimes(1)
    expect(wrapper.text()).toContain('Direkte Kursbuchung (Lebenslauf & Vertrag ignorieren)')
    expect(wrapper.text()).toContain('Standardprüfung')
    expect(wrapper.text()).toContain('Unternehmenssperren')
    expect(wrapper.text()).toContain('Terminüberschneidungen')

    mocked.scopedRpc.mockResolvedValueOnce(true)
    await wrapper.get('button[role="checkbox"]').trigger('click')
    await flushPromises()

    expect(mocked.scopedRpc).toHaveBeenLastCalledWith(
      expect.objectContaining({ permissions: ['users.manage'] }),
      'set_takeover_exemption',
      { p_id: lecturerId, p_kind: 'lecturer', p_expected: false, p_exempt: true },
    )
    expect(wrapper.text()).toContain('Direktbuchung aktiv')
    expect(wrapper.text()).toContain('Einstellung gespeichert.')
    expect(wrapper.emitted('saved')).toEqual([[true]])

    mocked.scopedRpc.mockResolvedValueOnce(false)
    await wrapper.get('button[role="checkbox"]').trigger('click')
    await flushPromises()

    expect(mocked.scopedRpc).toHaveBeenLastCalledWith(
      expect.objectContaining({ permissions: ['users.manage'] }),
      'set_takeover_exemption',
      { p_id: lecturerId, p_kind: 'lecturer', p_expected: true, p_exempt: false },
    )
    expect(wrapper.text()).toContain('Standardprüfung')
    expect(wrapper.text()).toContain('Ausnahme deaktiviert.')
    expect(wrapper.emitted('saved')).toEqual([[true], [false]])
    wrapper.unmount()
  })

  it('shows destructive alert and retries cleanly after load or save failure', async () => {
    mocked.scopedRpc.mockRejectedValueOnce(new Error('network'))
    const wrapper = mount(TakeoverExemption, {
      props: { ctx: makeContext(['users.manage']), kind: 'lecturer', id: lecturerId },
    })
    await flushPromises()

    expect(wrapper.get('[role="alert"]').text()).toContain('nicht geladen werden')
    mocked.scopedRpc.mockResolvedValueOnce(false)
    await wrapper.get('button').trigger('click')
    await flushPromises()

    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(wrapper.text()).toContain('Standardprüfung')

    mocked.scopedRpc.mockRejectedValueOnce({ code: '40001' })
    await wrapper.get('button[role="checkbox"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[role="alert"]').text()).toContain('zwischenzeitlich geändert')
    expect(wrapper.text()).toContain('Status neu laden')
    expect(wrapper.emitted('saved')).toBeUndefined()

    mocked.scopedRpc.mockResolvedValueOnce(true)
    await wrapper.get('[role="alert"] button').trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('Direktbuchung aktiv')
    wrapper.unmount()
  })

  it('hides silently without errors when silentDenied receives denied, 42501, or not found', async () => {
    for (const err of [new Error('denied'), { code: '42501' }, { code: 'P0002' }]) {
      mocked.scopedRpc.mockRejectedValueOnce(err)
      const wrapper = mount(TakeoverExemption, {
        props: {
          ctx: makeContext(['users.manage']),
          kind: 'lecturer',
          id: lecturerId,
          silentDenied: true,
        },
      })
      await flushPromises()

      expect(wrapper.html()).toBe('<!--v-if-->')
      expect(wrapper.find('[role="alert"]').exists()).toBe(false)
      wrapper.unmount()
    }
  })

  it('aborts prior in-flight load when target id changes', async () => {
    const signals: AbortSignal[] = []
    let resolveFirst!: (value: boolean) => void
    mocked.scopedRpc
      .mockImplementationOnce((ctx: RequestContext) => {
        signals.push(ctx.signal)
        return new Promise<boolean>((resolve) => {
          resolveFirst = resolve
        })
      })
      .mockImplementationOnce((ctx: RequestContext) => {
        signals.push(ctx.signal)
        return Promise.resolve(true)
      })

    const wrapper = mount(TakeoverExemption, {
      props: { ctx: makeContext(['users.manage']), kind: 'lecturer', id: lecturerId },
    })
    await flushPromises()
    expect(signals).toHaveLength(1)
    expect(signals[0]?.aborted).toBe(false)

    await wrapper.setProps({ id: otherLecturerId })
    await flushPromises()
    expect(signals[0]?.aborted).toBe(true)
    expect(signals[1]?.aborted).toBe(false)
    expect(wrapper.text()).toContain('Direktbuchung aktiv')

    resolveFirst(false)
    await flushPromises()
    expect(wrapper.text()).toContain('Direktbuchung aktiv')
    wrapper.unmount()
  })

  it('renders organisation-specific copy cleanly', async () => {
    mocked.scopedRpc.mockResolvedValueOnce(true)
    const wrapper = mount(TakeoverExemption, {
      props: { ctx: makeContext(['organisations.manage']), kind: 'organisation', id: orgId },
    })
    await flushPromises()

    expect(wrapper.text()).toContain('Ausnahme zur Dokumentenprüfung')
    expect(wrapper.text()).toContain('Ausnahme aktiv')
    expect(wrapper.text()).toContain('Dokumentenprüfung für dieses Unternehmen ignorieren')
    wrapper.unmount()
  })
})
