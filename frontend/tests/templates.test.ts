import { describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { templatePage, type TemplateContext } from '../app/lib/template-library'
import {
  confirmTemplate,
  mayDeleteRun,
  mayReview,
  parseTemplatePlan,
  pendingTemplates,
  resumeTemplate,
  reviewTemplate,
  templateAttempt,
  templateFailure,
  templateReceipt,
} from '../app/lib/template-removal'

const id = 'a1000000-0000-4000-8000-000000000001'
const other = 'a1000000-0000-4000-8000-000000000002'
const op = 'a1000000-0000-4000-8000-000000000003'
const template = {
  id,
  title: 'Linux',
  description: null,
  syllabus: 'Grundlagen',
  prerequisites: null,
  exam_required: false,
  archived_at: null,
  owner_organisation_id: other,
  building_block_id: null,
  building_block_source_id: null,
  course_template_topics: [],
}
const plan = {
  id,
  kind: 'course_template' as const,
  label: 'Linux',
  plan_id: other,
  expires_at: '2099-01-01T10:00:00Z',
  can_confirm: true,
  blockers: [],
  counts: {
    'public.course_templates': 1 as const,
    'public.course_template_topics': 2,
    'private.course_template_planning_budgets': 1,
  },
}
const receipt = { id, kind: plan.kind, operation_id: op, status: 'pending' as const }
const access = { can_admin: false, kinds: ['course_template'] }

function fixture() {
  const session = { user: { id: other }, access_token: 'test-session' } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const invoke = vi.fn().mockResolvedValue({ data: access })
  const rpc = vi.fn().mockImplementation(() => ({
    setHeader: () => ({ abortSignal: async () => ({ data: [{ id: other }] }) }),
  }))
  const client = { auth: { getSession }, functions: { invoke }, rpc } as unknown as SupabaseClient
  const ctx: TemplateContext = { client, session, signal: new AbortController().signal }
  return { ctx, invoke, rpc, getSession }
}

describe('course template directory', () => {
  it('rejects duplicate, reversed or oversized cursor pages', () => {
    expect(templatePage([template])[0]?.syllabus).toBe('Grundlagen')
    expect(() => templatePage([template, template])).toThrow()
    expect(() => templatePage([template], other)).toThrow()
    expect(() => templatePage(Array(51).fill(template))).toThrow()
  })
  it('honours capability and company restrictions', () => {
    expect(mayReview(undefined, template)).toBe(false)
    expect(mayReview(access, template)).toBe(true)
    expect(mayReview(access, { ...template, owner_organisation_id: null })).toBe(false)
    expect(mayReview(access, { ...template, owner_organisation_id: null }, true)).toBe(true)
    expect(mayReview(access, { ...template, building_block_source_id: id })).toBe(false)
    expect(mayReview(access, { ...template, building_block_source_id: id }, true)).toBe(true)
    expect(mayReview({ can_admin: true, kinds: ['course_run'] }, template)).toBe(false)
    expect(mayReview({ can_admin: true, kinds: ['course_run'] }, template, true)).toBe(false)
    expect(mayDeleteRun({ can_admin: false, kinds: ['course_run'] })).toBe(true)
    expect(mayDeleteRun({ can_admin: true, kinds: ['course_run'] })).toBe(true)
    expect(mayDeleteRun({ can_admin: true, kinds: ['course_template'] })).toBe(false)
  })
  it('stops at a linked course before requesting any plan', async () => {
    const { ctx, invoke, rpc } = fixture()
    expect(await reviewTemplate(ctx, template)).toEqual({ linked: [{ id: other }] })
    expect(rpc).toHaveBeenCalledWith('course_library', { p_lookup: 'linked', template: id })
    expect(invoke).toHaveBeenCalledExactlyOnceWith(
      'accounts/v1/deletions/access',
      expect.objectContaining({ method: 'GET' }),
    )
  })
})

describe('template-only removal', () => {
  it('requires a current matching plan, bounded scope, acknowledgement and exact DELETE', () => {
    expect(() => parseTemplatePlan(plan, other)).toThrow()
    expect(() => parseTemplatePlan({ ...plan, kind: 'course_run' }, id)).toThrow()
    expect(() =>
      parseTemplatePlan({ ...plan, counts: { ...plan.counts, 'public.course_runs': 1 } }, id),
    ).toThrow()
    expect(() => templateAttempt({ ...plan, can_confirm: false }, id, true, 'DELETE')).toThrow()
    expect(() =>
      templateAttempt({ ...plan, blockers: [{ kind: 'public.course_runs', count: 1 }] }, id, true, 'DELETE'),
    ).toThrow()
    expect(() =>
      templateAttempt({ ...plan, expires_at: '2000-01-01T00:00:00Z' }, id, true, 'DELETE'),
    ).toThrow()
    expect(() => templateAttempt(plan, id, false, 'DELETE')).toThrow()
    expect(() => templateAttempt(plan, id, true, 'DELETE ')).toThrow()
  })
  it('pins the initiating session and replays only the identical request after a lost response', async () => {
    const { ctx, invoke } = fixture()
    const attempt = templateAttempt(plan, id, true, 'DELETE')
    invoke.mockRejectedValueOnce(new Error('timeout')).mockResolvedValueOnce({ data: receipt })
    await expect(confirmTemplate(ctx, attempt)).rejects.toThrow()
    await expect(confirmTemplate(ctx, attempt)).resolves.toEqual(receipt)
    expect(invoke.mock.calls[0]).toEqual(invoke.mock.calls[1])
    expect(invoke).toHaveBeenCalledWith(
      'accounts/v1/deletions/confirm',
      expect.objectContaining({
        method: 'POST',
        headers: { Authorization: 'Bearer test-session' },
        body: { request_id: attempt.request_id, plan_id: other, confirmation: 'DELETE' },
      }),
    )
  })
  it('rejects session changes before dispatch', async () => {
    const { ctx, getSession, invoke } = fixture()
    getSession.mockResolvedValue({ data: { session: { ...ctx.session, access_token: 'changed' } } })
    await expect(confirmTemplate(ctx, templateAttempt(plan, id, true, 'DELETE'))).rejects.toThrow(
      'session_changed',
    )
    expect(invoke).not.toHaveBeenCalled()
  })
  it('recovers only matching template operations and validates the final receipt', async () => {
    expect(
      pendingTemplates({
        items: [receipt, { ...receipt, kind: 'account' }, { ...receipt, status: 'completed' }],
      }),
    ).toEqual([receipt])
    expect(() => templateReceipt({ ...receipt, kind: 'account' }, id)).toThrow()
    expect(() => templateReceipt({ ...receipt, id: other }, id)).toThrow()
    const { ctx, invoke } = fixture()
    invoke
      .mockResolvedValueOnce({ data: { ...receipt, operation_id: other, status: 'completed' } })
      .mockResolvedValueOnce({ data: { ...receipt, status: 'completed' } })
    await expect(resumeTemplate(ctx, receipt)).rejects.toThrow('receipt_mismatch')
    await expect(resumeTemplate(ctx, receipt)).resolves.toMatchObject({ status: 'completed' })
    expect(invoke).toHaveBeenCalledWith(
      'accounts/v1/deletions/operations/' + op,
      expect.objectContaining({ method: 'POST', body: {} }),
    )
    expect(templateFailure({ context: { status: 403 } })).toBe('denied')
    expect(templateFailure({ context: { status: 409 } })).toBe('changed')
  })
})
