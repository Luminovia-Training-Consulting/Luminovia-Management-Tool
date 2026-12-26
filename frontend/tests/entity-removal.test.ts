// @vitest-environment happy-dom
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'

const toastAdd = vi.fn()
vi.mock('#imports', async (importOriginal) => ({
  ...(await importOriginal<typeof import('#imports')>()),
  useToast: () => ({ add: toastAdd }),
}))

import PermanentDeletionDialog from '~/components/templates/PermanentDeletionDialog.vue'
import {
  buildDeletionAttempt,
  confirmEntityDeletion,
  deletionAccess,
  deletionContactChoices,
  deletionFailure,
  humanizeDeletionDependency,
  previewEntityDeletion,
  reassignOrganisationContact,
  resumeEntityDeletion,
  type DeletableKind,
  type DeletionContext,
  type DeletionPlan,
  type DeletionReceipt,
} from '~/lib/entity-removal'
import { clearPortalQueries } from '~/lib/query-client'

const targetId = 'a1000000-0000-4000-8000-000000000001'
const planId = 'a1000000-0000-4000-8000-000000000002'
const operationId = 'a1000000-0000-4000-8000-000000000003'
const otherId = 'a1000000-0000-4000-8000-000000000004'

function makePlan(kind: DeletableKind, overrides: Partial<DeletionPlan> = {}): DeletionPlan {
  return {
    plan_id: planId,
    id: targetId,
    kind,
    label: `${kind} Ziel`,
    expires_at: '2099-01-01T10:00:00Z',
    can_confirm: true,
    blockers: [],
    counts: {
      [`public.${kind}s`]: 1,
      'public.audit_links': 3,
    },
    ...overrides,
  }
}

function makeReceipt(kind: DeletableKind, status: DeletionReceipt['status'] = 'pending'): DeletionReceipt {
  return {
    operation_id: operationId,
    kind,
    id: targetId,
    status,
  }
}

function makeFixture() {
  const session = { user: { id: otherId }, access_token: 'tok-entity' } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const invoke = vi.fn()
  const client = { auth: { getSession }, functions: { invoke } } as unknown as SupabaseClient
  const ctx: DeletionContext = { client, session, signal: new AbortController().signal }
  return { ctx, invoke, getSession }
}

const mounted: Array<{ unmount: () => void }> = []
function track<T extends { unmount: () => void }>(wrapper: T): T {
  mounted.push(wrapper)
  return wrapper
}

afterEach(() => {
  while (mounted.length) mounted.pop()?.unmount()
  document.body.innerHTML = ''
  clearPortalQueries()
})

describe('entity removal helpers', () => {
  it('validates plan state, acknowledgement, DELETE text, target ID, and expiration in buildDeletionAttempt', () => {
    const plan = makePlan('contract')
    const attempt = buildDeletionAttempt(plan, targetId, true, ' DELETE ')
    expect(attempt.target).toBe(targetId)
    expect(attempt.plan_id).toBe(planId)
    expect(attempt.request_id).toMatch(/^[0-9a-f-]{36}$/)

    expect(() => buildDeletionAttempt(plan, targetId, false, 'DELETE')).toThrow('confirmation_required')
    expect(() => buildDeletionAttempt(plan, targetId, true, 'delete')).toThrow('confirmation_required')
    expect(() => buildDeletionAttempt(plan, targetId, true, 'REMOVE')).toThrow('confirmation_required')
    expect(() => buildDeletionAttempt({ ...plan, can_confirm: false }, targetId, true, 'DELETE')).toThrow(
      'confirmation_required',
    )
    expect(() =>
      buildDeletionAttempt(
        { ...plan, blockers: [{ kind: 'public.invoices', count: 2 }] },
        targetId,
        true,
        'DELETE',
      ),
    ).toThrow('confirmation_required')
    expect(() =>
      buildDeletionAttempt({ ...plan, expires_at: '2000-01-01T00:00:00Z' }, targetId, true, 'DELETE'),
    ).toThrow('review_expired')
    expect(() => buildDeletionAttempt(plan, otherId, true, 'DELETE')).toThrow('target_mismatch')
  })

  it('maps deletionFailure codes cleanly', () => {
    expect(deletionFailure({ context: { status: 401 } })).toBe('session')
    expect(deletionFailure(new Error('session_changed'))).toBe('session')
    expect(deletionFailure({ context: { status: 403 } })).toBe('denied')
    expect(deletionFailure(new Error('denied'))).toBe('denied')
    expect(deletionFailure({ code: '42501' })).toBe('denied')
    expect(deletionFailure({ context: { status: 409 } })).toBe('changed')
    expect(deletionFailure({ context: { status: 400 } })).toBe('changed')
    expect(deletionFailure(new Error('review_expired'))).toBe('changed')
    expect(deletionFailure({ context: { status: 404 } })).toBe('misconfigured')
    expect(deletionFailure({ context: { status: 405 } })).toBe('misconfigured')
    expect(deletionFailure({ code: 'config_error' })).toBe('misconfigured')
    expect(deletionFailure({ name: 'ZodError', issues: [] })).toBe('invalid_response')
    expect(deletionFailure(new Error('target_mismatch'))).toBe('invalid_response')
    expect(deletionFailure({ context: { status: 503 } })).toBe('unavailable')
    expect(deletionFailure(new Error('network_down'))).toBe('unavailable')
  })

  it('coerces numeric and string request_id values into formatted failure messages', async () => {
    const { extractDeletionRequestId, formatDeletionFailure } = await import('~/lib/entity-removal')
    expect(extractDeletionRequestId({ request_id: 42019 })).toBe('42019')
    expect(extractDeletionRequestId({ requestId: ' req_abc-1 ' })).toBe('req_abc-1')
    expect(extractDeletionRequestId({ details: { request_id: 77 } })).toBe('77')
    const formatted = formatDeletionFailure({ context: { status: 404 }, request_id: 9001 })
    expect(formatted).toContain('HTTP 404/405')
    expect(formatted).toContain('(Ref: #9001)')
    expect(formatted).not.toContain('nicht erreichbar')
    const schemaMsg = formatDeletionFailure({ name: 'ZodError', issues: [], requestId: 'zod-ref-1' })
    expect(schemaMsg).toContain('Format')
    expect(schemaMsg).toContain('(Ref: #zod-ref-1)')
  })

  it.each<DeletableKind>(['account', 'contract', 'document'])(
    'previews, confirms, and resumes deletion for %s',
    async (kind) => {
      const { ctx, invoke } = makeFixture()
      const plan = makePlan(kind)
      const pending = makeReceipt(kind, 'pending')
      const completed = makeReceipt(kind, 'completed')

      invoke.mockResolvedValueOnce({ data: { can_admin: true, kinds: [kind] } })
      await expect(deletionAccess(ctx)).resolves.toEqual({ can_admin: true, kinds: [kind] })

      invoke.mockResolvedValueOnce({ data: plan })
      await expect(previewEntityDeletion(ctx, kind, targetId)).resolves.toEqual(plan)
      expect(invoke).toHaveBeenLastCalledWith(
        'accounts/v1/deletions/preview',
        expect.objectContaining({
          method: 'POST',
          headers: { Authorization: 'Bearer tok-entity' },
          body: { kind, id: targetId },
        }),
      )

      const attempt = buildDeletionAttempt(plan, targetId, true, 'DELETE')
      invoke.mockRejectedValueOnce(new Error('timeout')).mockResolvedValueOnce({ data: pending })
      await expect(confirmEntityDeletion(ctx, kind, attempt)).rejects.toThrow('timeout')
      await expect(confirmEntityDeletion(ctx, kind, attempt)).resolves.toEqual(pending)
      expect(invoke.mock.calls[2]).toEqual(invoke.mock.calls[3])
      expect(invoke).toHaveBeenLastCalledWith(
        'accounts/v1/deletions/confirm',
        expect.objectContaining({
          method: 'POST',
          body: { plan_id: planId, request_id: attempt.request_id, confirmation: 'DELETE' },
        }),
      )

      invoke.mockResolvedValueOnce({ data: { ...completed, kind: 'organisation' } })
      await expect(resumeEntityDeletion(ctx, kind, pending)).rejects.toThrow('receipt_mismatch')

      invoke.mockResolvedValueOnce({ data: completed })
      await expect(resumeEntityDeletion(ctx, kind, pending)).resolves.toEqual(completed)
      expect(invoke).toHaveBeenLastCalledWith(
        'accounts/v1/deletions/operations/' + operationId,
        expect.objectContaining({ method: 'POST', body: {} }),
      )

      await expect(resumeEntityDeletion(ctx, kind, completed)).rejects.toThrow('already_completed')
    },
  )

  it('rejects mismatched kind or target id in preview and confirm responses', async () => {
    const { ctx, invoke } = makeFixture()
    invoke.mockResolvedValueOnce({ data: makePlan('contract') })
    await expect(previewEntityDeletion(ctx, 'document', targetId)).rejects.toThrow('target_mismatch')

    const attempt = buildDeletionAttempt(makePlan('contract'), targetId, true, 'DELETE')
    invoke.mockResolvedValueOnce({ data: makeReceipt('contract', 'completed') })
    await expect(confirmEntityDeletion(ctx, 'account', attempt)).rejects.toThrow('receipt_mismatch')
  })
})

describe('PermanentDeletionDialog', () => {
  it('loads preview on open and shows blockers while disabling confirmation', async () => {
    const { ctx, invoke } = makeFixture()
    invoke.mockResolvedValueOnce({
      data: makePlan('account', {
        can_confirm: false,
        blockers: [{ kind: 'public.invoices', count: 2 }],
      }),
    })

    track(
      mount(PermanentDeletionDialog, {
        attachTo: document.body,
        props: {
          open: true,
          ctx,
          kind: 'account',
          targetId,
          targetLabel: 'Max Mustermann',
        },
      }),
    )
    await flushPromises()

    const dialog = document.body.querySelector('[role="dialog"]')
    expect(dialog?.textContent).toContain('Account endgültig löschen')
    expect(dialog?.textContent).toContain('Rechnungen')
    expect(dialog?.querySelector('[title="public.invoices"]')).not.toBeNull()
    expect(dialog?.textContent).toContain('2')
    expect(dialog?.textContent).toContain('blockiert')
    const buttons = Array.from(dialog?.querySelectorAll('button') ?? [])
    expect(buttons.some((button) => button.textContent?.trim() === 'Endgültig löschen')).toBe(false)
  })

  it('requires checkbox and DELETE, reuses attempt on retry, resumes pending receipts, and emits deleted', async () => {
    const { ctx, invoke } = makeFixture()
    const plan = makePlan('contract', { label: 'Dozentenvertrag 2026' })
    const pending = makeReceipt('contract', 'pending')
    const completed = makeReceipt('contract', 'completed')

    invoke
      .mockResolvedValueOnce({ data: plan })
      .mockRejectedValueOnce(new Error('timeout'))
      .mockResolvedValueOnce({ data: pending })
      .mockResolvedValueOnce({ data: completed })

    const wrapper = track(
      mount(PermanentDeletionDialog, {
        attachTo: document.body,
        props: {
          open: true,
          ctx,
          kind: 'contract',
          targetId,
          targetLabel: 'Dozentenvertrag 2026',
        },
      }),
    )
    await flushPromises()

    const dialog = document.body.querySelector('[role="dialog"]')!
    expect(dialog.textContent).toContain('Vertrag endgültig löschen')
    expect(dialog.textContent).toContain('Dozentenvertrag 2026')
    expect(dialog.textContent).toContain('Audit Links')
    expect(dialog.querySelector('[title="public.audit_links"]')).not.toBeNull()
    expect(dialog.textContent).toContain('3')

    const findButton = (label: string) =>
      Array.from(dialog.querySelectorAll('button')).find((el) => el.textContent?.trim() === label)

    const confirmBtn = findButton('Endgültig löschen')!
    expect(confirmBtn.disabled).toBe(true)

    const checkbox = dialog.querySelector('[role="checkbox"]') as HTMLButtonElement
    checkbox.click()
    await flushPromises()
    expect(confirmBtn.disabled).toBe(true)

    const input = dialog.querySelector('input[placeholder="DELETE"]') as HTMLInputElement
    input.value = 'DELETE'
    input.dispatchEvent(new Event('input'))
    await flushPromises()
    expect(confirmBtn.disabled).toBe(false)

    // First confirm fails with transient error; second retry must send the exact same request_id.
    confirmBtn.click()
    await flushPromises()
    expect(dialog.textContent).toContain('nicht erreichbar')

    confirmBtn.click()
    await flushPromises()
    const confirmCalls = invoke.mock.calls.filter(([path]) => path === 'accounts/v1/deletions/confirm')
    expect(confirmCalls).toHaveLength(2)
    expect(confirmCalls[0]?.[1]?.method).toBe('POST')
    expect(confirmCalls[0]?.[1]?.headers).toEqual(confirmCalls[1]?.[1]?.headers)
    expect(confirmCalls[0]?.[1]?.body).toEqual(confirmCalls[1]?.[1]?.body)

    const resumeBtn = findButton('Löschvorgang fortsetzen')!
    expect(resumeBtn).toBeDefined()
    resumeBtn.click()
    await flushPromises()

    expect(invoke).toHaveBeenLastCalledWith(
      'accounts/v1/deletions/operations/' + operationId,
      expect.objectContaining({ method: 'POST', body: {} }),
    )
    expect(wrapper.emitted('deleted')).toEqual([[completed]])
    expect(wrapper.emitted('update:open')).toEqual([[false]])
  })

  it('wires contact_reassignment choices, calls reassign_organisation_contact, and reloads preview', async () => {
    const replacementId = 'a1000000-0000-4000-8000-000000000009'
    const nextPlanId = 'a1000000-0000-4000-8000-000000000010'
    const session = { user: { id: otherId }, access_token: 'tok-entity' } as Session
    const getSession = vi.fn().mockResolvedValue({ data: { session } })
    const invoke = vi
      .fn()
      .mockResolvedValueOnce({
        data: makePlan('organisation_contact', {
          can_confirm: false,
          blockers: [{ kind: 'private.course_workspace_settings', count: 1 }],
          contact_reassignment: {
            course_count: 1,
            company_default_count: 1,
            has_more: true,
            replacements: [{ id: replacementId, name: 'Anna Ersatz' }],
          },
        }),
      })
      .mockResolvedValueOnce({
        data: makePlan('organisation_contact', {
          plan_id: nextPlanId,
          can_confirm: true,
          blockers: [],
          counts: { 'public.organisation_contacts': 1 },
        }),
      })
    const abortSignal = vi
      .fn()
      .mockResolvedValueOnce({
        data: { items: [{ id: replacementId, name: 'Anna Ersatz' }], next_cursor: null },
        status: 200,
        error: null,
      })
      .mockResolvedValueOnce({
        data: { course_count: 1, company_default_count: 1 },
        status: 200,
        error: null,
      })
    const setHeader = vi.fn(() => ({ abortSignal }))
    const rpc = vi.fn(() => ({ setHeader }))
    const client = { auth: { getSession }, functions: { invoke }, rpc } as unknown as SupabaseClient
    const ctx: DeletionContext = { client, session, signal: new AbortController().signal }

    expect(humanizeDeletionDependency('private.course_workspace_settings')).toBe('Kurseinstellungen')
    expect(deletionContactChoices).toBeTypeOf('function')
    expect(reassignOrganisationContact).toBeTypeOf('function')

    track(
      mount(PermanentDeletionDialog, {
        attachTo: document.body,
        props: {
          open: true,
          ctx,
          kind: 'organisation_contact',
          targetId,
          targetLabel: 'Alte Person',
        },
      }),
    )
    await flushPromises()

    const dialog = document.body.querySelector('[role="dialog"]')!
    expect(dialog.textContent).toContain('Aktive Verknüpfungen vor der Löschung umhängen')
    expect(dialog.textContent).toContain('Kurseinstellungen')

    const searchBtn = Array.from(dialog.querySelectorAll('button')).find(
      (btn) => btn.textContent?.trim() === 'Suchen',
    )!
    searchBtn.click()
    await flushPromises()
    expect(rpc).toHaveBeenCalledWith('deletion_contact_choices', {
      p_plan_id: planId,
      p_search: null,
      p_after_id: null,
    })

    const applyBtn = Array.from(dialog.querySelectorAll('button')).find(
      (btn) => btn.textContent?.trim() === 'Verknüpfungen übertragen',
    )!
    applyBtn.click()
    await flushPromises()

    expect(rpc).toHaveBeenLastCalledWith('reassign_organisation_contact', {
      p_plan_id: planId,
      p_replacement_id: replacementId,
    })
    expect(invoke).toHaveBeenCalledTimes(2)
    expect(dialog.textContent).toContain('Endgültig löschen')
  })
})
