import { describe, expect, it } from 'vitest'
import {
  availableResources,
  parsePlan,
  checkedResult,
  planError,
  confirmedPlan,
  maxPlanBytes,
} from '../app/lib/platform-transfer'
import { editableResultPlan, resourcePlan, platformResources } from '../shared/platform/resources'
import { platformPlanSchema } from '../shared/platform/contracts'
const id = 'f521b9f1-72e5-4efe-8189-39473e42c266'
const template = platformResources.find((r) => r.kind === 'course_template')!
const record = {
  key: 'record',
  kind: 'course_template',
  id,
  action: 'read' as const,
  revision: 'r1',
  values: { title: 'Beispiel', internal_id: 'private' },
  editable: ['title'],
}
const initial = {
  format: 'luminovia.platform.result',
  version: 1,
  applied: false,
  results: [record],
} as const
describe('server-backed platform exchange', () => {
  it('generates valid example plans for each currently offered operation', () => {
    const full = availableResources(true)
    expect(full.length).toBeGreaterThan(20)
    for (const resource of full) {
      for (const action of resource.actions) {
        const plan = resourcePlan(resource, action)
        expect(parsePlan(JSON.stringify(plan), true).operations[0]?.kind).toBe(resource.kind)
      }
    }
    expect(full.filter((r) => r.actions.includes('delete')).map((r) => r.kind)).toEqual(['course_template'])
  })
  it('exports only fields allowed by the server, keeping ID and revision', () => {
    const doc = resourcePlan(template, 'read', id)
    const result = checkedResult(doc, false, initial)
    expect(editableResultPlan(result)?.operations).toEqual([
      {
        key: 'record',
        action: 'update',
        kind: 'course_template',
        id,
        revision: 'r1',
        values: { title: 'Beispiel' },
      },
    ])
    expect(() => confirmedPlan({ document: doc, result, id }, '')).toThrow()
    expect(() => checkedResult(doc, true, initial)).toThrow()
    expect(() => checkedResult(doc, false, { ...initial, results: [] })).toThrow()
    expect(() => checkedResult(doc, false, { ...initial, results: [{ ...record, key: 'other' }] })).toThrow()
  })
  it('never accepts a deletion confirmation from a file or a mismatched preview', () => {
    const doc = resourcePlan(template, 'delete', id)
    doc.operations[0]!.values = { confirmation: 'DELETE' }
    const clean = parsePlan(JSON.stringify(doc), false)
    expect(clean.operations[0]?.values).toBeUndefined()
    const approval = { ...record, action: 'delete', values: { can_confirm: true } }
    const raw = { ...initial, results: [approval] }
    const result = checkedResult(clean, false, raw)
    const review = { document: clean, result, id }
    expect(() => confirmedPlan(review, 'delete')).toThrow()
    expect(confirmedPlan(review, 'DELETE').operations[0]).toMatchObject({
      revision: 'r1',
      values: { confirmation: 'DELETE' },
    })
    expect(() =>
      checkedResult(clean, false, { ...initial, results: [{ ...approval, id: crypto.randomUUID() }] }),
    ).toThrow()
    const blocked = checkedResult(clean, false, {
      ...initial,
      results: [{ ...approval, values: { can_confirm: false } }],
    })
    expect(() => confirmedPlan({ ...review, result: blocked }, 'DELETE')).toThrow()
  })
  it('guards restricted actions, duplicate keys and UTF-8 bytes before contacting the API', () => {
    const doc = resourcePlan(template, 'read', id)
    expect(() =>
      parsePlan(JSON.stringify({ ...doc, operations: [...doc.operations, ...doc.operations] }), true),
    ).toThrow()
    expect(() =>
      parsePlan(
        JSON.stringify(
          resourcePlan(
            platformResources.find((r) => r.kind === 'company_lms')!,
            'read',
            id,
          ),
        ),
        false,
      ),
    ).toThrow()
    expect(() => parsePlan('ü'.repeat(maxPlanBytes / 2 + 1), true)).toThrow()
    expect(() =>
      parsePlan(
        JSON.stringify(
          resourcePlan(
            platformResources.find((r) => r.kind === 'job')!,
            'delete',
            id,
          ),
        ),
        true,
      ),
    ).toThrow()
  })
  it('reports the field without printing raw data and classifies version conflicts', () => {
    const result = platformPlanSchema.safeParse({
      format: 'luminovia.platform.plan',
      version: 1,
      operations: [
        { action: 'read', key: 'not valid', kind: 'unknown', values: { name: 'example-private' } },
      ],
    })
    const issue = planError(result.error, 'read')
    expect(issue.path).toBe('operations.0.key')
    expect(JSON.stringify(issue)).not.toContain('example-private')
    expect(planError({ code: '40001', message: 'private', status: 409 }, 'apply')).toMatchObject({
      code: '40001',
      status: 409,
    })
    expect(planError({ status: 408, message: 'timeout' }, 'apply').message).toContain('Zeit für die Anfrage')
  })
  it('retries transient HTTP 408 responses in executePlan with the same request ID', async () => {
    const { executePlan } = await import('../app/lib/platform-transfer')
    const doc = resourcePlan(template, 'read', id)
    const calls: { name: string; args: Record<string, unknown> }[] = []
    const session = { access_token: 'tok', user: { id } }
    const client = {
      auth: { getSession: async () => ({ data: { session }, error: null }) },
      rpc: (name: string, args: Record<string, unknown>) => {
        calls.push({ name, args })
        const builder = {
          setHeader: () => builder,
          abortSignal: async () =>
            calls.length < 3
              ? { data: null, error: { message: 'request timeout', code: '' }, status: 408 }
              : { data: initial, error: null, status: 200 },
        }
        return builder
      },
    }
    const ctx = {
      client: client as never,
      session: session as never,
      signal: new AbortController().signal,
      permissions: ['courses.manage'],
    }
    const result = await executePlan(ctx, doc, id, false, [0, 0, 0])
    expect(result.applied).toBe(false)
    expect(calls).toHaveLength(3)
    expect(calls.every((call) => call.name === 'platform_json_plan' && call.args.p_request_id === id)).toBe(
      true,
    )
  })
})
