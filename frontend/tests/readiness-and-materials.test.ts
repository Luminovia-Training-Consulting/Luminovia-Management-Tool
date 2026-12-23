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

  it('supports 3-state task status, reversible instruction confirmation, and management day/access overrides', async () => {
    const taskId = '00000000-0000-4000-8000-000000000030'
    const lecturerId = '00000000-0000-4000-8000-000000000040'
    const hexKey = 'a'.repeat(32)
    const { calls, ctx } = mockContext(taskId)
    const course = {
      id: runId,
      can_manage: true,
      can_acknowledge: true,
      settings: { version: 1, instructions: 'Bitte prüfen', instruction_version: 4 },
      checks: [],
      tasks: [
        {
          id: taskId,
          title: 'Folien',
          required: true,
          responsible_user_id: lecturerId,
          responsible_name: 'Dozent',
          due_at: null,
          completed_at: null,
          archived_at: null,
          status: 'open',
          version: 2,
          can_complete: true,
        },
      ],
      lecturers: [{ id: actorId, display_name: 'Ich', acknowledged: true }],
      access_checks: [{ id: lecturerId, display_name: 'Dozent', access_key: hexKey, prepared: true }],
      prepared_days: [
        {
          lecturer_id: lecturerId,
          display_name: 'Dozent',
          day: '2040-01-02',
          schedule_key: hexKey,
          prepared: true,
        },
      ],
      responsible_people: [],
    } as unknown as CourseReadiness

    await changeReadiness(ctx, course, { kind: 'task', id: taskId, status: 'cancelled' })
    expect(calls.at(-1)?.name).toBe('complete_readiness_task')
    expect(calls.at(-1)?.args).toMatchObject({
      p_task_id: taskId,
      p_completed: false,
      p_status: 'cancelled',
      p_expected_version: 2,
    })

    await changeReadiness(ctx, course, { kind: 'instructions', confirmed: false })
    expect(calls.at(-1)?.name).toBe('acknowledge_course_instructions')
    expect(calls.at(-1)?.args).toMatchObject({
      p_course_run_id: runId,
      p_instruction_version: 4,
      p_confirmed: false,
    })

    await changeReadiness(ctx, course, { kind: 'access', lecturerId, prepared: false })
    expect(calls.at(-1)?.name).toBe('set_course_access_prepared')
    expect(calls.at(-1)?.args).toEqual({
      p_run_id: runId,
      p_access_key: hexKey,
      p_prepared: false,
      p_lecturer_id: lecturerId,
    })

    await changeReadiness(ctx, course, { kind: 'day', day: '2040-01-02', lecturerId, prepared: false })
    expect(calls.at(-1)?.name).toBe('mark_course_day_prepared')
    expect(calls.at(-1)?.args).toEqual({
      p_run_id: runId,
      p_day: '2040-01-02',
      p_schedule_key: hexKey,
      p_prepared: false,
      p_lecturer_id: lecturerId,
    })
  })
})
