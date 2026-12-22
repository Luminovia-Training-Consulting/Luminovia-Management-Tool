import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, expect, it, vi } from 'vitest'
import { changeReadiness, type CourseReadiness } from '../app/lib/course-readiness'
import { navigation } from '../app/lib/navigation'

const runId = '00000000-0000-4000-8000-000000000010'
const actorId = '00000000-0000-4000-8000-000000000020'

function mockContext(rpcResult: unknown) {
  const calls: Array<{ name: string; args: Record<string, unknown> }> = []
  const client = {
    auth: {
      getSession: vi.fn(async () => ({
        data: { session: { user: { id: actorId }, access_token: 'tok' } },
        error: null,
      })),
    },
    rpc: vi.fn((name: string, args: Record<string, unknown>) => {
      calls.push({ name, args })
      const chain = {
        setHeader: () => chain,
        abortSignal: () => Promise.resolve({ data: rpcResult, error: null }),
      }
      return chain
    }),
  } as unknown as SupabaseClient
  const session = { user: { id: actorId }, access_token: 'tok' } as Session
  return {
    calls,
    ctx: { client, session, signal: new AbortController().signal, permissions: [] as readonly string[] },
  }
}

describe('lecturer navigation, readiness checkboxes, and optional ownership', () => {
  it('labels /courses as Meine Kurse only for lecturers and keeps Kurse for companies and staff', () => {
    const flags = { academy: false, lms: true, writable: true, edition: 'internal' as const }
    const paths = new Set(['/courses', '/readiness', '/companies'])
    const lecturerNav = navigation(flags, [], paths, '/courses', false, ['lecturer'], true)
    const companyNav = navigation(flags, [], paths, '/courses', false, ['client'], true)
    const staffNav = navigation(flags, ['courses.manage'], paths, '/courses', false, ['management'], true)

    const label = (groups: ReturnType<typeof navigation>) =>
      groups.flatMap((g) => g.items).find((item) => item.to === '/courses')?.label
    expect(label(lecturerNav)).toBe('Meine Kurse')
    expect(label(companyNav)).toBe('Kurse')
    expect(label(staffNav)).toBe('Kurse')
  })

  it('calls mark_course_exam_prepared when prepareExam action is triggered', async () => {
    const { calls, ctx } = mockContext(3)
    const course = {
      id: runId,
      can_manage: false,
      can_acknowledge: false,
      settings: { version: 1, instructions: '', instruction_version: 1 },
      exam_decision: { version: 2, state: 'required', can_confirm_none: false },
      checks: [],
      tasks: [],
      lecturers: [{ id: actorId, display_name: 'Dr. Test', acknowledged: true }],
      responsible_people: [],
    } as unknown as CourseReadiness

    const result = await changeReadiness(ctx, course, { kind: 'prepareExam' })
    expect(result).toBe(3)
    expect(calls).toEqual([
      {
        name: 'mark_course_exam_prepared',
        args: { p_run_id: runId, p_version: 2 },
      },
    ])
  })

  it('keeps checkbox controls in ReadinessCourse and optional Disclosure in StartPlanning', () => {
    const readinessSource = readFileSync(
      resolve(__dirname, '../app/components/templates/ReadinessCourse.vue'),
      'utf8',
    )
    const startPlanningSource = readFileSync(
      resolve(__dirname, '../app/components/templates/StartPlanning.vue'),
      'utf8',
    )
    expect(readinessSource).toContain('Klausur erstellt / Prüfung vorbereitet')
    expect(readinessSource).toContain('Zugang für Lehrkraft (Unternehmen &amp; Management)')
    expect(readinessSource).toContain('prepareExam')
    expect(readinessSource).toContain('<Checkbox')
    expect(startPlanningSource).toContain('Optionale Einzelzuständigkeit')
    expect(startPlanningSource).toContain('Management (Team)')
    expect(startPlanningSource).toContain('<Disclosure')
  })
})
